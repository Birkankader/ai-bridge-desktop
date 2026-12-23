//! press_control, set_control_text, scroll_control, window_menu and the window's own picture on a
//! real window this test opens at the bottom of the windows, behind whatever the user has open. Only
//! messages and UI Automation reach it: no mouse, no keys, and it never comes to the front. A second
//! window, not aware of the display's scale, is pictured the same way.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateMenu, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, PeekMessageW, RegisterClassW, SetWindowPos, TranslateMessage,
    BS_AUTOCHECKBOX, BS_PUSHBUTTON, ES_AUTOVSCROLL, ES_MULTILINE, HMENU, HWND_BOTTOM, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WNDCLASSW, WS_BORDER, WS_CHILD,
    WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use super::*;
use crate::computer_use::background::{Background, Direction, Done, MenuAnswer, TextMode};
use crate::computer_use::desktop::DesktopQuery;

const TITLE: &str = "AI Bridge background test window";
const HELLO: u16 = 101;
const WRAP: u16 = 102;
const MENU_HELLO: u16 = 201;
const MENU_GONE: u16 = 202;

/// The command ids the window got, in order.
static COMMANDS: Mutex<Vec<u16>> = Mutex::new(Vec::new());

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COMMAND {
        COMMANDS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((wparam.0 & 0xffff) as u16);
    }
    // SAFETY: the default handling of a message of this window.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// A child control of `parent`.
///
/// # Safety
/// `parent` must be a live window of this thread.
unsafe fn child(
    parent: HWND,
    class: PCWSTR,
    text: PCWSTR,
    style: u32,
    id: u16,
    at: (i32, i32, i32, i32),
) {
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            text,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            at.0,
            at.1,
            at.2,
            at.3,
            Some(parent),
            Some(HMENU(id as usize as _)),
            None,
            None,
        )
        .unwrap();
    }
}

/// Opens the window on its own thread, which pumps its messages until `stop` is set, and answers its
/// handle.
fn open_window(stop: &'static AtomicBool) -> (usize, std::thread::JoinHandle<()>) {
    let (sent, handle) = std::sync::mpsc::channel::<usize>();
    let owner = std::thread::spawn(move || {
        // SAFETY: a window class and window of this thread, destroyed before it ends.
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = w!("AiBridgeBackgroundTest");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
            let file = CreatePopupMenu().unwrap();
            AppendMenuW(file, MF_STRING, MENU_HELLO as usize, w!("&Hello\tCtrl+H")).unwrap();
            AppendMenuW(file, MF_STRING | MF_CHECKED, 203, w!("Status &bar")).unwrap();
            AppendMenuW(file, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(file, MF_STRING | MF_GRAYED, MENU_GONE as usize, w!("&Gone")).unwrap();
            let bar = CreateMenu().unwrap();
            AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("&File")).unwrap();
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class,
                w!("AI Bridge background test window"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                40,
                460,
                360,
                None,
                Some(bar),
                Some(instance.into()),
                None,
            )
            .unwrap();
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            child(
                hwnd,
                w!("BUTTON"),
                w!("Say hello"),
                BS_PUSHBUTTON as u32,
                HELLO,
                (10, 10, 120, 30),
            );
            child(
                hwnd,
                w!("BUTTON"),
                w!("Wrap lines"),
                BS_AUTOCHECKBOX as u32,
                WRAP,
                (150, 10, 120, 30),
            );
            child(
                hwnd,
                w!("EDIT"),
                w!("draft"),
                WS_BORDER.0,
                103,
                (10, 50, 300, 24),
            );
            let lines: String = (1..=80).map(|i| format!("Line {i}\r\n")).collect();
            let lines: Vec<u16> = lines.encode_utf16().chain([0]).collect();
            child(
                hwnd,
                w!("EDIT"),
                PCWSTR(lines.as_ptr()),
                WS_BORDER.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_AUTOVSCROLL) as u32,
                104,
                (10, 90, 300, 150),
            );
            sent.send(hwnd.0 as usize).unwrap();
            let mut message = MSG::default();
            while !stop.load(Ordering::SeqCst) {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = DestroyWindow(hwnd);
        }
    });
    (handle.recv().unwrap(), owner)
}

/// Waits a little for the window to have got the command.
fn got(command: u16) -> bool {
    let clock = Instant::now();
    while clock.elapsed() < Duration::from_secs(3) {
        if COMMANDS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&command)
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[tokio::test]
async fn acts_on_a_window_behind_the_others_without_the_mouse() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let (handle, owner) = open_window(&STOP);
    let driver = WindowsDriver::new().unwrap();
    let query = DesktopQuery {
        title: Some(TITLE.to_string()),
        pid: None,
        handle: None,
        foreground_only: false,
        max_elements: 200,
        budget_ms: 5_000,
    };
    let snapshot = driver.desktop(&query).await.unwrap();
    let window = snapshot
        .windows
        .iter()
        .find(|w| w.handle == handle)
        .expect("the window is read")
        .clone();
    assert!(!window.foreground);
    let named = |role: &str, name: &str| {
        snapshot
            .elements
            .iter()
            .find(|e| e.role == role && e.name == name)
            .unwrap_or_else(|| panic!("no {role} {name:?} in {:#?}", snapshot.elements))
            .clone()
    };
    let hello = named("Button", "Say hello");
    let wrap = named("CheckBox", "Wrap lines");
    let field = named("Edit", "");
    assert_eq!(field.value.as_deref(), Some("draft"));
    // A field of many lines is a document to UI Automation.
    let area = named("Document", "");
    assert_eq!(area.scroll, Some((Some(0.0), None)));

    let pressed = driver
        .background(&window, &hello, &Background::Press)
        .await
        .unwrap();
    assert_eq!(pressed, Done::Invoked);
    assert!(got(HELLO), "the button's click reached the window");

    let toggled = driver
        .background(&window, &wrap, &Background::Press)
        .await
        .unwrap();
    assert_eq!(toggled, Done::Toggled(Some("on")));

    let refused = driver
        .background(
            &window,
            &field,
            &Background::SetText {
                text: "new".into(),
                mode: None,
            },
        )
        .await
        .unwrap_err();
    assert!(refused.contains("already holds \"draft\""), "{refused}");
    let set = driver
        .background(
            &window,
            &field,
            &Background::SetText {
                text: "new".into(),
                mode: Some(TextMode::Append),
            },
        )
        .await
        .unwrap();
    let Done::Text { before, now, .. } = set else {
        panic!("{set:?}")
    };
    assert_eq!(
        (before.as_str(), now.as_deref()),
        ("draft", Some("draftnew"))
    );

    let scrolled = driver
        .background(
            &window,
            &area,
            &Background::Scroll {
                direction: Direction::Down,
                amount: 2,
            },
        )
        .await
        .unwrap();
    let Done::Scrolled {
        moved, vertical, ..
    } = scrolled
    else {
        panic!("{scrolled:?}")
    };
    assert!(moved && vertical.is_some_and(|v| v > 0.0), "{vertical:?}");

    let by_title = WindowQuery {
        title: Some(TITLE.to_string()),
        pid: None,
        max_elements: 0,
        budget_ms: 0,
    };
    let (title, bar) = driver.window_menu(&by_title, &[]).await.unwrap();
    assert_eq!(title, TITLE);
    let MenuAnswer::Listed { items, .. } = bar else {
        panic!("{bar:?}")
    };
    assert_eq!(items.len(), 1);
    assert!(items[0].title == "File" && items[0].submenu);
    let (_, file) = driver
        .window_menu(&by_title, &["file".to_string()])
        .await
        .unwrap();
    let MenuAnswer::Listed { items, .. } = file else {
        panic!("{file:?}")
    };
    let titles: Vec<(&str, Option<&str>, bool, bool)> = items
        .iter()
        .map(|i| {
            (
                i.title.as_str(),
                i.shortcut.as_deref(),
                i.enabled,
                i.checked,
            )
        })
        .collect();
    assert_eq!(
        titles,
        [
            ("Hello", Some("Ctrl+H"), true, false),
            ("Status bar", None, true, true),
            ("Gone", None, false, false)
        ]
    );
    let (_, chose) = driver
        .window_menu(&by_title, &["File".to_string(), "Hello".to_string()])
        .await
        .unwrap();
    assert!(matches!(chose, MenuAnswer::Chose { .. }));
    assert!(got(MENU_HELLO), "the menu's command reached the window");
    let disabled = driver
        .window_menu(&by_title, &["File".to_string(), "Gone".to_string()])
        .await
        .unwrap_err();
    assert!(disabled.contains("disabled"), "{disabled}");
    assert!(!COMMANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&MENU_GONE));

    let picture = driver.window_picture(&window, 1280, 800).await.unwrap();
    assert!(picture.width > 300 && picture.height > 200);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&picture.data)
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
    let first = *image.get_pixel(0, 0);
    assert!(
        image.pixels().any(|p| *p != first),
        "the window drew itself, not one flat colour"
    );

    STOP.store(true, Ordering::SeqCst);
    owner.join().unwrap();
}

unsafe extern "system" fn plain_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the default handling of a message of this window.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Opens a magenta window that is not aware of the display's scale (its thread is switched to
/// unaware before it is made), at the bottom of the windows, pumping its messages until `stop`.
fn open_unaware_window(stop: &'static AtomicBool) -> (usize, std::thread::JoinHandle<()>) {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_UNAWARE;
    let (sent, handle) = std::sync::mpsc::channel::<usize>();
    let owner = std::thread::spawn(move || {
        // SAFETY: a window class and window of this thread, destroyed before it ends.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
            let instance = GetModuleHandleW(None).unwrap();
            let class = w!("AiBridgeUnawarePictureTest");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(plain_window_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                // COLORREF is 0x00BBGGRR.
                hbrBackground: CreateSolidBrush(COLORREF(0x00ff_00ff)),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class,
                w!("AI Bridge unaware picture test window"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                60,
                60,
                320,
                240,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .unwrap();
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            sent.send(hwnd.0 as usize).unwrap();
            let mut message = MSG::default();
            while !stop.load(Ordering::SeqCst) {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = DestroyWindow(hwnd);
        }
    });
    (handle.recv().unwrap(), owner)
}

/// On a display scaled above 100% the system stretches such a window, and it draws itself at its
/// smaller size: its picture must still hold all of it, at the size of its frame on screen. (On a
/// display at 100% nothing is scaled and this holds as it always did.)
#[test]
fn pictures_all_of_a_window_that_is_not_aware_of_the_display_scale() {
    use windows::Win32::UI::HiDpi::{GetAwarenessFromDpiAwarenessContext, DPI_AWARENESS_UNAWARE};
    static STOP: AtomicBool = AtomicBool::new(false);
    // The process is made aware first: a window made unaware while the process has no awareness of
    // its own yet takes the process's when it gets one, and would not be scaled at all.
    let _driver = WindowsDriver::new().unwrap();
    let (handle, owner) = open_unaware_window(&STOP);
    std::thread::sleep(Duration::from_millis(300));
    // SAFETY: plain queries of a window that is open until STOP.
    let awareness = unsafe {
        GetAwarenessFromDpiAwarenessContext(GetWindowDpiAwarenessContext(HWND(handle as _)))
    };
    let frame = crate::computer_use::win_tree::frame(HWND(handle as _)).unwrap();
    let picture = window_png(handle, 10_000, 10_000);
    STOP.store(true, Ordering::SeqCst);
    owner.join().unwrap();
    assert_eq!(awareness, DPI_AWARENESS_UNAWARE, "the window is not aware");
    let picture = picture.unwrap();
    assert_eq!((picture.width, picture.height), (frame.width, frame.height));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&picture.data)
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
    let magenta = |x: f64, y: f64| {
        let [r, g, b] = image
            .get_pixel(
                (x * f64::from(image.width())) as u32,
                (y * f64::from(image.height())) as u32,
            )
            .0;
        r > 200 && g < 60 && b > 200
    };
    // The client area below the title bar is magenta to the window's far corner; drawn into a
    // picture of the physical size, it would fill only the top-left part and leave the rest black.
    for (x, y) in [(0.5, 0.6), (0.9, 0.6), (0.5, 0.9), (0.9, 0.9), (0.1, 0.9)] {
        assert!(magenta(x, y), "magenta at {x},{y} of the picture");
    }
}
