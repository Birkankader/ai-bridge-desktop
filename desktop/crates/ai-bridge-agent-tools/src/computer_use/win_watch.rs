//! Windows: what the user does with the mouse and keyboard while voice control works, from the
//! system's low-level hooks. Their input takes the computer back from the agent at once, and Escape
//! twice stops everything.
//!
//! The hooks only look: no event is changed or held back. This program's own input carries
//! [`OWN_INPUT`] and is left out, and so is what other programs inject. What a key writes is worked
//! out only while the user teaches a routine ([`watch_text`]), and never leaves this computer's
//! memory from here. A window of a program that runs as administrator is not seen by the hooks,
//! which is the system's own rule.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindowTextW,
    GetWindowThreadProcessId, SetWindowsHookExW, WindowFromPoint, GA_ROOT, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
};

use super::driver::{MouseButton, UserInput};
use super::win_driver::OWN_INPUT;
use ai_bridge_core::voice_control::is_own_window;

/// A hand on the desk moves the mouse a pixel or two; a hand on the mouse moves it further.
static REAL_MOVE: AtomicI32 = AtomicI32::new(14);
/// A movement that pauses this long starts anew.
const MOVE_PAUSE: Duration = Duration::from_millis(400);
/// Movements and wheel turns are told at most this often.
const TELL_EVERY: Duration = Duration::from_millis(150);
const TWICE_WITHIN: Duration = Duration::from_millis(1000);

const INJECTED_KEY: u32 = 0x10;
const INJECTED_MOUSE: u32 = 0x1;
const VK_ESCAPE: u32 = 0x1b;

struct Watch {
    sender: UnboundedSender<UserInput>,
    /// Where the current movement began, and when it last went on.
    from: Option<(POINT, Instant)>,
    told: Option<Instant>,
    escape: Option<Instant>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static TEXT: AtomicBool = AtomicBool::new(false);
static THREAD: Once = Once::new();
/// Where this program last put the pointer, as x << 32 | y.
static OWN_MOVE: AtomicI64 = AtomicI64::new(i64::MIN);

/// Notes that this program put the pointer there.
pub(super) fn moved_to(x: i64, y: i64) {
    OWN_MOVE.store((x << 32) | (y & 0xffff_ffff), Ordering::Relaxed);
    if let Some(watch) = WATCH.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        watch.from = None;
    }
}

/// Whether to work out what keys write.
pub(super) fn watch_text(on: bool) {
    TEXT.store(on, Ordering::Relaxed);
}

pub(super) fn set_tolerance(pixels: i32) {
    REAL_MOVE.store(pixels, Ordering::Relaxed);
}

/// Starts telling; the listener before this one hears nothing more.
pub(super) fn start() -> UnboundedReceiver<UserInput> {
    let (sender, receiver) = unbounded_channel();
    *WATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(Watch {
        sender,
        from: None,
        told: None,
        escape: None,
    });
    THREAD.call_once(|| {
        std::thread::spawn(listen);
    });
    receiver
}

fn listen() {
    // SAFETY: hooks of this thread with procedures of this program, and the message loop they need.
    unsafe {
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
        if let Err(error) = keyboard.and(mouse) {
            eprintln!("[agent-tools] the user's input cannot be watched: {error}");
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
    }
}

/// Whether a window is voice control's own, where a click or a word typed is an answer to the
/// agent and not the user taking the computer.
/// The bar, its card, or the X of a drawing: a click there is no work of the user in their programs.
fn is_bar(hwnd: HWND) -> bool {
    let mut title = [0u16; 64];
    // SAFETY: a plain window query into a local.
    let length = unsafe { GetClassNameW(hwnd, &mut title) };
    if String::from_utf16_lossy(&title[..length.max(0) as usize]) == super::win_marks::CLASS_NAME {
        return true;
    }
    // SAFETY: plain window queries; the title of another process's window comes from the system.
    let length = unsafe { GetWindowTextW(GetAncestor(hwnd, GA_ROOT), &mut title) };
    is_own_window(&String::from_utf16_lossy(&title[..length.max(0) as usize]))
}

fn tell(watch: &mut Watch, input: UserInput) {
    let _ = watch.sender.send(input);
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for this hook the parameter points to this structure.
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != OWN_INPUT && event.flags.0 & INJECTED_KEY == 0 {
            key_down(event);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn held(vk: i32) -> bool {
    // SAFETY: a plain query.
    unsafe { GetAsyncKeyState(vk) < 0 }
}

fn key_down(event: &KBDLLHOOKSTRUCT) {
    let vk = event.vkCode;
    // Shift, Ctrl, Alt, Windows and the lock keys do nothing alone.
    if matches!(vk, 0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0x90 | 0x91 | 0xa0..=0xa5) {
        return;
    }
    let mut guard = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(watch) = guard.as_mut() else { return };
    if vk == VK_ESCAPE {
        let now = Instant::now();
        if watch
            .escape
            .take()
            .is_some_and(|first| now.duration_since(first) <= TWICE_WITHIN)
        {
            tell(watch, UserInput::EscapeTwice);
            return;
        }
        watch.escape = Some(now);
    }
    // SAFETY: a plain query.
    if is_bar(unsafe { GetForegroundWindow() }) {
        return;
    }
    let modifiers = [
        (0x11, "ctrl"),
        (0x10, "shift"),
        (0x12, "alt"),
        (0x5b, "meta"),
    ]
    .into_iter()
    .filter(|(vk, _)| held(*vk))
    .map(|(_, name)| name)
    .collect();
    let text = TEXT
        .load(Ordering::Relaxed)
        .then(|| written(event))
        .flatten();
    tell(
        watch,
        UserInput::Key {
            vk: vk as u16,
            text,
            modifiers,
        },
    );
}

/// What a key writes in the layout of the window in front.
fn written(event: &KBDLLHOOKSTRUCT) -> Option<String> {
    let mut state = [0u8; 256];
    for vk in [0x10usize, 0x11, 0x12] {
        if held(vk as i32) {
            state[vk] = 0x80;
        }
    }
    let mut out = [0u16; 8];
    // SAFETY: plain queries with buffers of their stated size; flag 4 leaves the keyboard's own
    // state (a dead key waiting for its letter) as it is.
    let count = unsafe {
        if GetKeyState(0x14) & 1 != 0 {
            state[0x14] = 1;
        }
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        ToUnicodeEx(
            event.vkCode,
            event.scanCode,
            &state,
            &mut out,
            4,
            Some(layout),
        )
    };
    let text = String::from_utf16_lossy(out.get(..usize::try_from(count).ok()?)?);
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook the parameter points to this structure.
        let event = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if event.dwExtraInfo != OWN_INPUT && event.flags & INJECTED_MOUSE == 0 {
            mouse_event(wparam.0 as u32, event.pt);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn mouse_event(message: u32, at: POINT) {
    let own = (i64::from(at.x) << 32) | (i64::from(at.y) & 0xffff_ffff);
    if message == WM_MOUSEMOVE && OWN_MOVE.load(Ordering::Relaxed) == own {
        return;
    }
    let mut guard = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(watch) = guard.as_mut() else { return };
    let now = Instant::now();
    let told_lately = watch
        .told
        .is_some_and(|told| now.duration_since(told) < TELL_EVERY);
    // SAFETY: a plain window query.
    let on_bar = || is_bar(unsafe { WindowFromPoint(at) });
    match message {
        WM_MOUSEMOVE => {
            let from = match watch.from {
                Some((from, last)) if now.duration_since(last) < MOVE_PAUSE => from,
                _ => at,
            };
            watch.from = Some((from, now));
            if (at.x - from.x).abs().max((at.y - from.y).abs()) >= REAL_MOVE.load(Ordering::Relaxed)
                && !told_lately
                && !on_bar()
            {
                watch.told = Some(now);
                tell(watch, UserInput::Move);
            }
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL if !told_lately && !on_bar() => {
            watch.told = Some(now);
            tell(watch, UserInput::Wheel);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN if !on_bar() => {
            let button = match message {
                WM_LBUTTONDOWN => MouseButton::Left,
                WM_RBUTTONDOWN => MouseButton::Right,
                _ => MouseButton::Middle,
            };
            tell(
                watch,
                UserInput::Click {
                    x: i64::from(at.x),
                    y: i64::from(at.y),
                    button,
                },
            );
        }
        _ => {}
    }
}
