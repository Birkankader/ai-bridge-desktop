//! The IPC transport: one command in, one event out.
//!
//! * UI to Rust: the `ipc_message` command carries exactly the envelope the WebSocket carried. It
//!   returns at once; the answer arrives as an event. The command is deliberately **not** `async`:
//!   Tauri runs an async command on its own task, so two messages sent one after the other could
//!   reach the router in the other order. A plain command runs in the order the webview sent its
//!   messages, and the router's queue keeps that order from there on (`Router::receive`).
//! * Rust to UI: the `ipc-push` event carries the envelope. A response or a per-connection push goes
//!   to the window that asked (`emit_to` its label); a broadcast goes to every window.
//!
//! A window is connected from its first `ipc_message` (the connector sends `CLIENT_INFO` first) until
//! it is destroyed.

use ai_bridge_core::{Envelope, Router, Sink, SinkError};
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State, Webview};

/// The event every message to the UI goes out on.
pub const PUSH_EVENT: &str = "ipc-push";

pub struct AppState {
    pub router: Arc<Router>,
}

/// [`Sink`] over Tauri events.
pub struct TauriSink {
    app: AppHandle,
}

impl TauriSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Sink for TauriSink {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.app
            .emit_to(connection, PUSH_EVENT, envelope)
            .map_err(|e| SinkError(e.to_string()))
    }

    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.app
            .emit(PUSH_EVENT, envelope)
            .map_err(|e| SinkError(e.to_string()))
    }
}

/// Every message from the UI. `Err` only for a malformed envelope (no `type`); the connector turns a
/// failed call into an `ERROR` locally, so nothing else is rejected here: an unhandled type is
/// answered by the router, over the event, like any other request.
///
/// `receive` only takes a lock, queues and spawns - the handler itself runs on the async runtime -
/// so running it on the command's thread costs next to nothing.
#[tauri::command]
pub fn ipc_message(
    // The web view that sent it, not its window: a preview is a second web view inside a chat
    // window, and asked as a `WebviewWindow` it would answer with that window's label.
    webview: Webview,
    state: State<'_, AppState>,
    message: Value,
) -> Result<(), String> {
    // Tauri already refuses a remote origin. This holds whatever origin a preview's page is on: the
    // dev server of `tauri dev` counts as local, and that page has nothing to say to the core.
    if !is_app_page(webview.label(), webview.window().label()) {
        return Err("A preview has no access to the app.".into());
    }
    let envelope = Envelope::from_value(message).map_err(|e| e.to_string())?;
    state.router.receive(webview.label(), envelope);
    Ok(())
}

/// Whether a web view is a window's own page: it has its window's label, and that is not a
/// preview's. Any other web view in a window is someone else's page.
fn is_app_page(webview: &str, window: &str) -> bool {
    webview == window && !crate::preview::is_preview_label(webview)
}

#[cfg(test)]
mod tests {
    use super::is_app_page;

    /// A window's own page has its window's label. A preview is a second web view of a chat window,
    /// under its own label, and is not one: asked by window it would look like the chat itself.
    #[test]
    fn only_a_windows_own_page_may_speak_to_the_core() {
        for label in ["main", "settings", "w-0123", "diff-toolu_1"] {
            assert!(is_app_page(label, label), "{label}");
        }
        assert!(!is_app_page("preview-main", "main"));
        assert!(!is_app_page("preview-w-0123", "w-0123"));
        assert!(!is_app_page("anything-else", "main"));
        // A window that was itself labelled as a preview, as before previews were embedded.
        assert!(!is_app_page("preview-main", "preview-main"));
    }
}
