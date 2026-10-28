//! What the CLI recorded for the send that just finished (issue #356).
//!
//! Ports `backend/src/core/features/lastRecordedSend.ts` and its tests.
//!
//! `uuid` is the identity the CLI wrote in the transcript, which is the only name
//! `--rewind-files` and `--resume-session-at` accept. `can_rewind` says whether the CLI also wrote
//! a file-history snapshot for that send, which is how it decides the same question itself.
//!
//! Exists because the CLI never echoes user messages back on stdout: the webview shows the send
//! from its own copy under a locally minted id, and the uuid the CLI wrote only appears in the
//! transcript. Without this the per-send actions could not name a message until the session was
//! re-read from disk, which is a strange thing to ask of someone who just watched an edit go
//! wrong.

use crate::sessions::prompt_history::{chain_stamps_permission_mode, is_typed_prompt};
use crate::sessions::SessionLocations;
use serde_json::Value;
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much of the tail to read. A send plus its reply is far smaller than this, and the entries
/// we want sit at the very end - but a single entry can be huge (a pasted file, an image), so this
/// is generous rather than tight.
const TAIL_BYTES: u64 = 2 * 1024 * 1024;

/// What the CLI recorded for a send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedSend {
    pub uuid: String,
    pub can_rewind: bool,
    /// The prompt text, so the webview can find which of its own messages this is rather than
    /// assuming it is the last one. A turn can be followed by entries that look like sends (a
    /// `/model` switch writes three of them), and matching by position attached the uuid to the
    /// wrong message.
    pub text: String,
}

/// The last [`TAIL_BYTES`] of a file as text (lossily decoded), or the whole file if smaller.
fn read_tail(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let start = size.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The prompt text of an entry, flattened the way the webview shows it.
fn prompt_text_of(entry: &Value) -> String {
    let Some(content) = entry.get("message").and_then(|m| m.get("content")) else {
        return String::new();
    };
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .map(|block| block.get("text").and_then(Value::as_str).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The last send the CLI recorded in a session, and whether it can be rewound to.
///
/// Reads the tail rather than the whole file: a long session is megabytes, and both entries we
/// need were written moments ago. `None` when the tail holds no send - a turn that produced none,
/// or a file that is not there yet - and the caller simply says nothing in that case.
pub async fn read_last_recorded_send(
    locations: &SessionLocations,
    session_id: &str,
    working_dir: &str,
) -> Option<RecordedSend> {
    let resolved = locations
        .resolve_session_file(working_dir, session_id)
        .await;
    let file = resolved.file;
    // Nothing here is worth failing a turn over. The actions stay hidden until the session is
    // reopened, which is where they were before this existed.
    let text = tokio::task::spawn_blocking(move || read_tail(&file))
        .await
        .ok()?
        .ok()?;

    let mut entries: Vec<Value> = Vec::new();
    let mut snapshot_for: HashSet<String> = HashSet::new();
    for line in text.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        // The first line of a mid-file tail is usually a partial entry. Skipping it is right for
        // every later line too: a line we cannot read tells us nothing.
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry.get("type").and_then(Value::as_str) == Some("file-history-snapshot") {
            if let Some(id) = entry.get("messageId").and_then(Value::as_str) {
                snapshot_for.insert(id.to_owned());
            }
        }
        entries.push(entry);
    }

    // `is_typed_prompt` rather than "is a user entry with string content". Most `user` entries
    // are not prompts, and the ones that fool a naive test are exactly the ones that follow a
    // turn: a `/model` switch writes `<local-command-caveat>`, `<command-name>` and
    // `<local-command-stdout>` entries, all `type: "user"` with plain string content. The
    // stamping question is answered from the tail, which is where any recent entry is; a tail
    // with none degrades to the other nets rather than rejecting everything.
    let stamped = chain_stamps_permission_mode(&entries);
    entries.iter().rev().find_map(|entry| {
        let uuid = entry.get("uuid").and_then(Value::as_str)?;
        if !is_typed_prompt(entry, stamped) {
            return None;
        }
        Some(RecordedSend {
            uuid: uuid.to_owned(),
            can_rewind: snapshot_for.contains(uuid),
            text: prompt_text_of(entry),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use serde_json::json;

    /// A prompt the user typed, in the shape the CLI records it.
    fn send(uuid: &str, text: &str) -> Value {
        json!({ "type": "user", "uuid": uuid, "permissionMode": "bypassPermissions",
            "message": { "role": "user", "content": text } })
    }

    /// What a `/model` switch writes after a turn, in the exact shape a real session records it.
    /// Every one is `type: "user"` with plain string content, which is what made a naive "last
    /// user entry" test pick the wrong send. The caveat carries `isMeta`, the other two carry no
    /// distinguishing field at all, and none of the three is stamped with `permissionMode`.
    fn model_switch_entries(prefix: &str) -> Vec<Value> {
        vec![
            json!({ "type": "user", "uuid": format!("{prefix}-caveat"), "isMeta": true,
                "message": { "role": "user", "content": "<local-command-caveat>Caveat: The messages below were generated…" } }),
            json!({ "type": "user", "uuid": format!("{prefix}-cmd"),
                "message": { "role": "user", "content": "<command-name>/model</command-name>\n<command-args>sonnet</command-args>" } }),
            json!({ "type": "user", "uuid": format!("{prefix}-out"),
                "message": { "role": "user", "content": "<local-command-stdout>Set model to `sonnet`</local-command-stdout>" } }),
        ]
    }

    fn tool_result(uuid: &str) -> Value {
        json!({ "type": "user", "uuid": uuid,
            "message": { "role": "user", "content": [{ "type": "tool_result", "content": "ok" }] } })
    }

    fn snapshot(message_id: &str) -> Value {
        json!({ "type": "file-history-snapshot", "messageId": message_id,
            "snapshot": { "messageId": message_id, "trackedFileBackups": {} } })
    }

    struct Rig {
        dir: tempfile::TempDir,
        locations: SessionLocations,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let locations =
                SessionLocations::new(dir.path().join("claude"), &Paths::new(dir.path()));
            Self { dir, locations }
        }

        fn write(&self, entries: &[Value]) {
            let folder = self.locations.claude_sessions_path("/repo");
            std::fs::create_dir_all(&folder).unwrap();
            let text: Vec<String> = entries.iter().map(Value::to_string).collect();
            std::fs::write(folder.join("sid.jsonl"), text.join("\n") + "\n").unwrap();
        }

        async fn read(&self) -> Option<RecordedSend> {
            let _keep = &self.dir;
            read_last_recorded_send(&self.locations, "sid", "/repo").await
        }
    }

    #[tokio::test]
    async fn reports_the_send_the_user_typed() {
        let rig = Rig::new();
        rig.write(&[send("u1", "Reply with exactly: ALPHA"), snapshot("u1")]);
        assert_eq!(
            rig.read().await,
            Some(RecordedSend {
                uuid: "u1".into(),
                can_rewind: true,
                text: "Reply with exactly: ALPHA".into()
            })
        );
    }

    // The reason this test exists: a `/model` switch leaves three entries that read as sends, and
    // taking the last of them reported a uuid the user never typed.
    #[tokio::test]
    async fn ignores_the_entries_a_model_switch_leaves_behind_it() {
        let rig = Rig::new();
        let mut entries = vec![send("u1", "Reply with exactly: ALPHA"), snapshot("u1")];
        entries.extend(model_switch_entries("m1"));
        rig.write(&entries);
        let result = rig.read().await.unwrap();
        assert_eq!(result.uuid, "u1");
        assert_eq!(result.text, "Reply with exactly: ALPHA");
    }

    #[tokio::test]
    async fn ignores_tool_results_which_are_user_entries_too() {
        let rig = Rig::new();
        rig.write(&[
            send("u1", "do the thing"),
            tool_result("tr1"),
            snapshot("u1"),
        ]);
        assert_eq!(rig.read().await.unwrap().uuid, "u1");
    }

    #[tokio::test]
    async fn reports_the_newest_send_when_there_are_several() {
        let rig = Rig::new();
        rig.write(&[
            send("u1", "first"),
            snapshot("u1"),
            send("u2", "second"),
            snapshot("u2"),
        ]);
        assert_eq!(rig.read().await.unwrap().uuid, "u2");
    }

    // A session recorded before file checkpointing was on has sends but no snapshots, and the
    // menu has to grey the rewind out rather than fail on it.
    #[tokio::test]
    async fn says_the_send_cannot_be_rewound_to_when_no_snapshot_names_it() {
        let rig = Rig::new();
        rig.write(&[send("u1", "no backups here")]);
        let result = rig.read().await.unwrap();
        assert_eq!(result.uuid, "u1");
        assert!(!result.can_rewind);
    }

    #[tokio::test]
    async fn is_none_when_the_tail_holds_no_send_at_all() {
        let rig = Rig::new();
        rig.write(&[tool_result("tr1"), snapshot("nobody")]);
        assert_eq!(rig.read().await, None);
    }

    // No turn should fail because a menu could not be populated.
    #[tokio::test]
    async fn is_none_rather_than_failing_when_the_session_file_is_missing() {
        let rig = Rig::new();
        assert_eq!(rig.read().await, None);
    }

    #[tokio::test]
    async fn flattens_block_content_to_its_text_blocks() {
        let rig = Rig::new();
        rig.write(&[
            json!({ "type": "user", "uuid": "u1", "permissionMode": "default",
            "message": { "role": "user", "content": [
                { "type": "text", "text": "look at this" },
                { "type": "image", "source": {} },
                { "type": "text", "text": "and this" } ] } }),
        ]);
        assert_eq!(rig.read().await.unwrap().text, "look at this\nand this");
    }

    #[tokio::test]
    async fn a_partial_first_line_of_a_large_file_is_skipped() {
        let rig = Rig::new();
        let folder = rig.locations.claude_sessions_path("/repo");
        std::fs::create_dir_all(&folder).unwrap();
        // More than the tail: the first line read starts mid-entry.
        let filler = json!({ "type": "assistant", "pad": "x".repeat(1000) }).to_string();
        let mut text = String::new();
        while (text.len() as u64) < TAIL_BYTES + 4096 {
            text.push_str(&filler);
            text.push('\n');
        }
        text.push_str(&send("late", "the last prompt").to_string());
        text.push('\n');
        std::fs::write(folder.join("sid.jsonl"), text).unwrap();
        assert_eq!(rig.read().await.unwrap().uuid, "late");
    }
}
