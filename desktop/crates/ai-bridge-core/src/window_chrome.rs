//! The one push that tells a window its own frame changed.
//!
//! The app crate sees the window system; the webview must know when a window was
//! maximized by snapping or the keyboard, so its maximize button can draw "restore".
//! Like a native drop ([`crate::files::native_drop`]), this is an envelope the app
//! crate hands to the sink of the core, not a question for the [`crate::Host`].
//!
//! ```json
//! { "type": "WINDOW_STATE_CHANGED", "payload": { "maximized": true } }
//! ```

use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use serde_json::{json, Map};

/// The push for one window's maximize state.
pub fn window_state_envelope(maximized: bool) -> Envelope {
    let payload = Map::from_iter([("maximized".to_owned(), json!(maximized))]);
    Envelope::to_connection(MessageType::WINDOW_STATE_CHANGED, payload, None)
}

/// Tell the dictation window that its shortcut was pressed again: it stops listening and closes once
/// the last words are typed. The app crate sees the shortcut, so this is a push it hands to the sink,
/// like the maximize state. Returns whether it was delivered.
pub fn push_stop_system_dictation(sink: &dyn Sink, connection: &str) -> bool {
    let envelope = Envelope::to_connection(MessageType::STOP_SYSTEM_DICTATION, Map::new(), None);
    match sink.send_to(connection, envelope) {
        Ok(()) => true,
        Err(error) => {
            tracing::debug!(%connection, %error, "could not tell the dictation window to stop");
            false
        }
    }
}

/// Tell the voice control bar that its shortcut is held down (the user talks) or was let go.
pub fn push_voice_control_talk(sink: &dyn Sink, connection: &str, down: bool) -> bool {
    let talk = if down { "down" } else { "up" };
    let payload = Map::from_iter([("talk".to_owned(), json!(talk))]);
    let envelope = Envelope::to_connection(MessageType::VOICE_CONTROL_EVENT, payload, None);
    match sink.send_to(connection, envelope) {
        Ok(()) => true,
        Err(error) => {
            tracing::debug!(%connection, %error, "could not tell the voice control bar");
            false
        }
    }
}

/// Tell the window `connection` whether it is maximized. Returns whether it was delivered.
pub fn push_window_state(sink: &dyn Sink, connection: &str, maximized: bool) -> bool {
    match sink.send_to(connection, window_state_envelope(maximized)) {
        Ok(()) => true,
        Err(error) => {
            tracing::debug!(%connection, %error, "could not deliver the window state");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::SinkError;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        sent: Mutex<Vec<(String, Envelope)>>,
    }

    impl Sink for Recorder {
        fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
            self.sent
                .lock()
                .unwrap()
                .push((connection.to_owned(), envelope));
            Ok(())
        }
        fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
            unreachable!("a window state goes to one window")
        }
    }

    #[test]
    fn the_push_names_the_window_and_carries_only_the_state() {
        let sink = Recorder::default();
        assert!(push_window_state(&sink, "w-1", true));
        let sent = sink.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "w-1");
        assert_eq!(sent[0].1.kind, "WINDOW_STATE_CHANGED");
        assert_eq!(
            sent[0].1.payload.clone().unwrap(),
            json!({ "maximized": true })
        );
    }
}
