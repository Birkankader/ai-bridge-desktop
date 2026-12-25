//! The voice control bar: a small window over every program that listens and shows what the app is
//! doing with the computer, and the shortcut that opens it anywhere.
//!
//! * The bar never takes the focus by itself (`WS_EX_NOACTIVATE`), so the program the user works in
//!   stays in front and gets the keys. Only its text box asks for the focus, and gives it back.
//! * It is left out of screenshots, so the model never sees its own words, and it is as large as what
//!   it shows, so it covers nothing it does not need.
//! * The shortcut is a system hotkey on a thread of its own. A tap opens or closes the bar; held
//!   down, the user talks for as long as they hold it.
use ai_bridge_core::voice_control::store::{Place, Shortcut};
use ai_bridge_core::voice_control::BAR_TITLE;
use std::sync::Arc;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// The bar's label, which the capability names; never restored at the next start.
pub const LABEL: &str = "voice-control";
/// The bar's page.
const ROUTE: &str = "voice-control";
/// Logical size until the page says how large it is.
const SIZE: (f64, f64) = (420.0, 60.0);
/// Logical gap between the bar and the top of the work area.
const MARGIN: f64 = 14.0;
/// Held longer than this, the shortcut is talk, not a tap.
#[cfg(windows)]
const TAP: std::time::Duration = std::time::Duration::from_millis(350);

pub fn is_bar_label(label: &str) -> bool {
    label == LABEL
}

/// Opens the bar, or shows the open one.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let place = place(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        put(
            &window,
            place,
            window.current_monitor()?,
            window.outer_size()?,
        )?;
        crate::system_dictation::show_without_focus(&window);
        return Ok(());
    }
    let window = build(app, LABEL, ROUTE, BAR_TITLE, SIZE)?;
    crate::microphone::allow_for_app_page(&window);
    // Where the user looks: the screen the pointer is on.
    let monitor = pointed_monitor(app);
    let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
    let size = tauri::PhysicalSize::new(
        (SIZE.0 * scale).round() as u32,
        (SIZE.1 * scale).round() as u32,
    );
    let _ = put(&window, place, monitor, size);
    crate::system_dictation::show_without_focus(&window);
    Ok(())
}

/// The screen the pointer is on.
pub(crate) fn pointed_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    app.cursor_position()
        .ok()
        .and_then(|at| app.monitor_from_point(at.x, at.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
}

/// A clear window over every program that no picture shows, not visible yet.
pub(crate) fn build(
    app: &AppHandle,
    label: &str,
    route: &str,
    title: &str,
    size: (f64, f64),
) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(route.into()));
    // A clear window on macOS needs a private API this app does not use.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.transparent(true);
    let window = builder
        .title(title)
        .inner_size(size.0, size.1)
        .resizable(false)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .on_navigation(crate::windows::navigation_guard(app))
        .on_new_window(crate::windows::new_window_guard)
        .build()?;
    crate::key_reentry::guard(&window);
    leave_out_of_pictures(&window);
    Ok(window)
}

pub fn close(app: &AppHandle) -> tauri::Result<()> {
    app.get_webview_window(LABEL)
        .map_or(Ok(()), |window| window.close())
}

/// The place the user chose.
pub(crate) fn place(app: &AppHandle) -> Place {
    app.try_state::<Arc<ai_bridge_core::Services>>()
        .map(|services| Place::named(&services.voice_control.store.config().place))
        .unwrap_or_default()
}

/// Puts the bar, of this size, at its place on the monitor.
fn put(
    window: &WebviewWindow,
    place: Place,
    monitor: Option<tauri::Monitor>,
    size: tauri::PhysicalSize<u32>,
) -> tauri::Result<()> {
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let area = monitor.work_area();
    let margin = (MARGIN * monitor.scale_factor()).round() as i32;
    let (width, height) = (area.size.width as i32, area.size.height as i32);
    let (across, down) = spot(
        place,
        (width, height),
        (size.width as i32, size.height as i32),
        margin,
    );
    window.set_position(tauri::PhysicalPosition::new(
        area.position.x + across,
        area.position.y + down,
    ))
}

/// Where a bar of `size` goes in an area, from its top left corner.
fn spot(place: Place, area: (i32, i32), size: (i32, i32), margin: i32) -> (i32, i32) {
    let across = match place.across {
        -1 => margin,
        1 => area.0 - size.0 - margin,
        _ => (area.0 - size.0) / 2,
    };
    let down = if place.bottom {
        area.1 - size.1 - margin
    } else {
        margin
    };
    (across, down)
}

/// Where an edge at `at` goes when `old` becomes `new` long: the start (-1), the middle (0) or the
/// end (1) stays, inside the screen from `first` to `last`.
fn kept(side: i8, at: i32, old: i32, new: i32, first: i32, last: i32) -> i32 {
    let moved = match side {
        -1 => at,
        0 => at + (old - new) / 2,
        _ => at + old - new,
    };
    moved.min(last - new).max(first)
}

pub fn resize(app: &AppHandle, width: f64, height: f64) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let scale = window.scale_factor()?;
    let size = tauri::PhysicalSize::new(
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    );
    let (at, old) = (window.outer_position()?, window.outer_size()?);
    window.set_size(size)?;
    if let Some(monitor) = window.current_monitor()? {
        let area = monitor.work_area();
        let place = place(app);
        window.set_position(tauri::PhysicalPosition::new(
            kept(
                place.across,
                at.x,
                old.width as i32,
                size.width as i32,
                area.position.x,
                area.position.x + area.size.width as i32,
            ),
            kept(
                if place.bottom { 1 } else { -1 },
                at.y,
                old.height as i32,
                size.height as i32,
                area.position.y,
                area.position.y + area.size.height as i32,
            ),
        ))?;
    }
    Ok(())
}

/// The program that was in front when the bar's text box took the keyboard.
#[cfg(windows)]
static BEFORE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The window the user sees next below `own`: the one they worked in before the bar.
#[cfg(windows)]
fn next_window(own: windows_sys::Win32::Foundation::HWND) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, IsIconic, IsWindowVisible, GWL_EXSTYLE,
        GW_HWNDNEXT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    let mut window = own;
    // SAFETY: plain window queries on handles that may have closed since; each then fails.
    unsafe {
        loop {
            window = GetWindow(window, GW_HWNDNEXT);
            if window.is_null() {
                return window;
            }
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            if IsWindowVisible(window) != 0
                && IsIconic(window) == 0
                && cloaked == 0
                && GetWindowTextLengthW(window) > 0
                && style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
            {
                return window;
            }
        }
    }
}

/// Gives the keyboard to the bar's text box, or back to the program that had it.
#[cfg(windows)]
pub fn focus(app: &AppHandle, wanted: bool) -> tauri::Result<()> {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsWindow, SetForegroundWindow,
    };
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let own = window.hwnd()?.0 as isize;
    // On the thread that owns the window, and done when this returns: a command waits for it.
    let (tell, told) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let own = own as HWND;
        // SAFETY: plain window queries, and a request to bring a window to the front that the system
        // refuses when that window is gone.
        unsafe {
            let front = GetForegroundWindow();
            if wanted {
                if front != own {
                    BEFORE.store(front as isize, Ordering::Relaxed);
                }
                take_front(own);
                if GetForegroundWindow() != own {
                    let _ = window.set_focus();
                }
                // The window has the keyboard; its page, a window of its own, takes it from there.
                let page: &tauri::Webview = window.as_ref();
                let _ = page.set_focus();
            } else if front == own {
                let before = BEFORE.swap(0, Ordering::Relaxed) as HWND;
                let before = if before.is_null() || IsWindow(before) == 0 {
                    next_window(own)
                } else {
                    before
                };
                if !before.is_null() {
                    SetForegroundWindow(before);
                }
            }
        }
        let _ = tell.send(());
    })?;
    let _ = told.recv_timeout(std::time::Duration::from_secs(1));
    Ok(())
}

/// Brings the bar to the front. A click on it goes to the web view's own process, so the system
/// does not count it as this program's and refuses a plain request; joined to the input of the
/// window in front, the request is that window's.
///
/// # Safety
/// Call it on the thread that owns `own`.
#[cfg(windows)]
unsafe fn take_front(own: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    // SAFETY: plain window and thread calls; the threads are parted again at once.
    unsafe {
        let ours = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let joined = theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, 1) != 0;
        BringWindowToTop(own);
        SetForegroundWindow(own);
        if joined {
            AttachThreadInput(ours, theirs, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn focus(app: &AppHandle, wanted: bool) -> tauri::Result<()> {
    match app.get_webview_window(LABEL) {
        Some(window) if wanted => window.set_focus(),
        _ => Ok(()),
    }
}

/// Screenshots and recordings show what is behind the window.
#[cfg(windows)]
fn leave_out_of_pictures(window: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    };
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: the window belongs to this process and is alive.
        unsafe { SetWindowDisplayAffinity(hwnd.0 as _, WDA_EXCLUDEFROMCAPTURE) };
    }
}

#[cfg(not(windows))]
fn leave_out_of_pictures(_window: &WebviewWindow) {}

/// The bar is gone, however it went: whatever it was doing ends.
pub fn closed(app: &AppHandle) {
    if let Some(services) = app.try_state::<Arc<ai_bridge_core::Services>>() {
        // The window event comes on the main thread, outside the runtime the session's tasks need.
        let services = Arc::clone(&services);
        tauri::async_runtime::spawn(async move { services.voice_control.close() });
    }
}

#[cfg(windows)]
fn talk(app: &AppHandle, down: bool) {
    if let Some(services) = app.try_state::<Arc<ai_bridge_core::Services>>() {
        ai_bridge_core::window_chrome::push_voice_control_talk(services.sink.as_ref(), LABEL, down);
    }
}

/// The thread that holds the shortcut, by its system id.
#[cfg(windows)]
static HOLDER: std::sync::Mutex<Option<(u32, std::thread::JoinHandle<()>)>> =
    std::sync::Mutex::new(None);

/// Takes `shortcut` for the bar in place of the one before; `None` is none. The error says that
/// another program holds it.
#[cfg(windows)]
pub fn set_shortcut(app: AppHandle, shortcut: Option<Shortcut>) -> Result<(), String> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, PostThreadMessageW, MSG, WM_HOTKEY, WM_QUIT,
    };
    const ID: i32 = 0x4156;
    let mut holder = HOLDER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((thread, handle)) = holder.take() {
        // SAFETY: ends the message loop of the thread this app started for the old keys.
        unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) };
        let _ = handle.join();
    }
    let Some(shortcut) = shortcut else {
        return Ok(());
    };
    let modifiers = [
        (shortcut.ctrl, MOD_CONTROL),
        (shortcut.alt, MOD_ALT),
        (shortcut.shift, MOD_SHIFT),
        (shortcut.win, MOD_WIN),
    ]
    .iter()
    .filter(|(held, _)| *held)
    .fold(MOD_NOREPEAT, |all, (_, flag)| all | flag);
    let (tell, told) = std::sync::mpsc::channel();
    let handle = std::thread::Builder::new()
        .name("voice-control-shortcut".into())
        .spawn(move || {
            // SAFETY: a thread-wide hotkey (no window); the message loop below is on this thread.
            let registered =
                unsafe { RegisterHotKey(std::ptr::null_mut(), ID, modifiers, shortcut.key as u32) }
                    != 0;
            // SAFETY: a plain query.
            let _ = tell.send(registered.then(|| unsafe { GetCurrentThreadId() }));
            if !registered {
                return;
            }
            // SAFETY: MSG is plain data the call fills.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: the loop of this thread's own messages; it ends at WM_QUIT.
            while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
                if message.message != WM_HOTKEY || message.wParam != ID as usize {
                    continue;
                }
                let was_open = app.get_webview_window(LABEL).is_some();
                if !was_open {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Err(error) = open(&handle) {
                            tracing::warn!(%error, "the voice control bar could not be opened");
                        }
                    });
                }
                let pressed = std::time::Instant::now();
                let mut talking = false;
                // SAFETY: a plain query of the key's state.
                while unsafe { GetAsyncKeyState(shortcut.key as i32) } < 0 {
                    if was_open && !talking && pressed.elapsed() > TAP {
                        talking = true;
                        talk(&app, true);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                if talking {
                    talk(&app, false);
                } else if was_open {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        let _ = close(&handle);
                    });
                }
            }
        })
        .map_err(|error| error.to_string())?;
    match told.recv() {
        Ok(Some(thread)) => {
            *holder = Some((thread, handle));
            Ok(())
        }
        _ => {
            let _ = handle.join();
            Err("Another program holds these keys. Choose others.".into())
        }
    }
}

#[cfg(not(windows))]
pub fn set_shortcut(_app: AppHandle, _shortcut: Option<Shortcut>) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_that_grows_keeps_its_side_and_stays_on_the_screen() {
        assert_eq!(kept(0, 800, 400, 600, 0, 1920), 700);
        assert_eq!(kept(0, 1500, 400, 600, 0, 1920), 1320);
        assert_eq!(kept(0, -1900, 400, 600, -1920, 0), -1920);
        assert_eq!(kept(1, 1000, 60, 300, 0, 1080), 760);
        assert_eq!(kept(-1, 14, 60, 300, 0, 1080), 14);
        assert!(is_bar_label("voice-control") && !is_bar_label("main"));
    }

    #[test]
    fn the_bar_opens_at_the_place_the_user_chose() {
        let at = |name| spot(Place::named(name), (1920, 1040), (420, 60), 14);
        assert_eq!(at("top"), (750, 14));
        assert_eq!(at("top-left"), (14, 14));
        assert_eq!(at("bottom-right"), (1486, 966));
        assert_eq!(at("somewhere"), at("top"));
    }
}
