//! The IPC envelope.
//!
//! Shapes replicated from the Node backend, byte for byte (key order included):
//!
//! | Constructor | Node source |
//! |---|---|
//! | [`Envelope::to_connection`] | `ConnectionManager.sendTo`, `backend/src/ws/connection-manager.ts:464-478` |
//! | [`Envelope::to_session`] | `broadcastToSession`, same file `:510-515` |
//! | [`Envelope::broadcast`] | `broadcastToAll`, same file `:528-532` |
//!
//! Responses name their request in the payload (`requestId`), and `sendTo` lifts that value onto
//! the envelope as well - where the webview `Bridge` matches ACK/ERROR (`Bridge.ts` `handleMessage`).

use serde::Serialize;
use serde_json::{Map, Value};

/// Milliseconds since the Unix epoch (`Date.now()`).
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `{ type, requestId?, sessionId?, payload?, timestamp }`
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "requestId", skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    /// Always set on messages we send. Inbound messages may omit it (`CLIENT_INFO` does).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    #[error("message is not a JSON object")]
    NotAnObject,
    #[error("message has no string `type`")]
    MissingType,
}

impl Envelope {
    /// Parse an inbound message. Lenient the way the Node server was: only `type` is required.
    pub fn from_value(value: Value) -> Result<Self, EnvelopeError> {
        let Value::Object(mut map) = value else {
            return Err(EnvelopeError::NotAnObject);
        };
        let kind = match map.remove("type") {
            Some(Value::String(kind)) if !kind.is_empty() => kind,
            _ => return Err(EnvelopeError::MissingType),
        };
        let string = |map: &mut Map<String, Value>, key: &str| match map.remove(key) {
            Some(Value::String(s)) if !s.is_empty() => Some(s),
            _ => None,
        };
        let request_id = string(&mut map, "requestId");
        let session_id = string(&mut map, "sessionId");
        let timestamp = map.remove("timestamp").and_then(|t| {
            t.as_u64()
                .or_else(|| t.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        });
        Ok(Self {
            kind,
            request_id,
            session_id,
            payload: map.remove("payload"),
            timestamp,
        })
    }

    /// `sendTo(connectionId, type, payload, sessionId?)`: one message for one connection.
    ///
    /// `requestId` is lifted from the payload onto the envelope when it is a non-empty string.
    pub fn to_connection(
        kind: impl AsRef<str>,
        payload: Map<String, Value>,
        session_id: Option<&str>,
    ) -> Self {
        let request_id = payload
            .get("requestId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        Self {
            kind: kind.as_ref().to_owned(),
            request_id,
            session_id: session_id.filter(|s| !s.is_empty()).map(str::to_owned),
            payload: Some(Value::Object(payload)),
            timestamp: Some(now_ms()),
        }
    }

    /// `broadcastToSession`: carries the session id, never a request id.
    pub fn to_session(
        session_id: &str,
        kind: impl AsRef<str>,
        payload: Map<String, Value>,
    ) -> Self {
        Self {
            kind: kind.as_ref().to_owned(),
            request_id: None,
            session_id: Some(session_id.to_owned()),
            payload: Some(Value::Object(payload)),
            timestamp: Some(now_ms()),
        }
    }

    /// `broadcastToAll`: `{ type, payload, timestamp }`.
    pub fn broadcast(kind: impl AsRef<str>, payload: Map<String, Value>) -> Self {
        Self {
            kind: kind.as_ref().to_owned(),
            request_id: None,
            session_id: None,
            payload: Some(Value::Object(payload)),
            timestamp: Some(now_ms()),
        }
    }

    /// The payload as an object, when it is one.
    pub fn payload_object(&self) -> Option<&Map<String, Value>> {
        self.payload.as_ref().and_then(Value::as_object)
    }

    /// `payload[key]`
    pub fn payload_value(&self, key: &str) -> Option<&Value> {
        self.payload_object().and_then(|p| p.get(key))
    }

    /// `payload[key]` when it is a string (empty strings included).
    pub fn payload_str(&self, key: &str) -> Option<&str> {
        self.payload_value(key).and_then(Value::as_str)
    }

    /// `payload[key]` when it is a string and not empty (`if (workingDir)` in the Node handlers).
    pub fn payload_non_empty_str(&self, key: &str) -> Option<&str> {
        self.payload_str(key).filter(|s| !s.is_empty())
    }

    pub fn payload_bool(&self, key: &str) -> Option<bool> {
        self.payload_value(key).and_then(Value::as_bool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    #[test]
    fn send_to_lifts_the_request_id_and_keeps_the_payload_as_built() {
        let env = Envelope::to_connection(
            "ACK",
            object(json!({ "requestId": "r-1", "status": "ok" })),
            None,
        );
        let text = serde_json::to_string(&env).unwrap();
        // Key order as the Node server wrote it: type, requestId, payload, timestamp.
        assert!(
            text.starts_with(
                r#"{"type":"ACK","requestId":"r-1","payload":{"requestId":"r-1","status":"ok"},"timestamp":"#
            ),
            "{text}"
        );
        assert!(!text.contains("sessionId"));
    }

    #[test]
    fn send_to_without_a_request_id_has_none_on_the_envelope() {
        let env = Envelope::to_connection("BRIDGE_READY", Map::new(), None);
        let value = serde_json::to_value(&env).unwrap();
        assert_eq!(value["type"], "BRIDGE_READY");
        assert_eq!(value["payload"], json!({}));
        assert!(value.get("requestId").is_none());
        assert!(value["timestamp"].is_u64());
    }

    #[test]
    fn an_empty_or_non_string_request_id_is_not_lifted() {
        for id in [json!(""), json!(7), json!(null)] {
            let env = Envelope::to_connection("ACK", object(json!({ "requestId": id })), None);
            assert_eq!(env.request_id, None);
        }
    }

    #[test]
    fn send_to_with_a_session_puts_it_after_the_request_id() {
        let env = Envelope::to_connection("X", object(json!({ "requestId": "r" })), Some("s-1"));
        let text = serde_json::to_string(&env).unwrap();
        assert!(
            text.starts_with(r#"{"type":"X","requestId":"r","sessionId":"s-1","payload""#),
            "{text}"
        );
    }

    #[test]
    fn broadcast_is_type_payload_timestamp_only() {
        let env = Envelope::broadcast(
            "SETTINGS_CHANGED",
            object(json!({ "requestId": "ignored", "a": 1 })),
        );
        let text = serde_json::to_string(&env).unwrap();
        assert!(
            text.starts_with(
                r#"{"type":"SETTINGS_CHANGED","payload":{"requestId":"ignored","a":1},"timestamp":"#
            ),
            "{text}"
        );
    }

    #[test]
    fn session_broadcast_carries_the_session_id_before_the_payload() {
        let env = Envelope::to_session("s-9", "CLI_EVENT", Map::new());
        let text = serde_json::to_string(&env).unwrap();
        assert!(
            text.starts_with(r#"{"type":"CLI_EVENT","sessionId":"s-9","payload":{},"timestamp":"#),
            "{text}"
        );
    }

    #[test]
    fn parses_what_the_webview_sends() {
        let env = Envelope::from_value(json!({
            "type": "GET_SETTINGS",
            "requestId": "1730000000000-abc",
            "payload": { "workingDir": "C:\\p" },
            "timestamp": 1730000000000u64
        }))
        .unwrap();
        assert_eq!(env.kind, "GET_SETTINGS");
        assert_eq!(env.request_id.as_deref(), Some("1730000000000-abc"));
        assert_eq!(env.payload_str("workingDir"), Some("C:\\p"));
        assert_eq!(env.timestamp, Some(1730000000000));
    }

    #[test]
    fn client_info_has_no_timestamp_and_that_is_fine() {
        let env = Envelope::from_value(
            json!({ "type": "CLIENT_INFO", "payload": { "userAgent": "UA" } }),
        )
        .unwrap();
        assert_eq!(env.timestamp, None);
        assert_eq!(env.payload_str("userAgent"), Some("UA"));
        assert_eq!(env.request_id, None);
    }

    #[test]
    fn rejects_what_is_not_a_message() {
        assert_eq!(
            Envelope::from_value(json!([1])),
            Err(EnvelopeError::NotAnObject)
        );
        assert_eq!(
            Envelope::from_value(json!({ "payload": {} })),
            Err(EnvelopeError::MissingType)
        );
        assert_eq!(
            Envelope::from_value(json!({ "type": 4 })),
            Err(EnvelopeError::MissingType)
        );
    }

    #[test]
    fn payload_accessors_tolerate_a_missing_or_non_object_payload() {
        let env = Envelope::from_value(json!({ "type": "X", "payload": "text" })).unwrap();
        assert_eq!(env.payload_object(), None);
        assert_eq!(env.payload_str("a"), None);
        let env = Envelope::from_value(json!({ "type": "X", "payload": { "a": "", "b": true } }))
            .unwrap();
        assert_eq!(env.payload_str("a"), Some(""));
        assert_eq!(env.payload_non_empty_str("a"), None);
        assert_eq!(env.payload_bool("b"), Some(true));
    }
}
