//! Files dropped on a window from the operating system.
//!
//! The composer attaches files and folders by path (`NATIVE_DROP_ENTRIES` -> `addFileAttachment` /
//! `addFolderAttachment`), so what a drop must give the core is the **real paths**. How they are
//! taken differs per web view.
//!
//! # Windows: WebView2 takes the drop, the page hands its files to Rust
//!
//! Tauri's own drop handling (`dragDropEnabled`) cannot work with the WebView2 runtimes of today.
//! It turns WebView2's drop off (`AllowExternalDrop(false)`) and registers its own OLE drop target on
//! the web view's child windows that exist when the window is built. Those windows are now the
//! WebView2 browser process's, not ours: the registration fails on them, WebView2's own target stays
//! in front, refuses the drop as told, and a file dropped on the window does nothing at all, not
//! even the highlight (seen with runtime 158, 2026-12-03).
//!
//! So on Windows every app window is built without Tauri's handler (`windows.rs`), and WebView2
//! delivers the drop to the page as HTML5 `dragover`/`drop`. A `File` in the page has no path, but
//! WebView2 gives it one to the host: the page posts the dropped files with
//! `chrome.webview.postMessageWithAdditionalObjects` and the text of a JSON object marked
//! [`DROP_MESSAGE_KEY`] ([`take_page_drops`]), and the paths of the `ICoreWebView2File` (or the
//! `ICoreWebView2FileSystemHandle` of a folder) become the same `NATIVE_DROP_ENTRIES` push.
//!
//! The message must be a string. Tauri's IPC handler (wry's, registered first) reads every web
//! message as one and returns an error for anything else, and WebView2 then calls no later handler:
//! an object message never reached this one (checked 2026-12-03). Tauri also takes the string for an
//! `invoke`, fails to parse it and calls `console.error` in the page with
//! ``JSON error: missing field `cmd` ``; the page holds back exactly that one error after a drop
//! (`pageDrop.ts`).
//!
//! # Linux and macOS: Tauri's handler
//!
//! `dragDropEnabled` stays `true` in `tauri.conf.json` for the `main` window (and it is the default
//! for every window the app opens). With it on the page sees no file drag, and the window reports
//! the drop to Rust with the real paths ([`on_drag_drop`]). The "drop here" highlight follows the
//! window's drag events there (`useDesktopDropHighlight`).
//!
//! Either way the drop is pushed to the window that received it, in the payload the webview
//! already handles: `ai_bridge_core::files::native_drop`.

use ai_bridge_core::files::native_drop::push_native_drop;
use ai_bridge_core::Services;
use std::sync::Arc;
use tauri::{DragDropEvent, Manager, Window};

/// The key of the web message the page posts with the files of a drop (the text
/// `{"aiBridgeNativeDrop":true}`, `webview/src/pages/ChatPage/ChatInput/hooks/pageDrop.ts`).
#[cfg_attr(not(windows), allow(dead_code))]
pub const DROP_MESSAGE_KEY: &str = "aiBridgeNativeDrop";

/// Called for every window's drag-and-drop event. Only the drop itself matters: hovering needs no
/// answer.
pub fn on_drag_drop(window: &Window, event: &DragDropEvent) {
    let DragDropEvent::Drop { paths, .. } = event else {
        return;
    };
    push(window.app_handle(), window.label(), paths);
}

/// The window label is the connection (`panelId`).
fn push(app: &tauri::AppHandle, label: &str, paths: &[std::path::PathBuf]) {
    let Some(services) = app.try_state::<Arc<Services>>() else {
        return;
    };
    push_native_drop(services.sink.as_ref(), label, paths);
}

/// Whether a web message (the string the page posted) is the page's drop message.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_drop_message(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .is_some_and(|message| message[DROP_MESSAGE_KEY] == true)
}

/// Takes the files the window's own page posts after a drop (see the module comment) and pushes
/// their paths to that window. Registered once per window, right after it is built.
#[cfg(windows)]
pub fn take_page_drops(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2File, ICoreWebView2FileSystemHandle, ICoreWebView2WebMessageReceivedEventArgs2,
    };
    use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
    use windows_core::{Interface, PWSTR};

    let label = window.label().to_owned();
    let app = window.app_handle().clone();
    let registered = window.with_webview(move |platform| {
        // SAFETY: COM calls on the window thread, where `with_webview` runs this.
        let core = match unsafe { platform.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(error) => {
                tracing::warn!(window = %label, %error, "files dropped on the window are not taken");
                return;
            }
        };
        let window_label = label.clone();
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut message = PWSTR::null();
            // SAFETY: reads into a local; the arguments are valid for the call. A message that is
            // not a string is not a drop.
            if unsafe { args.TryGetWebMessageAsString(&mut message) }.is_err() {
                return Ok(());
            }
            if !is_drop_message(&take_pwstr(message)) {
                return Ok(());
            }
            let Ok(args) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>() else {
                tracing::warn!(window = %window_label, "this WebView2 gives no paths of dropped files");
                return Ok(());
            };
            // SAFETY: as above.
            let objects = unsafe { args.AdditionalObjects()? };
            let mut count = 0u32;
            // SAFETY: as above.
            unsafe { objects.Count(&mut count)? };
            let mut paths = Vec::with_capacity(count as usize);
            for index in 0..count {
                // SAFETY: an index below the collection's own count.
                let Ok(object) = (unsafe { objects.GetValueAtIndex(index) }) else {
                    continue;
                };
                let mut path = PWSTR::null();
                // SAFETY: reads into a local from the object the collection holds.
                let read = if let Ok(file) = object.cast::<ICoreWebView2File>() {
                    unsafe { file.Path(&mut path) }
                } else if let Ok(handle) = object.cast::<ICoreWebView2FileSystemHandle>() {
                    unsafe { handle.Path(&mut path) }
                } else {
                    continue;
                };
                if read.is_ok() {
                    paths.push(std::path::PathBuf::from(take_pwstr(path)));
                }
            }
            tracing::info!(window = %window_label, files = paths.len(), "files dropped on the window");
            push(&app, &window_label, &paths);
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: registers the handler on the window's own web view, on its thread.
        if let Err(error) = unsafe { core.add_WebMessageReceived(&handler, &mut token) } {
            tracing::warn!(window = %label, %error, "files dropped on the window are not taken");
        }
    });
    if let Err(error) = registered {
        tracing::warn!(window = window.label(), %error, "files dropped on the window are not taken");
    }
}

/// WebKit's drops reach Rust through Tauri's handler ([`on_drag_drop`]).
#[cfg(not(windows))]
pub fn take_page_drops(_window: &tauri::WebviewWindow) {}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("valid JSON")
    }

    /// Only the page's own drop message is taken: a string, another object or Tauri's own IPC
    /// message is not a drop.
    #[test]
    fn only_the_pages_drop_message_is_a_drop() {
        assert!(super::is_drop_message(r#"{"aiBridgeNativeDrop":true}"#));
        assert!(!super::is_drop_message(r#""aiBridgeNativeDrop""#));
        assert!(!super::is_drop_message(r#"{"aiBridgeNativeDrop":"yes"}"#));
        assert!(!super::is_drop_message(
            r#"{"cmd":"ipc_message","payload":{}}"#
        ));
        assert!(!super::is_drop_message("not json"));
    }

    /// Tauri's handler is what Linux and macOS take a drop with: with it off, WebKit gives the
    /// page `drop` events with no paths and files could not be attached by path. (On Windows each
    /// window is built without it, see the module comment.)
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
            serde_json::json!([
                "main",
                "settings",
                "w-*",
                "diff-*",
                "dictation",
                "voice-control",
                "voice-card"
            ])
        );
        assert!(capability["windows"].is_null());
    }
}
