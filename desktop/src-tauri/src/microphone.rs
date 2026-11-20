//! The microphone of the app's own pages. The composer records speech for its speech-to-text
//! button; WebView2 would otherwise ask with a prompt of its own, drawn in the page and remembered
//! per page address, which is a browser's question about a web site and not one about this app.
//! Only the app's own page address is answered, and only for the microphone: every other permission,
//! and every other address (the browser preview has a web view of its own and never gets this
//! handler), keeps WebView2's own answer. macOS and Linux ask through the operating system.
use tauri::WebviewWindow;

/// Whether a permission request comes from the app's own page: the bundled page on Windows, or the
/// Vite dev server a debug build loads.
fn is_app_page(uri: &str) -> bool {
    let app = ["http://tauri.localhost/", "https://tauri.localhost/"];
    if app.iter().any(|origin| uri.starts_with(origin)) {
        return true;
    }
    cfg!(debug_assertions) && uri.starts_with("http://localhost:5173/")
}

/// Lets the window's own page use the microphone without WebView2's prompt. Registered once per
/// window, right after it is built.
#[cfg(windows)]
pub fn allow_for_app_page(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    };
    use webview2_com::PermissionRequestedEventHandler;

    let label = window.label().to_owned();
    let registered = window.with_webview(move |platform| {
        // SAFETY: COM calls on the window thread, where `with_webview` runs this.
        let core = match unsafe { platform.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(error) => {
                tracing::debug!(window = %label, %error, "microphone permission is left to WebView2");
                return;
            }
        };
        let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            // SAFETY: reads into a local; the arguments are valid for the call.
            unsafe { args.PermissionKind(&mut kind)? };
            if kind != COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                return Ok(());
            }
            let mut uri = windows_core::PWSTR::null();
            // SAFETY: as above; the string is taken and freed by `take_pwstr`.
            unsafe { args.Uri(&mut uri)? };
            let uri = webview2_com::take_pwstr(uri);
            if is_app_page(&uri) {
                // SAFETY: as above.
                unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)? };
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: registers the handler on the window's own web view, on its thread.
        if let Err(error) = unsafe { core.add_PermissionRequested(&handler, &mut token) } {
            tracing::debug!(window = %label, %error, "microphone permission is left to WebView2");
        }
    });
    if let Err(error) = registered {
        tracing::debug!(window = window.label(), %error, "microphone permission is left to WebView2");
    }
}

/// WebKit asks through the operating system; nothing is registered.
#[cfg(not(windows))]
pub fn allow_for_app_page(_window: &WebviewWindow) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_app_page_is_answered() {
        assert!(is_app_page("http://tauri.localhost/"));
        assert!(is_app_page("http://tauri.localhost/index.html#/chat"));
        assert!(!is_app_page("http://tauri.localhost.example.com/"));
        assert!(!is_app_page("https://example.com/"));
        assert!(!is_app_page("http://localhost:3000/"));
        assert_eq!(
            is_app_page("http://localhost:5173/"),
            cfg!(debug_assertions)
        );
    }
}
