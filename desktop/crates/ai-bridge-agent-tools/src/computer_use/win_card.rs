//! The card of voice control lies over the program the app works in, so the mouse of the app goes
//! through it. The user's own mouse does not: the card's buttons and its text are theirs.

use ai_bridge_core::voice_control::CARD_TITLE;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED,
    WS_EX_TRANSPARENT,
};

/// Put back when it goes: the card's window and its style before.
struct Through {
    window: isize,
    style: isize,
}

impl Drop for Through {
    fn drop(&mut self) {
        // SAFETY: only the style of a window; one that is gone meanwhile refuses.
        unsafe { SetWindowLongPtrW(HWND(self.window as _), GWL_EXSTYLE, self.style) };
    }
}

/// Lets the mouse through the card until the answer is dropped; none when no card is open.
pub fn through() -> Option<Box<dyn Send>> {
    let title = HSTRING::from(CARD_TITLE);
    // SAFETY: plain window calls; the title outlives them.
    unsafe {
        let window = FindWindowW(PCWSTR::null(), &title).ok()?;
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let open = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
        SetWindowLongPtrW(window, GWL_EXSTYLE, style | open);
        Some(Box::new(Through {
            window: window.0 as isize,
            style,
        }))
    }
}
