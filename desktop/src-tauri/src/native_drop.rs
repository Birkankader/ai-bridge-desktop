//! Files dropped on a window from the operating system.
//!
//! # The decision: Tauri's drop handling stays on
//!
//! `dragDropEnabled` is `true` in `tauri.conf.json` for the `main` window (and it is the default for
//! every window the app opens). With it on, the webview never sees a file drag: on Windows
//! (WebView2) HTML5 `dragover`/`drop` events do not reach the page, and the window reports the drop
//! to Rust instead, **with the real paths**. With it off the page does get `drop`, but only
//! `File` objects without a path: a file or a folder could not be attached by path, and a folder
//! not at all. The composer attaches files and folders by path (`NATIVE_DROP_ENTRIES` ->
//! `addFileAttachment` / `addFolderAttachment`), so the paths are what is needed.
//!
//! The webview's own drag-and-drop does not depend on the HTML5 events (the dock editor sorts with
//! `@dnd-kit`, which is pointer based), so nothing else is lost.
//!
//! What is lost with it on, and why it is acceptable:
//!
//! * the composer's "drop here" highlight: it is driven by `dragover`, which no longer arrives;
//! * a dropped image file arrives as a path (an attachment chip the CLI reads by path), not as
//!   inline image data;
//! * text and web images dragged from a browser are not files and are not delivered.
//!
//! The drop is pushed to the window that received it, in the payload the webview already
//! handles: `ai_bridge_core::files::native_drop`.

use ai_bridge_core::files::native_drop::push_native_drop;
use ai_bridge_core::Services;
use std::sync::Arc;
use tauri::{DragDropEvent, Manager, Window};

/// Called for every window's drag-and-drop event. Only the drop itself matters: hovering needs no
/// answer.
pub fn on_drag_drop(window: &Window, event: &DragDropEvent) {
    let DragDropEvent::Drop { paths, .. } = event else {
        return;
    };
    let Some(services) = window.app_handle().try_state::<Arc<Services>>() else {
        return;
    };
    // The window label is the connection (`panelId`).
    push_native_drop(services.sink.as_ref(), window.label(), paths);
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("valid JSON")
    }

    /// The setting the whole design above rests on: with it off, the webview gets `drop` events
    /// with no paths and files could not be attached by path.
    #[test]
    fn tauris_drop_handling_is_on_for_the_main_window() {
        let conf = json(include_str!("../tauri.conf.json"));
        let main = conf["app"]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["label"] == "main")
            .expect("a main window");
        assert_eq!(main["dragDropEnabled"], true);
    }

    /// The dialog and notification plugins are used from Rust (`DesktopHost`). Granting them to the
    /// webview would let the page call them directly, around PICK_FILES and SHOW_NOTIFICATION.
    #[test]
    fn the_webview_is_not_granted_the_dialog_or_notification_plugins() {
        let capability = json(include_str!("../capabilities/default.json"));
        let permissions: Vec<&str> = capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(permissions, vec!["core:default"]);
        // By web view, never by window: a window's label would also grant the preview web view
        // that the chat window holds.
        assert_eq!(
            capability["webviews"],
            serde_json::json!(["main", "settings", "w-*", "diff-*", "dictation"])
        );
        assert!(capability["windows"].is_null());
    }
}
