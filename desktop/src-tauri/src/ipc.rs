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
use tauri::{AppHandle, Emitter, State, WebviewWindow};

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
    window: WebviewWindow,
    state: State<'_, AppState>,
    message: Value,
) -> Result<(), String> {
    // Tauri already refuses a remote origin. This holds whatever origin a preview's page is on: the
    // dev server of `tauri dev` counts as local, and that page has nothing to say to the core.
    if crate::preview::is_preview_label(window.label()) {
        return Err("A preview has no access to the app.".into());
    }
    let envelope = Envelope::from_value(message).map_err(|e| e.to_string())?;
    state.router.receive(window.label(), envelope);
    Ok(())
}
