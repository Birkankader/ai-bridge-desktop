//! The browser preview window: a page the user typed, in a window of its own, with no IPC.
//!
//! The page is not ours, so nothing here trusts it:
//!
//! * its label starts with [`LABEL_PREFIX`], which no capability names (`capabilities/default.json`
//!   lists the app's own windows) and which `ipc_message` refuses by itself;
//! * it stays on `http` and `https`, never on the app's own origins, and it can start nothing: a
//!   link to another scheme goes nowhere, not to the OS;
//! * the only thing it can say is a navigation to [`SCHEME`], which the guard cancels and hands to
//!   the core as one untrusted string. The core decides what it is worth (`ai_bridge_core::preview`);
//! * it has the OS title bar, a fixed title and the OS drag and drop, so it cannot pose as the app.

use crate::windows;
use ai_bridge_core::host::{PreviewEvent, PreviewEvents};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Every preview window's label begins with this. No window of the app's own does.
pub const LABEL_PREFIX: &str = "preview-";
/// The private scheme of the pick script. Nothing serves it; every navigation to it is cancelled.
const SCHEME: &str = "ai-bridge-preview";
const TITLE: &str = "AI Bridge Preview";
const SIZE: (f64, f64) = (1200.0, 820.0);
/// The one script added to the page. It is web code, and tested as such, so it lives with the panel.
const PICK_SCRIPT: &str =
    include_str!("../../../webview/src/pages/ChatPage/panels/preview_pick.js");

pub fn is_preview_label(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// The preview of the chat window `owner`: one each.
pub fn label_of(owner: &str) -> String {
    format!("{LABEL_PREFIX}{}", windows::sanitize_label(owner))
}

/// Every window of the app itself: where a dialog or a notification may go, unlike someone's page.
pub fn app_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| !is_preview_label(label))
        .map(|(_, window)| window)
        .collect()
}

/// What the guard does with one navigation of the page.
#[derive(Debug, PartialEq, Eq)]
enum Navigation {
    Allow(Option<PreviewEvent>),
    Refuse(Option<PreviewEvent>),
}

/// `dev` is the dev server of a `tauri dev` build, which serves the app itself.
fn classify(url: &Url, dev: Option<&Url>) -> Navigation {
    match url.scheme() {
        SCHEME => Navigation::Refuse(match url.host_str() {
            Some("pick") => url
                .query_pairs()
                .find(|(key, _)| key == "d")
                .map(|(_, value)| PreviewEvent::Picked(value.into_owned())),
            Some("cancel") => Some(PreviewEvent::PickCancelled),
            _ => None,
        }),
        "about" if url.as_str() == "about:blank" => Navigation::Allow(None),
        "http" | "https"
            if !windows::is_app_url(url, dev) && url.host_str() != Some("ipc.localhost") =>
        {
            Navigation::Allow(Some(PreviewEvent::Navigated(url.to_string())))
        }
        _ => Navigation::Refuse(None),
    }
}

fn dev_url(app: &AppHandle) -> Option<Url> {
    tauri::is_dev()
        .then(|| app.config().build.dev_url.clone())
        .flatten()
}

/// Open the preview of `owner` on `url`, or take the one it has there and bring it forward.
pub fn open(app: &AppHandle, owner: &str, url: &str, events: PreviewEvents) -> tauri::Result<()> {
    let target = Url::parse(url).map_err(|_| tauri::Error::InvalidWebviewUrl("preview address"))?;
    let label = label_of(owner);
    if let Some(existing) = app.get_webview_window(&label) {
        existing.navigate(target)?;
        windows::focus(&existing);
        return Ok(());
    }
    let dev = dev_url(app);
    let on_navigation = {
        let events = events.clone();
        move |url: &Url| {
            let (allowed, event) = match classify(url, dev.as_ref()) {
                Navigation::Allow(event) => (true, event),
                Navigation::Refuse(event) => (false, event),
            };
            if let Some(event) = event {
                events(event);
            }
            allowed
        }
    };
    let dev = dev_url(app);
    let handle = app.clone();
    let owner_label = label.clone();
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(target))
        .title(TITLE)
        .inner_size(SIZE.0, SIZE.1)
        .initialization_script(PICK_SCRIPT)
        // The page's own drag and drop, not the app's file drop.
        .disable_drag_drop_handler()
        .on_navigation(on_navigation)
        .on_new_window(move |url, _features| {
            // `target=_blank` and `window.open` stay in this window: a page opens no second one and
            // starts no browser. It could navigate here anyway, so this gives it nothing new.
            if matches!(classify(&url, dev.as_ref()), Navigation::Allow(_)) {
                if let Some(window) = handle.get_webview_window(&owner_label) {
                    if let Err(error) = window.navigate(url) {
                        tracing::debug!(%error, "a new-window target was not followed");
                    }
                }
            }
            NewWindowResponse::Deny
        })
        .build()?;
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            events(PreviewEvent::Closed);
        }
    });
    windows::focus(&window);
    Ok(())
}

fn window_of(app: &AppHandle, owner: &str) -> Option<WebviewWindow> {
    app.get_webview_window(&label_of(owner))
}

/// Tell the page's script, and bring the window forward: the next click belongs in it.
pub fn set_picking(app: &AppHandle, owner: &str, on: bool) -> tauri::Result<bool> {
    let Some(window) = window_of(app, owner) else {
        return Ok(false);
    };
    window.eval(format!(
        "window.__aiBridgePreviewPick&&window.__aiBridgePreviewPick({on})"
    ))?;
    if on {
        windows::focus(&window);
    }
    Ok(true)
}

pub fn close(app: &AppHandle, owner: &str) -> tauri::Result<()> {
    if let Some(window) = window_of(app, owner) {
        window.close()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    fn matches_capability(pattern: &str, label: &str) -> bool {
        match pattern.strip_suffix('*') {
            Some(prefix) => label.starts_with(prefix),
            None => pattern == label,
        }
    }

    fn capability_windows() -> Vec<String> {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        capability["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pattern| pattern.as_str().unwrap().to_owned())
            .collect()
    }

    /// The page of a preview gets no capability at all, and every window of the app keeps its own:
    /// a label the list missed would be a window whose page cannot talk to the core.
    #[test]
    fn no_capability_names_a_preview_window_and_every_app_window_is_named() {
        let patterns = capability_windows();
        let named = |label: &str| patterns.iter().any(|p| matches_capability(p, label));
        for owner in ["main", "settings", "w-0123", "diff-toolu_1"] {
            assert!(!named(&label_of(owner)), "{owner}");
        }
        for label in [
            windows::MAIN_LABEL.to_owned(),
            ai_bridge_core::desktop_state::SETTINGS_LABEL.to_owned(),
            windows::new_panel_id(),
            windows::diff_label("toolu_1"),
        ] {
            assert!(named(&label), "{label}");
            assert!(!is_preview_label(&label), "{label}");
        }
    }

    /// A capability is the only other way a page reaches a command: none may name a remote origin.
    #[test]
    fn no_capability_grants_anything_to_a_remote_origin() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert!(capability.get("remote").is_none(), "{capability}");
        assert_ne!(capability["local"], false, "{capability}");
    }

    #[test]
    fn the_page_stays_on_the_web_and_off_the_app() {
        for allowed in ["http://localhost:3000/", "https://example.test/a?b=1"] {
            assert!(
                matches!(classify(&url(allowed), None), Navigation::Allow(Some(_))),
                "{allowed}"
            );
        }
        assert_eq!(classify(&url("about:blank"), None), Navigation::Allow(None));
        for refused in [
            "tauri://localhost/",
            "http://tauri.localhost/sessions/new",
            "https://tauri.localhost/",
            "http://ipc.localhost/ipc_message",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,x",
            "mailto:a@example.test",
            "ms-settings:privacy",
            "about:srcdoc",
        ] {
            assert_eq!(
                classify(&url(refused), None),
                Navigation::Refuse(None),
                "{refused}"
            );
        }
        // In `tauri dev` the dev server is the app.
        let dev = url("http://localhost:5173");
        assert_eq!(
            classify(&url("http://localhost:5173/sessions/new"), Some(&dev)),
            Navigation::Refuse(None)
        );
    }

    #[test]
    fn a_pick_is_a_cancelled_navigation_that_carries_one_string() {
        let pick = classify(
            &url("ai-bridge-preview://pick?d=%7B%22selector%22%3A%22a%2Bb%20c%22%7D"),
            None,
        );
        assert_eq!(
            pick,
            Navigation::Refuse(Some(PreviewEvent::Picked(r#"{"selector":"a+b c"}"#.into())))
        );
        assert_eq!(
            classify(&url("ai-bridge-preview://cancel"), None),
            Navigation::Refuse(Some(PreviewEvent::PickCancelled))
        );
        for nothing in [
            "ai-bridge-preview://pick",
            "ai-bridge-preview://other?d=x",
            "ai-bridge-preview:",
        ] {
            assert_eq!(
                classify(&url(nothing), None),
                Navigation::Refuse(None),
                "{nothing}"
            );
        }
    }

    #[test]
    fn labels_are_valid_and_one_per_chat_window() {
        assert_eq!(label_of("main"), "preview-main");
        assert_eq!(label_of("w-abc"), "preview-w-abc");
        assert_eq!(label_of("a b"), "preview-a_b");
        assert!(is_preview_label(&label_of("main")));
    }

    /// The script is the only code added to the user's page: it must not reach for IPC.
    #[test]
    fn the_pick_script_has_no_way_to_ipc() {
        for word in [
            "__TAURI",
            "invoke",
            "postMessage",
            "fetch",
            "XMLHttpRequest",
            "sendBeacon",
            "WebSocket",
        ] {
            assert!(!PICK_SCRIPT.contains(word), "{word}");
        }
        assert!(PICK_SCRIPT.contains(&format!("'{SCHEME}://'")));
    }
}
