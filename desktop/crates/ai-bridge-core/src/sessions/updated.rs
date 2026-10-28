//! The `SESSIONS_UPDATED` push: "the list of sessions changed, update your copy".
//!
//! Node built the payload inline at each of its four senders: the session driver at the end of
//! every turn (`upsert` - `sessionDir` lets a window listing another project skip it instead of
//! reloading its whole list), fork (`upsert`), delete and rename. The shape is
//! `{ action, session: { sessionId, ... } }`; one builder keeps the senders from drifting.

use serde_json::{json, Map, Value};

/// `upsert`: a session appeared or moved (a turn ended, a branch was forked).
pub const ACTION_UPSERT: &str = "upsert";
/// `delete`: a session's transcript is gone.
pub const ACTION_DELETE: &str = "delete";
/// `rename`: the user gave a session a title.
pub const ACTION_RENAME: &str = "rename";

/// The payload to broadcast with `MessageType::SESSIONS_UPDATED`.
pub fn sessions_updated_payload(action: &str, session: Value) -> Map<String, Value> {
    let mut payload = Map::new();
    payload.insert("action".into(), action.into());
    payload.insert("session".into(), session);
    payload
}

/// `{ action: 'upsert', session: { sessionId, sessionDir } }`
pub fn upsert_payload(session_id: &str, session_dir: &str) -> Map<String, Value> {
    sessions_updated_payload(
        ACTION_UPSERT,
        json!({ "sessionId": session_id, "sessionDir": session_dir }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payload_is_the_action_then_the_session() {
        assert_eq!(
            serde_json::to_string(&upsert_payload("s1", "/w")).unwrap(),
            r#"{"action":"upsert","session":{"sessionId":"s1","sessionDir":"/w"}}"#
        );
        assert_eq!(
            serde_json::to_string(&sessions_updated_payload(
                ACTION_RENAME,
                json!({ "sessionId": "s1", "title": "T" })
            ))
            .unwrap(),
            r#"{"action":"rename","session":{"sessionId":"s1","title":"T"}}"#
        );
        assert_eq!(
            serde_json::to_string(&sessions_updated_payload(
                ACTION_DELETE,
                json!({ "sessionId": "s1" })
            ))
            .unwrap(),
            r#"{"action":"delete","session":{"sessionId":"s1"}}"#
        );
    }
}
