//! Telling the user which keys in their Claude settings may be behind an authentication error.
//!
//! Ports `backend/src/core/features/auth-diagnosis.ts` (+ `getEnvApiKeys` of
//! `claude-settings.ts`) and `auth-diagnosis.test.ts`. When a CLI turn fails with something that
//! looks like an authentication error and the user's Claude settings `env` holds API keys, the
//! session gets an `AUTH_ERROR_DIAGNOSIS` naming them: an expired key in `settings.json` wins over
//! a working login, which is a frequent and baffling cause.

use crate::protocol::MessageType;
use crate::sessions::LiveSessions;
use crate::settings::claude::read_claude_settings;
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::OnceLock;

/// `.` in a JavaScript pattern stops at a line terminator.
const DOT: &str = "[^\\n\\r\\u{2028}\\u{2029}]";

fn auth_error_patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            format!("invalid{DOT}?api{DOT}?key"),
            "authentication".to_owned(),
            "unauthorized".to_owned(),
            format!("invalid{DOT}?x-api-key"),
            format!("permission{DOT}?denied{DOT}*api"),
            format!("expired{DOT}*key|key{DOT}*expired"),
            format!("invalid{DOT}*token"),
            "could not validate credentials".to_owned(),
        ]
        .iter()
        .map(|pattern| {
            RegexBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .expect("a fixed pattern")
        })
        .collect()
    })
}

/// `\b401\b`, with JavaScript's ASCII word characters.
fn mentions_401(message: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    message.match_indices("401").any(|(at, found)| {
        let before = message[..at].chars().next_back();
        let after = message[at + found.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// Whether the given message looks like an authentication error.
pub fn is_auth_error(message: &str) -> bool {
    mentions_401(message)
        || auth_error_patterns()
            .iter()
            .any(|pattern| pattern.is_match(message))
}

/// An env entry whose key name matches `API_KEY_PATTERNS` is treated as an API key:
/// `ANTHROPIC_API_KEY`, `CLAUDE_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, or any name ending in
/// `API_KEY`, `API_TOKEN` or `AUTH_TOKEN` (case-insensitive).
fn is_api_key_name(name: &str) -> bool {
    let upper = name.to_uppercase();
    ["API_KEY", "API_TOKEN", "AUTH_TOKEN"]
        .iter()
        .any(|suffix| upper.ends_with(suffix))
}

/// `getEnvApiKeys`: the names of the API-key variables in the Claude settings `env`.
pub async fn get_env_api_keys(claude_config_dir: &Path) -> Vec<String> {
    let settings = read_claude_settings(claude_config_dir).await;
    match settings.get("env") {
        Some(Value::Object(env)) => env
            .keys()
            .filter(|key| is_api_key_name(key))
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

/// Check if the error is auth-related and the env has API keys; if so, broadcast
/// `AUTH_ERROR_DIAGNOSIS` to the session. Silently does nothing if the error is not auth-related
/// or no env API keys are found.
pub async fn diagnose_auth_error(
    sessions: &LiveSessions,
    claude_config_dir: &Path,
    session_id: &str,
    error_message: &str,
) {
    if !is_auth_error(error_message) {
        return;
    }
    let env_api_keys = get_env_api_keys(claude_config_dir).await;
    if env_api_keys.is_empty() {
        return;
    }
    let message = format!(
        "Authentication error detected. The following API keys are set in ~/.claude/settings.json env: {}. These keys may be expired or invalid.",
        env_api_keys.join(", ")
    );
    let mut payload = Map::new();
    payload.insert("envApiKeys".into(), json!(env_api_keys));
    payload.insert("message".into(), Value::String(message));
    sessions.broadcast_to_session(session_id, MessageType::AUTH_ERROR_DIAGNOSIS, payload, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::Connections;
    use crate::testing::RecordingSink;
    use std::sync::Arc;

    // --- isAuthError ---------------------------------------------------------------------------

    #[test]
    fn detects_the_authentication_patterns() {
        for message in [
            "invalid api key",
            "Invalid API Key provided",
            "Authentication failed",
            "Unauthorized access",
            "HTTP 401 error",
            "Your API key has expired",
            "invalid x-api-key provided",
            "invalid token received",
            "could not validate credentials",
        ] {
            assert!(is_auth_error(message), "{message}");
        }
    }

    #[test]
    fn does_not_detect_unrelated_errors() {
        for message in [
            "Connection timeout",
            "Rate limit exceeded",
            "Internal server error",
        ] {
            assert!(!is_auth_error(message), "{message}");
        }
    }

    #[test]
    fn does_not_match_401_inside_longer_numbers() {
        assert!(!is_auth_error("error code 14010"));
        assert!(!is_auth_error("code4010"));
        assert!(is_auth_error("(401)"));
        assert!(is_auth_error("401"));
    }

    // --- diagnoseAuthError -----------------------------------------------------------------------

    struct Rig {
        dir: tempfile::TempDir,
        sink: Arc<RecordingSink>,
        sessions: Arc<LiveSessions>,
    }

    impl Rig {
        fn new(settings: Option<&str>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            if let Some(text) = settings {
                std::fs::write(dir.path().join("settings.json"), text).unwrap();
            }
            let sink = Arc::new(RecordingSink::default());
            let connections = Arc::new(Connections::new());
            let sessions = LiveSessions::new(sink.clone(), connections.clone());
            connections.add("w1");
            sessions.subscribe("w1", "session-1", None);
            Self {
                dir,
                sink,
                sessions,
            }
        }

        async fn diagnose(&self, message: &str) {
            diagnose_auth_error(&self.sessions, self.dir.path(), "session-1", message).await;
        }
    }

    #[tokio::test]
    async fn broadcasts_the_diagnosis_when_an_auth_error_meets_env_keys() {
        let rig = Rig::new(Some(r#"{"env":{"ANTHROPIC_API_KEY":"x","PATH":"y"}}"#));
        rig.diagnose("invalid api key").await;
        let sent = rig.sink.sent_to("w1");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].kind, "AUTH_ERROR_DIAGNOSIS");
        assert_eq!(sent[0].session_id.as_deref(), Some("session-1"));
        let payload = sent[0].payload.as_ref().unwrap();
        assert_eq!(payload["envApiKeys"], json!(["ANTHROPIC_API_KEY"]));
        assert!(payload["message"]
            .as_str()
            .unwrap()
            .contains("ANTHROPIC_API_KEY"));
    }

    #[tokio::test]
    async fn broadcasts_nothing_when_the_error_is_not_auth_related() {
        let rig = Rig::new(Some(r#"{"env":{"ANTHROPIC_API_KEY":"x"}}"#));
        rig.diagnose("Connection timeout").await;
        assert!(rig.sink.sent_to("w1").is_empty());
    }

    #[tokio::test]
    async fn broadcasts_nothing_when_no_env_api_keys_are_found() {
        for settings in [
            None,
            Some(r#"{"env":{"PATH":"y"}}"#),
            Some(r#"{"env":["ANTHROPIC_API_KEY"]}"#),
            Some(r#"{}"#),
        ] {
            let rig = Rig::new(settings);
            rig.diagnose("invalid api key").await;
            assert!(rig.sink.sent_to("w1").is_empty(), "{settings:?}");
        }
    }

    #[tokio::test]
    async fn names_every_key_found() {
        let rig = Rig::new(Some(
            r#"{"env":{"ANTHROPIC_API_KEY":"a","CLAUDE_API_KEY":"b","MY_AUTH_TOKEN":"c","OTHER":"d"}}"#,
        ));
        rig.diagnose("Authentication failed").await;
        let sent = rig.sink.sent_to("w1");
        let payload = sent[0].payload.as_ref().unwrap();
        assert_eq!(
            payload["envApiKeys"],
            json!(["ANTHROPIC_API_KEY", "CLAUDE_API_KEY", "MY_AUTH_TOKEN"])
        );
        assert!(payload["message"]
            .as_str()
            .unwrap()
            .contains("ANTHROPIC_API_KEY, CLAUDE_API_KEY, MY_AUTH_TOKEN"));
    }
}
