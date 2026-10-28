//! The bridge's record of one conversation, appended entry by entry in the Claude CLI's transcript
//! shape (`type`, `uuid`, `parentUuid`, `message`, ...), which is what the session list and the
//! history loader already read. Every entry the chat saw live is the entry written here, so a reload
//! shows the same thing.
//!
//! Ports `backend/src/agent-tools/acp/transcript.ts`. The file is
//! `~/.ai-bridge/harness-sessions/<normalized working dir>/<session id>.jsonl`, the same format and
//! place as before (`ai_bridge_core::harness::sessions`).

use ai_bridge_core::harness::sessions::{harness_meta, harness_sessions_path};
use ai_bridge_core::paths::Paths;
use ai_bridge_core::sessions::locations::parse_harness_meta;
use ai_bridge_core::time::iso_now;
use serde_json::{Map, Value};
use std::io::Write;
use std::path::PathBuf;

pub struct HarnessTranscript {
    pub file: PathBuf,
    harness: String,
    session_id: String,
    cwd: String,
    disabled: bool,
    last_uuid: Option<String>,
    agent_session_id: Option<String>,
    has_meta: bool,
}

impl HarnessTranscript {
    /// Open the record of `session_id`: the last entry and the agent session it names are read when
    /// the file exists. With `disabled` nothing is read or written (a catalogue probe).
    pub fn new(
        paths: &Paths,
        harness: &str,
        session_id: &str,
        cwd: &str,
        disabled: bool,
    ) -> HarnessTranscript {
        let file = harness_sessions_path(paths, cwd).join(format!("{session_id}.jsonl"));
        let mut transcript = HarnessTranscript {
            file,
            harness: harness.to_owned(),
            session_id: session_id.to_owned(),
            cwd: cwd.to_owned(),
            disabled,
            last_uuid: None,
            agent_session_id: None,
            has_meta: false,
        };
        if !disabled {
            if let Ok(text) = std::fs::read_to_string(&transcript.file) {
                if let Some(meta) = parse_harness_meta(&text) {
                    transcript.has_meta = true;
                    transcript.agent_session_id = meta
                        .get("agentSessionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                transcript.last_uuid = last_conversation_uuid(&text);
            }
        }
        transcript
    }

    /// Whether the file already says which harness backs the conversation.
    pub fn exists(&self) -> bool {
        self.has_meta
    }

    /// The harness's own id of this conversation, when the file names one.
    pub fn agent_session_id(&self) -> Option<&str> {
        self.agent_session_id.as_deref()
    }

    /// Record which harness session backs this conversation (first use, or after it had to be
    /// replaced).
    pub fn record_agent_session(&mut self, agent_session_id: &str) {
        if self.agent_session_id.as_deref() == Some(agent_session_id) {
            return;
        }
        self.agent_session_id = Some(agent_session_id.to_owned());
        self.has_meta = true;
        let meta = harness_meta(
            &self.harness,
            agent_session_id,
            &self.session_id,
            &self.cwd,
            &iso_now(),
        );
        self.append(&meta);
    }

    /// Append a conversation entry, chaining it to the previous one. Returns the entry as written so
    /// the live event can carry the same uuid and timestamp.
    pub fn record(&mut self, entry: Map<String, Value>) -> Map<String, Value> {
        let uuid = match entry.get("uuid") {
            Some(Value::String(uuid)) => uuid.clone(),
            _ => uuid::Uuid::new_v4().to_string(),
        };
        let timestamp = match entry.get("timestamp") {
            Some(Value::String(timestamp)) => timestamp.clone(),
            _ => iso_now(),
        };
        // The Node object spread: the standard fields first, the entry's own over them (a key
        // keeps the place it first had), then the uuid and the timestamp.
        let mut full = Map::new();
        full.insert(
            "parentUuid".into(),
            self.last_uuid.clone().map_or(Value::Null, Value::String),
        );
        full.insert("isSidechain".into(), Value::Bool(false));
        full.insert("userType".into(), Value::String("external".into()));
        full.insert("cwd".into(), Value::String(self.cwd.clone()));
        full.insert("sessionId".into(), Value::String(self.session_id.clone()));
        full.insert("harness".into(), Value::String(self.harness.clone()));
        full.extend(entry);
        full.insert("uuid".into(), Value::String(uuid.clone()));
        full.insert("timestamp".into(), Value::String(timestamp));
        self.last_uuid = Some(uuid);
        self.append(&Value::Object(full.clone()));
        full
    }

    fn append(&self, entry: &Value) {
        if self.disabled {
            return;
        }
        // History is a convenience; a full disk must not stop the conversation.
        let written = (|| -> std::io::Result<()> {
            if let Some(parent) = self.file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.file)?;
            file.write_all(format!("{entry}\n").as_bytes())
        })();
        if let Err(error) = written {
            eprintln!("[acp-bridge] could not write transcript: {error}");
        }
    }
}

fn last_conversation_uuid(text: &str) -> Option<String> {
    for line in text.split('\n').rev() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // A torn line is skipped.
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = entry.get("type").and_then(Value::as_str);
        if matches!(kind, Some("user" | "assistant")) {
            if let Some(uuid) = entry.get("uuid").and_then(Value::as_str) {
                return Some(uuid.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn lines(transcript: &HarnessTranscript) -> Vec<Value> {
        std::fs::read_to_string(&transcript.file)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn chains_the_entries_like_claudes_own_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let mut transcript = HarnessTranscript::new(&paths, "opencode", "sess-a", "/work/p", false);
        assert!(!transcript.exists());
        transcript.record_agent_session("ses_1");
        let user = transcript.record(entry(
            json!({ "type": "user", "message": { "role": "user", "content": "hi" } }),
        ));
        let assistant = transcript.record(entry(
            json!({ "type": "assistant", "uuid": "fixed", "timestamp": "t0" }),
        ));

        let written = lines(&transcript);
        assert_eq!(written[0]["type"], "harness-session");
        assert_eq!(written[0]["agentSessionId"], "ses_1");
        assert_eq!(written[1]["parentUuid"], Value::Null);
        assert_eq!(written[2]["parentUuid"], written[1]["uuid"]);
        assert_eq!(written[2]["uuid"], "fixed");
        assert_eq!(written[2]["timestamp"], "t0");
        // What was returned is what was written.
        assert_eq!(Value::Object(user), written[1]);
        assert_eq!(Value::Object(assistant), written[2]);
        assert_eq!(
            written[1]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "parentUuid",
                "isSidechain",
                "userType",
                "cwd",
                "sessionId",
                "harness",
                "type",
                "message",
                "uuid",
                "timestamp"
            ]
        );
        assert!(transcript
            .file
            .starts_with(dir.path().join(".ai-bridge").join("harness-sessions")));
    }

    #[test]
    fn picks_up_where_the_file_left_off() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let path = harness_sessions_path(&paths, "/work/p");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("sess-g.jsonl"),
            format!(
                "{}\n{}\n{}\n{{\"type\":\"assistant\",\"uuid\":\"torn",
                json!({ "type": "harness-session", "harness": "opencode", "agentSessionId": "ses_old", "sessionId": "sess-g", "cwd": "/work/p", "timestamp": "t" }),
                json!({ "type": "user", "uuid": "u-1", "message": { "role": "user", "content": "before" } }),
                json!({ "type": "system", "uuid": "not-a-turn" }),
            ),
        )
        .unwrap();

        let mut transcript = HarnessTranscript::new(&paths, "opencode", "sess-g", "/work/p", false);

        assert!(transcript.exists());
        assert_eq!(transcript.agent_session_id(), Some("ses_old"));
        let next = transcript.record(entry(json!({ "type": "user" })));
        assert_eq!(next["parentUuid"], "u-1");
        // The same agent session is not recorded twice; a replaced one is.
        transcript.record_agent_session("ses_old");
        transcript.record_agent_session("ses_new");
        let metas = lines_text(&transcript).matches("harness-session").count();
        assert_eq!(metas, 2);
    }

    fn lines_text(transcript: &HarnessTranscript) -> String {
        std::fs::read_to_string(&transcript.file).unwrap()
    }

    #[test]
    fn a_disabled_transcript_writes_nothing_and_reads_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let mut transcript = HarnessTranscript::new(&paths, "deepseek", "probe", "/w", true);
        transcript.record_agent_session("x");
        let written = transcript.record(entry(json!({ "type": "user" })));
        assert!(written.contains_key("uuid"));
        assert!(!dir.path().join(".ai-bridge").exists());
    }
}
