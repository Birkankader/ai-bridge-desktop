//! Keeps tao's keyboard handling from stopping the window thread for good (Windows).
//!
//! tao 0.35, Tauri's windowing on Windows, handles a window's keyboard messages (a key going down
//! or up, a character, the focus coming or going) while it holds a lock of its own that is shared by
//! the whole process and cannot be taken twice (`KEY_EVENT_BUILDERS`; for a key also `LAYOUT_CACHE`).
//! For a key it calls `PeekMessageW` with those locks held, to see whether another key message
//! follows. Windows hands this thread the messages other threads have sent it inside that call, on
//! the same stack. When one of them is a message tao handles with one of those locks too (the window
//! losing the focus at that moment: `WM_KILLFOCUS`), tao asks for a lock it already holds and the
//! thread waits for itself for ever. Every window stops drawing and answering, and only ending the
//! process helps. A dump of 0.80.1 showed exactly that: a `WM_KEYUP` whose peek handed over a
//! `WM_KILLFOCUS`, the focus moving away from the window as the key came up.
//!
//! [`guard`] puts a subclass on a window after tao's own, so it sees each message before tao does.
//! While tao handles a keyboard message on this thread, a message for which tao would take one of
//! those locks is not handed to it: it is kept, in order, and handed over as soon as the keyboard
//! message has returned and the locks are free. A focus or activation message that no longer holds
//! by then is dropped, so tao never reports a focus the window does not have. A hand-over delivers
//! the messages that were waiting when it began; what is held while it runs waits for the thread's
//! next turn of its message loop (a private message posted to the window brings it back), so a
//! steady stream of such messages can neither nest calls without end nor keep the thread from the
//! rest of its work.
//!
//! Which messages take the locks is read from tao's `platform_impl/windows/event_loop.rs` and
//! `keyboard.rs`; a test fails when Cargo.lock moves to another tao, so that they are read again.

use tauri::WebviewWindow;

/// Puts the guard on `window`. A window's subclass belongs to the thread that made the window, so
/// it is installed there, through `run_on_main_thread`. Doing it twice for a window changes nothing.
#[cfg(windows)]
pub fn guard(window: &WebviewWindow) {
    let label = window.label().to_owned();
    let hwnd = match window.hwnd() {
        Ok(hwnd) => hwnd.0 as isize,
        Err(error) => {
            tracing::warn!(window = %label, %error, "the window's keyboard messages are not guarded");
            return;
        }
    };
    let on_thread = label.clone();
    let scheduled = window.run_on_main_thread(move || {
        if !imp::install(hwnd as windows_sys::Win32::Foundation::HWND) {
            tracing::warn!(window = %on_thread, "the window's keyboard messages are not guarded");
        }
    });
    if let Err(error) = scheduled {
        tracing::warn!(window = %label, %error, "the window's keyboard messages are not guarded");
    }
}

/// tao's keyboard code on Linux and macOS takes no such lock around a message pump.
#[cfg(not(windows))]
pub fn guard(_window: &WebviewWindow) {}

#[cfg(windows)]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, PostMessageW, RegisterWindowMessageW, SendMessageW, WM_KEYFIRST, WM_KEYLAST,
        WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
        WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCACTIVATE, WM_NCDESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP,
        WM_SETFOCUS, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    /// The guard's id among a window's subclasses: any value no other subclass of this procedure
    /// uses.
    const SUBCLASS_ID: usize = 0x6b65_7967; // "keyg"

    /// At most this many held messages are named in the log line of one hand-over.
    const LOGGED: usize = 12;

    /// A message that arrived while tao handled a keyboard message.
    #[derive(Clone, Copy)]
    struct Held {
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    }

    thread_local! {
        /// True while tao handles a keyboard message on this thread, its lock held.
        static INSIDE: Cell<bool> = const { Cell::new(false) };
        /// The messages that arrived meanwhile, oldest first.
        static HELD: RefCell<VecDeque<Held>> = const { RefCell::new(VecDeque::new()) };
        /// True while [`hand_over`] runs on this thread.
        static HANDING_OVER: Cell<bool> = const { Cell::new(false) };
        /// True while a [`hand_over_message`] posted from this thread waits in its queue.
        static COMING_BACK: Cell<bool> = const { Cell::new(false) };
    }

    /// The private message that brings the thread back to hand over what is still held, or 0
    /// when Windows gave none (what is held then waits for the end of the next keyboard message).
    pub(super) fn hand_over_message() -> u32 {
        static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *MESSAGE.get_or_init(|| {
            let name: Vec<u16> = "AIBridge.KeyReentry.HandOver\0".encode_utf16().collect();
            // SAFETY: a NUL-terminated name that outlives the call.
            unsafe { RegisterWindowMessageW(name.as_ptr()) }
        })
    }

    /// Whether tao holds its keyboard lock while it handles `msg`: its `is_msg_keyboard_related`,
    /// for which `public_window_callback` keeps `KEY_EVENT_BUILDERS` while `process_message` runs.
    pub(super) fn holds_keyboard_lock(msg: u32) -> bool {
        (WM_KEYFIRST..=WM_KEYLAST).contains(&msg) || msg == WM_SETFOCUS || msg == WM_KILLFOCUS
    }

    /// Whether tao takes one of its keyboard locks for `msg`: the keyboard messages, a window
    /// becoming active and the mouse messages, which read the modifier keys through `LAYOUT_CACHE`
    /// (`update_modifiers`). A window becoming inactive takes neither.
    pub(super) fn takes_keyboard_lock(msg: u32, wparam: WPARAM) -> bool {
        holds_keyboard_lock(msg)
            || (msg == WM_NCACTIVATE && wparam != 0)
            || matches!(
                msg,
                WM_MOUSEMOVE
                    | WM_MOUSEWHEEL
                    | WM_MOUSEHWHEEL
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                    | WM_MBUTTONDOWN
                    | WM_MBUTTONUP
                    | WM_XBUTTONDOWN
                    | WM_XBUTTONUP
            )
    }

    /// Whether a held message still says something true when it is handed over: the focus came to
    /// the window and it still has it, the focus left and it has not come back, the window became
    /// active and still is. Any other message is handed over as it came.
    pub(super) fn still_holds(msg: u32, has_focus: bool, is_active: bool) -> bool {
        match msg {
            WM_SETFOCUS => has_focus,
            WM_KILLFOCUS => !has_focus,
            WM_NCACTIVATE => is_active,
            _ => true,
        }
    }

    /// Installs the guard on `hwnd`, on the window's own thread. Installing it again only replaces
    /// its reference data, which it does not use, so the window still has one guard.
    pub(super) fn install(hwnd: HWND) -> bool {
        hand_over_message();
        // SAFETY: called on the thread that made the window, with a procedure that lives as long
        // as the program.
        unsafe { SetWindowSubclass(hwnd, Some(guard_proc), SUBCLASS_ID, 0) != 0 }
    }

    unsafe extern "system" fn guard_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_NCDESTROY {
            // SAFETY: the window's own thread, with the procedure and id it was installed with.
            unsafe { RemoveWindowSubclass(hwnd, Some(guard_proc), SUBCLASS_ID) };
            // SAFETY: the arguments are the ones this procedure was called with.
            return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        }
        let coming_back = hand_over_message();
        if coming_back != 0 && msg == coming_back {
            COMING_BACK.set(false);
            // Inside a keyboard message or a running hand-over, that one hands over what is held
            // when it ends.
            if !INSIDE.get() && !HANDING_OVER.get() {
                hand_over(hwnd);
            }
            return 0;
        }
        if INSIDE.get() && takes_keyboard_lock(msg, wparam) {
            HELD.with_borrow_mut(|held| {
                held.push_back(Held {
                    hwnd,
                    msg,
                    wparam,
                    lparam,
                })
            });
            // What a window answers to a focus message it handled; a window becoming active
            // ignores the answer, and a key or mouse message's answer is read by nobody.
            return 0;
        }
        if !holds_keyboard_lock(msg) {
            // SAFETY: as above.
            return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        }
        INSIDE.set(true);
        // SAFETY: as above.
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        INSIDE.set(false);
        // A key handed over by a running hand-over leaves what was held during it to the thread's
        // next turn: handing it over from here would nest one call deeper for every generation of
        // held messages, and a steady stream of them overflowed the stack.
        if !HANDING_OVER.get() {
            hand_over(hwnd);
        }
        result
    }

    /// Hands the messages held so far to their windows, oldest first, now that tao holds none of
    /// its keyboard locks. Each goes through the window's whole procedure again, this guard first,
    /// so a keyboard message among them is guarded like any other. What is held while they are
    /// handed over joins the queue behind them and waits for the thread's next turn of its message
    /// loop: the private message posted to `here`, the window whose procedure runs this, brings
    /// the thread back for it.
    fn hand_over(here: HWND) {
        HANDING_OVER.set(true);
        let mut handed = Vec::new();
        let mut dropped = Vec::new();
        let due = HELD.with_borrow(VecDeque::len);
        for _ in 0..due {
            let Some(held) = HELD.with_borrow_mut(VecDeque::pop_front) else {
                break;
            };
            // SAFETY: plain queries of this thread's focus and active window, and of a handle.
            let current = unsafe {
                IsWindow(held.hwnd) != 0
                    && still_holds(
                        held.msg,
                        GetFocus() == held.hwnd,
                        GetActiveWindow() == held.hwnd,
                    )
            };
            let names = if current { &mut handed } else { &mut dropped };
            if names.len() < LOGGED {
                names.push(format!("{:#06x}", held.msg));
            }
            if current {
                // SAFETY: the window is alive and belongs to this thread, so this calls its
                // procedure directly with the arguments it was first called with.
                unsafe { SendMessageW(held.hwnd, held.msg, held.wparam, held.lparam) };
            }
        }
        HANDING_OVER.set(false);
        let coming_back = hand_over_message();
        if coming_back != 0 && !COMING_BACK.get() && HELD.with_borrow(|held| !held.is_empty()) {
            // SAFETY: posts a message without data to a window of this thread.
            if unsafe { PostMessageW(here, coming_back, 0, 0) } != 0 {
                COMING_BACK.set(true);
            }
        }
        if !handed.is_empty() || !dropped.is_empty() {
            tracing::info!(
                ?handed,
                ?dropped,
                "messages that arrived while a key was being handled were handled after it"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    /// The messages the guard holds back are the ones tao 0.35 takes its keyboard locks for. Another
    /// tao may take them for other messages, or not at all: read its `event_loop.rs` and
    /// `keyboard.rs` again, change the lists in `imp`, and then this version.
    #[test]
    fn tao_is_the_version_the_guard_was_written_for() {
        let lock = include_str!("../../Cargo.lock").replace("\r\n", "\n");
        let tao = lock
            .split("[[package]]")
            .find(|package| package.contains("\nname = \"tao\"\n"))
            .expect("tao is in Cargo.lock");
        assert!(
            tao.contains("\nversion = \"0.35.3\"\n"),
            "tao changed: check whether key_reentry still guards the right messages"
        );
    }

    #[cfg(windows)]
    mod on_windows {
        use super::super::imp::{holds_keyboard_lock, install, still_holds, takes_keyboard_lock};
        use std::cell::{Cell, RefCell};
        use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, SendMessageW, MSG,
            PM_REMOVE, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MOUSEMOVE,
            WM_NCACTIVATE, WM_PAINT, WM_SETFOCUS, WM_SIZE, WM_SYSKEYUP,
        };

        #[test]
        fn tao_holds_its_lock_for_keys_and_focus() {
            for msg in [
                WM_KEYDOWN,
                WM_KEYUP,
                WM_CHAR,
                WM_SYSKEYUP,
                WM_SETFOCUS,
                WM_KILLFOCUS,
            ] {
                assert!(holds_keyboard_lock(msg), "{msg:#x}");
            }
            for msg in [
                WM_NCACTIVATE,
                WM_MOUSEMOVE,
                WM_LBUTTONDOWN,
                WM_SIZE,
                WM_PAINT,
            ] {
                assert!(!holds_keyboard_lock(msg), "{msg:#x}");
            }
        }

        #[test]
        fn activation_and_mouse_messages_take_a_keyboard_lock_too() {
            assert!(takes_keyboard_lock(WM_KILLFOCUS, 0));
            assert!(takes_keyboard_lock(WM_NCACTIVATE, 1));
            assert!(!takes_keyboard_lock(WM_NCACTIVATE, 0));
            assert!(takes_keyboard_lock(WM_MOUSEMOVE, 0));
            assert!(takes_keyboard_lock(WM_LBUTTONDOWN, 0));
            assert!(!takes_keyboard_lock(WM_SIZE, 0));
            assert!(!takes_keyboard_lock(WM_PAINT, 0));
        }

        #[test]
        fn a_focus_message_is_handed_over_only_while_it_still_holds() {
            assert!(still_holds(WM_KILLFOCUS, false, false));
            assert!(!still_holds(WM_KILLFOCUS, true, true));
            assert!(still_holds(WM_SETFOCUS, true, false));
            assert!(!still_holds(WM_SETFOCUS, false, false));
            assert!(still_holds(WM_NCACTIVATE, false, true));
            assert!(!still_holds(WM_NCACTIVATE, true, false));
            assert!(still_holds(WM_KEYDOWN, false, false));
        }

        // A stand-in for tao: like tao it takes a lock of its own for a keyboard message, and while it
        // holds it for a key coming up a message reaches the window. Here the message is sent from the
        // same thread, which Windows delivers at once, as it delivers another thread's message inside
        // tao's `PeekMessageW`. tao would wait for its own lock; the stand-in writes down that the
        // message came while the lock was held.
        thread_local! {
            static LOCKED: Cell<bool> = const { Cell::new(false) };
            static ARRIVING: Cell<u32> = const { Cell::new(WM_KILLFOCUS) };
            /// How many more times a key coming up sends `ARRIVING`.
            static SENDS: Cell<u32> = const { Cell::new(0) };
            static SEEN: RefCell<Vec<(u32, bool)>> = const { RefCell::new(Vec::new()) };
        }

        const STAND_IN_ID: usize = 1;

        unsafe extern "system" fn stand_in(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            if holds_keyboard_lock(msg) || msg == ARRIVING.get() {
                SEEN.with_borrow_mut(|seen| seen.push((msg, LOCKED.get())));
                if msg == WM_KEYUP && SENDS.get() > 0 {
                    SENDS.set(SENDS.get() - 1);
                    LOCKED.set(true);
                    // SAFETY: a message to the test's own window, on its thread.
                    unsafe { SendMessageW(hwnd, ARRIVING.get(), 0, 0) };
                    LOCKED.set(false);
                }
            }
            // SAFETY: the arguments this procedure was called with.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }

        /// A hidden window of the system's `STATIC` class with the stand-in as its first subclass,
        /// as tao's is. A key coming up sends `arriving` to it, `sends` times in all.
        fn window(arriving: u32, sends: u32) -> HWND {
            LOCKED.set(false);
            ARRIVING.set(arriving);
            SENDS.set(sends);
            SEEN.with_borrow_mut(Vec::clear);
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: a hidden top-level window of a system class, owned by this test's thread.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    10,
                    10,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null(), "the test window was not made");
            // SAFETY: the window belongs to this thread; the procedure lives as long as the program.
            assert_ne!(
                unsafe { SetWindowSubclass(hwnd, Some(stand_in), STAND_IN_ID, 0) },
                0
            );
            hwnd
        }

        /// The thread's message loop, run until its queue is empty, as tao's loop runs it.
        fn run_the_loop() {
            // SAFETY: a zeroed MSG is a valid out-parameter; the messages are this thread's own.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
        }

        /// A key coming up on the window, then the thread's message loop until it is idle.
        fn key_up(hwnd: HWND) -> Vec<(u32, bool)> {
            // SAFETY: a message to the test's own window, on its thread.
            unsafe { SendMessageW(hwnd, WM_KEYUP, 0x41, 0) };
            run_the_loop();
            let seen = SEEN.with_borrow(Clone::clone);
            // SAFETY: the test's own window, on its thread.
            unsafe { DestroyWindow(hwnd) };
            seen
        }

        /// Without the guard the stand-in is handed the focus message while it holds its lock: with
        /// tao that is the freeze.
        #[test]
        fn without_the_guard_the_focus_message_comes_inside_the_key() {
            let hwnd = window(WM_KILLFOCUS, 1);
            assert_eq!(key_up(hwnd), vec![(WM_KEYUP, false), (WM_KILLFOCUS, true)]);
        }

        #[test]
        fn the_guard_hands_the_focus_message_over_after_the_key() {
            let hwnd = window(WM_KILLFOCUS, 1);
            assert!(install(hwnd));
            assert!(install(hwnd), "installing it again is allowed");
            // The hidden window does not have the focus, so losing it still holds.
            assert_eq!(key_up(hwnd), vec![(WM_KEYUP, false), (WM_KILLFOCUS, false)]);
        }

        #[test]
        fn the_guard_drops_a_focus_message_that_no_longer_holds() {
            let hwnd = window(WM_SETFOCUS, 1);
            assert!(install(hwnd));
            // The hidden window never got the focus the message announced.
            assert_eq!(key_up(hwnd), vec![(WM_KEYUP, false)]);
        }

        /// A held key goes through the guard in its turn: what arrives while the stand-in holds its
        /// lock for it waits too, and every key comes after the one before, never inside it.
        #[test]
        fn a_held_key_is_guarded_in_its_turn() {
            let hwnd = window(WM_KEYUP, 2);
            assert!(install(hwnd));
            assert_eq!(
                key_up(hwnd),
                vec![(WM_KEYUP, false), (WM_KEYUP, false), (WM_KEYUP, false)]
            );
        }

        /// What is held while a hand-over runs waits for the thread's next turn of its message loop,
        /// so a steady stream of held messages cannot keep the thread from its other work.
        #[test]
        fn a_hand_over_leaves_what_it_held_for_the_next_turn_of_the_loop() {
            let hwnd = window(WM_KEYUP, 2);
            assert!(install(hwnd));
            // SAFETY: a message to the test's own window, on its thread.
            unsafe { SendMessageW(hwnd, WM_KEYUP, 0x41, 0) };
            // The first key and the one held during it; the third was held while the second was
            // handed over.
            assert_eq!(SEEN.with_borrow(Vec::len), 2);
            run_the_loop();
            assert_eq!(SEEN.with_borrow(Vec::len), 3);
            // SAFETY: the test's own window, on its thread.
            unsafe { DestroyWindow(hwnd) };
        }

        /// A long chain, each held key sending the next while the stand-in holds its lock, is handed
        /// over one turn of the loop after another. Handed over by nested calls it overflowed the
        /// stack: a stress run of the app (focus losses sent from four threads against posted
        /// key-ups) ended that way.
        #[test]
        fn a_long_chain_of_held_keys_is_handed_over_without_nesting() {
            const CHAIN: u32 = 20_000;
            let hwnd = window(WM_KEYUP, CHAIN);
            assert!(install(hwnd));
            let seen = key_up(hwnd);
            assert_eq!(seen.len(), CHAIN as usize + 1);
            assert!(seen.iter().all(|&(msg, locked)| msg == WM_KEYUP && !locked));
        }

        /// A message tao takes no keyboard lock for reaches it at once, also inside a key.
        #[test]
        fn other_messages_are_not_held() {
            let hwnd = window(WM_SIZE, 1);
            assert!(install(hwnd));
            assert_eq!(key_up(hwnd), vec![(WM_KEYUP, false), (WM_SIZE, true)]);
        }
    }
}
