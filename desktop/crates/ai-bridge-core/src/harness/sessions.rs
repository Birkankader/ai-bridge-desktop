//! Where conversations that ran on a third-party harness (OpenCode, DeepSeek Harness, Codex) are
//! kept, and which runtime a session belongs to.
//!
//! Ports the parts of `backend/src/core/features/harness-sessions.ts` that
//! [`crate::sessions::locations`] (the read side R1b ported) does not have: the path the ACP bridge
//! writes to, which it computes from the home directory alone (it knows nothing of
//! `CLAUDE_CONFIG_DIR`), and `resolveSessionHarness`.
//!
//! Those agents keep their own history in their own stores, which no Claude command reads and which
//! differ per harness. So the bridge records each conversation here as well, one JSONL per session,
//! in the entry shape the Claude CLI uses for its transcripts. That is what lets the session list,
//! history loading and search treat both kinds alike. It is a separate tree under the app's data
//! directory (`~/.ai-bridge/harness-sessions/<normalized working dir>/<session id>.jsonl`) and never
//! inside `CLAUDE_CONFIG_DIR`: these files are ours, not Claude's.
//!
//! The Node function converted a `\\wsl.localhost\...` working directory to its in-distro path on
//! Linux, for a backend that ran inside WSL. The app runs on the machine that owns the paths, so, as
//! in [`crate::projects::project_sessions_path`], there is no such conversion.

use super::{is_harness_id, DEFAULT_HARNESS};
use crate::paths::Paths;
use crate::projects::normalize_project_path;
use crate::sessions::locations::{SessionLocations, HARNESS_META_TYPE};
use serde_json::Value;
use std::path::PathBuf;

/// `~/.ai-bridge/harness-sessions` (`getHarnessSessionsRoot`).
pub fn harness_sessions_root(paths: &Paths) -> PathBuf {
    paths.data_dir().join("harness-sessions")
}

/// The per-project directory, named exactly as the Claude projects directory is
/// (`getHarnessSessionsPath`).
pub fn harness_sessions_path(paths: &Paths, working_dir: &str) -> PathBuf {
    harness_sessions_root(paths).join(normalize_project_path(working_dir))
}

/// The first entry of every harness transcript, re-appended when the agent's own session changes.
pub fn harness_meta(
    harness: &str,
    agent_session_id: &str,
    session_id: &str,
    cwd: &str,
    timestamp: &str,
) -> Value {
    // The field order of the Node object (`HarnessSessionMeta`).
    serde_json::json!({
        "type": HARNESS_META_TYPE,
        "harness": harness,
        "agentSessionId": agent_session_id,
        "sessionId": session_id,
        "cwd": cwd,
        "timestamp": timestamp,
    })
}

/// The harness a session runs on: the one that recorded it, or for a session with no transcript
/// yet, the user's chosen harness. A conversation never moves between runtimes mid-way: neither
/// side could read the other's context (`resolveSessionHarness`).
pub async fn resolve_session_harness(
    locations: &SessionLocations,
    working_dir: &str,
    session_id: &str,
    preferred: &Value,
) -> String {
    let resolved = locations
        .resolve_session_file(working_dir, session_id)
        .await;
    if resolved.exists {
        return resolved.harness;
    }
    match preferred.as_str() {
        Some(id) if is_harness_id(id) => id.to_owned(),
        _ => DEFAULT_HARNESS.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &std::path::Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn the_bridge_and_the_session_list_read_the_same_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let locations = SessionLocations::new(dir.path().join("claude"), &paths);
        assert_eq!(
            harness_sessions_path(&paths, "C:\\Users\\me\\app"),
            locations.harness_sessions_path("C:\\Users\\me\\app")
        );
        assert_eq!(
            harness_sessions_path(&paths, "/a/b"),
            dir.path()
                .join(".ai-bridge")
                .join("harness-sessions")
                .join("-a-b")
        );
    }

    #[test]
    fn the_meta_entry_has_the_fields_of_the_node_object_in_order() {
        let meta = harness_meta(
            "opencode",
            "ses_1",
            "sess-a",
            "/w",
            "2026-10-27T00:00:00.000Z",
        );
        assert_eq!(
            meta.to_string(),
            r#"{"type":"harness-session","harness":"opencode","agentSessionId":"ses_1","sessionId":"sess-a","cwd":"/w","timestamp":"2026-10-27T00:00:00.000Z"}"#
        );
    }

    #[tokio::test]
    async fn a_recorded_session_keeps_its_runtime_whatever_the_setting_says() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let locations = SessionLocations::new(dir.path().join("claude"), &paths);
        write(
            &harness_sessions_path(&paths, "/w").join("h1.jsonl"),
            &(json!({ "type": "harness-session", "harness": "deepseek", "sessionId": "h1" })
                .to_string()
                + "\n"),
        );
        write(
            &locations.claude_sessions_path("/w").join("c1.jsonl"),
            "{}\n",
        );
        for preferred in [json!("claude"), json!("opencode"), Value::Null] {
            assert_eq!(
                resolve_session_harness(&locations, "/w", "h1", &preferred).await,
                "deepseek"
            );
            assert_eq!(
                resolve_session_harness(&locations, "/w", "c1", &preferred).await,
                "claude"
            );
        }
    }

    #[tokio::test]
    async fn a_new_session_follows_the_setting_when_it_names_a_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let locations = SessionLocations::new(dir.path().join("claude"), &Paths::new(dir.path()));
        for (preferred, expected) in [
            (json!("opencode"), "opencode"),
            (json!("deepseek"), "deepseek"),
            (json!("claude"), "claude"),
            (json!("native"), "native"),
            (json!("bogus"), "native"),
            (json!(3), "native"),
            (Value::Null, "native"),
        ] {
            assert_eq!(
                resolve_session_harness(&locations, "/w", "new", &preferred).await,
                expected,
                "{preferred}"
            );
        }
    }
}
