//! Dictation anywhere on the computer: a shortcut (Ctrl+Alt+Space) opens a small window at the foot
//! of the screen that listens, and the words of each phrase are typed into whatever program has the
//! keyboard focus, as if the user typed them. The same shortcut again stops listening; the window
//! closes once the last words are typed.
//!
//! * The shortcut is a system hotkey (`RegisterHotKey`) on a thread of its own. Another program that
//!   holds the same keys wins; the app logs that and the shortcut does nothing.
//! * The window never takes the focus (`WS_EX_NOACTIVATE`, shown without activation), so the program
//!   the user was writing in keeps it and gets the keys.
//! * The page records and asks the core for the words like the composer does; the core asks the host
//!   to type them (`Host::type_text`), which sends them as Unicode key presses (`SendInput`). A line
//!   break is typed as a space: Enter would send a chat message or submit a form.
//! * The window is closed after each use rather than hidden: a hidden window would keep the app
//!   running after its last real window closed.
use std::sync::Arc;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// The dictation window's label, which the capability names; never restored at the next start.
pub const LABEL: &str = "dictation";
/// The window's page.
const ROUTE: &str = "dictation";
/// Logical size of the window.
const SIZE: (f64, f64) = (320.0, 64.0);
/// Logical gap between the window and the bottom of the work area.
const MARGIN: f64 = 24.0;

/// Whether `label` is the dictation window, which the window list never keeps.
pub fn is_dictation_label(label: &str) -> bool {
    label == LABEL
}

/// The shortcut was pressed: open the window and listen, or tell the open one to stop.
pub fn toggle(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        if let Some(services) = app.try_state::<Arc<ai_bridge_core::Services>>() {
            ai_bridge_core::window_chrome::push_stop_system_dictation(
                services.sink.as_ref(),
                LABEL,
            );
        }
        return;
    }
    if let Err(error) = open(app) {
        tracing::warn!(%error, "the dictation window could not be opened");
    }
}

fn open(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(ROUTE.into()))
        .title("AI Bridge")
        .inner_size(SIZE.0, SIZE.1)
        .resizable(false)
        .decorations(false)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .on_navigation(crate::windows::navigation_guard(app))
        .on_new_window(crate::windows::new_window_guard)
        .build()?;
    // tao's keyboard lock is one for every window of the thread, this one's too.
    crate::key_reentry::guard(&window);
    crate::microphone::allow_for_app_page(&window);
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let width = (SIZE.0 * scale).round() as i32;
        let height = (SIZE.1 * scale).round() as i32;
        let x = area.position.x + (area.size.width as i32 - width) / 2;
        let y =
            area.position.y + area.size.height as i32 - height - (MARGIN * scale).round() as i32;
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    }
    show_without_focus(&window);
    Ok(())
}

#[cfg(windows)]
pub fn show_without_focus(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_SHOWNOACTIVATE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    let Ok(hwnd) = window.hwnd() else {
        let _ = window.show();
        return;
    };
    let hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    // SAFETY: the window belongs to this process and is alive; only its extended style changes.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

#[cfg(not(windows))]
pub fn show_without_focus(window: &tauri::WebviewWindow) {
    let _ = window.show();
}

/// Register the shortcut. Windows only; elsewhere there is no system dictation yet.
#[cfg(windows)]
pub fn register_shortcut(app: AppHandle) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_SPACE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    const ID: i32 = 0x4142;
    std::thread::Builder::new()
        .name("dictation-shortcut".into())
        .spawn(move || {
            // SAFETY: a thread-wide hotkey (no window); the message loop below is on this thread.
            let registered = unsafe {
                RegisterHotKey(
                    std::ptr::null_mut(),
                    ID,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_SPACE as u32,
                )
            };
            if registered == 0 {
                tracing::warn!(
                    error = %std::io::Error::last_os_error(),
                    "Ctrl+Alt+Space is taken by another program, so dictation anywhere is off"
                );
                return;
            }
            tracing::info!("dictation anywhere listens for Ctrl+Alt+Space");
            // SAFETY: MSG is plain data the call fills.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: the loop of this thread's own messages; it ends with the process.
            while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
                if message.message == WM_HOTKEY && message.wParam == ID as usize {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || toggle(&handle));
                }
            }
        })
        .map(|_| ())
        .unwrap_or_else(
            |error| tracing::warn!(%error, "the dictation shortcut thread did not start"),
        );
}

#[cfg(not(windows))]
pub fn register_shortcut(_app: AppHandle) {}

/// `text` as it is typed: a line break becomes a space (Enter would send or submit), other control
/// characters are left out.
pub fn typed_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .filter(|c| !c.is_control())
        .collect()
}

/// Type `text` into the program that has the keyboard focus, as Unicode key presses.
#[cfg(windows)]
pub fn type_text(text: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    };
    let key = |unit: u16, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs: Vec<INPUT> = typed_text(text)
        .encode_utf16()
        .flat_map(|unit| [key(unit, 0), key(unit, KEYEVENTF_KEYUP)])
        .collect();
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: `inputs` is a valid array of keyboard inputs of the size given.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        // UIPI: a program running as administrator does not take keys from this one.
        return Err(
            "The words could not be typed there. A program running as administrator does not take keys from AI Bridge."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_break_is_typed_as_a_space_and_other_control_characters_are_left_out() {
        assert_eq!(typed_text("Merhaba\ndünya\r\n!"), "Merhaba dünya  !");
        assert_eq!(typed_text("a\u{7}b\tc"), "ab c");
        assert!(is_dictation_label("dictation"));
        assert!(!is_dictation_label("main"));
    }
}
