//! Opening a URL in the operating system's browser.
//!
//! Ports `BrowserBridge.openUrl` (`backend/src/bridge/browser-bridge.ts`): `open` on macOS,
//! `rundll32 url.dll,FileProtocolHandler` on Windows (it avoids cmd's `&` parsing), `xdg-open`
//! elsewhere. One difference: only `http`, `https` and `mailto` are opened. The Node bridge handed
//! any string to the OS, and on Windows that string can name a program.

use std::process::{Command, Stdio};

/// Schemes the app will hand to the OS.
const ALLOWED_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The URL the OS opener is given: `raw` parsed and serialized again, when it uses a scheme we
/// open.
///
/// The serialized form is what is handed to the OS, never the string the page sent. Parsing
/// percent-encodes spaces, quotes and control characters, so what reaches `rundll32` or `xdg-open`
/// is one well-formed URL and cannot carry a second argument or a different target than the one
/// that was checked.
pub fn openable_url(raw: &str) -> Option<String> {
    let url = tauri::Url::parse(raw).ok()?;
    ALLOWED_SCHEMES
        .contains(&url.scheme())
        .then(|| url.as_str().to_owned())
}

/// Whether `url` parses and uses a scheme we open.
pub fn is_openable(url: &str) -> bool {
    openable_url(url).is_some()
}

/// Start the OS opener. Returns once it is started, not once it exits.
pub fn open_in_os_browser(url: &str) -> Result<(), String> {
    let Some(url) = openable_url(url) else {
        return Err("only http, https and mailto links are opened".to_owned());
    };
    let url = url.as_str();
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // Reap it so it does not linger as a zombie on Unix.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opener_gets_the_parsed_and_normalised_url_not_the_raw_string() {
        for (raw, expected) in [
            // scheme and host are lowercased, the path is kept
            (
                "HTTPS://Example.COM/Path?A=1&b=2",
                "https://example.com/Path?A=1&b=2",
            ),
            // a space would have split the command line; it is percent-encoded
            ("https://example.com/a b", "https://example.com/a%20b"),
            // so are quotes and the like (a second argument for rundll32 cannot ride along)
            (
                "https://example.com/\" evil.exe",
                "https://example.com/%22%20evil.exe",
            ),
            // control characters are dropped from the URL, surrounding whitespace is trimmed
            (
                "  https://example.com/x	y
 ",
                "https://example.com/xy",
            ),
            // an empty path becomes "/"
            ("http://localhost:3000", "http://localhost:3000/"),
            ("mailto:someone@example.com", "mailto:someone@example.com"),
        ] {
            assert_eq!(openable_url(raw).as_deref(), Some(expected), "{raw:?}");
        }
    }

    #[test]
    fn a_url_that_is_refused_has_no_openable_form() {
        for refused in [
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "calc.exe",
            "",
        ] {
            assert_eq!(openable_url(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn only_web_and_mail_links_are_openable() {
        assert!(is_openable("https://example.com/path?a=1&b=2"));
        assert!(is_openable("http://localhost:3000"));
        assert!(is_openable("mailto:someone@example.com"));
        for refused in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "calc.exe",
            "C:\\Windows\\notepad.exe",
            "vscode://file/x",
            "",
            "not a url",
        ] {
            assert!(!is_openable(refused), "{refused}");
            assert!(open_in_os_browser(refused).is_err(), "{refused}");
        }
    }
}
