//! Windows: the displays, the apps of the Start menu (open_app), bringing a window to the front
//! (switch_window), and when the user last used the mouse or keyboard.
//!
//! The apps are the items of the shell's Apps folder (`shell:AppsFolder`), the list the Start menu
//! shows, desktop programs and store apps alike; one is started by its id through the shell, as
//! the Start menu does. Nothing here reads or writes a file of the user's.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem,
    ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, GetAncestor, GetForegroundWindow, GetMenu,
    GetMenuItemCount, GetMenuItemID, GetMenuState, GetMenuStringW, GetSubMenu,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, PostMessageW, SendMessageTimeoutW,
    SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, GA_ROOT, HMENU, MF_BYPOSITION,
    MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE,
    SC_RESTORE, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    SW_SHOWNORMAL, WM_COMMAND, WM_INITMENUPOPUP, WM_SYSCOMMAND,
};

use super::background::{missing_item, path_name, MenuAnswer, MenuItem};
use super::desktop::{pick_app, App, Pick};
use super::driver::{DriverResult, Placement, Rect, WindowCommand, WindowQuery};

// --- Displays -------------------------------------------------------------------------------------

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _clip: *mut RECT,
    list: LPARAM,
) -> BOOL {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `displays` passes a live Vec that outlives EnumDisplayMonitors.
    unsafe {
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcMonitor;
            let primary = info.dwFlags & 1 != 0;
            (*(list.0 as *mut Vec<(bool, Rect)>)).push((
                primary,
                Rect::new(
                    i64::from(r.left),
                    i64::from(r.top),
                    i64::from(r.right - r.left),
                    i64::from(r.bottom - r.top),
                ),
            ));
        }
    }
    true.into()
}

/// The displays in screen coordinates, the primary first, then left to right.
pub fn displays() -> Vec<Rect> {
    let mut found: Vec<(bool, Rect)> = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut found as *mut Vec<(bool, Rect)> as isize),
        )
    };
    found.sort_by_key(|(primary, r)| (!primary, r.x, r.y));
    found.into_iter().map(|(_, r)| r).collect()
}

// --- When the user last used the mouse or keyboard -------------------------------------------------

/// The tick of the last input this program sent; 0 before the first.
static LAST_SENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Input the system stamps this soon after ours is taken for ours.
const OWN_INPUT_SLACK_MS: u32 = 120;

/// Notes that this program has just sent input.
pub fn sent_input() {
    // SAFETY: a plain query.
    let now = unsafe { GetTickCount() };
    LAST_SENT.store(now.max(1), std::sync::atomic::Ordering::Relaxed);
}

/// How long ago the user (not this program) last used the mouse or keyboard; `None` when the
/// last input was this program's own.
pub fn user_input_age() -> Option<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: an out-pointer to a local of its stated size.
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    // SAFETY: a plain query.
    let now = unsafe { GetTickCount() };
    let sent = LAST_SENT.load(std::sync::atomic::Ordering::Relaxed);
    own_or_age(now, info.dwTime, sent)
}

/// The age of the last input at `now`, unless it came within the slack after this program's own
/// (ticks wrap after 49 days, so differences are taken as wrapping).
fn own_or_age(now: u32, last: u32, sent: u32) -> Option<Duration> {
    if sent != 0 && last.wrapping_sub(sent) <= OWN_INPUT_SLACK_MS {
        return None;
    }
    Some(Duration::from_millis(u64::from(now.wrapping_sub(last))))
}

// --- Apps -------------------------------------------------------------------------------------------

/// The Start menu's apps, kept for a while: listing them takes a second.
static APPS: Mutex<Option<(Instant, Vec<App>)>> = Mutex::new(None);
const APPS_FRESH: Duration = Duration::from_secs(300);

/// Runs `work` on a thread of its own in a single-threaded apartment, as the shell's objects need.
fn in_shell_apartment<T: Send + 'static>(
    work: impl FnOnce() -> DriverResult<T> + Send + 'static,
) -> DriverResult<T> {
    std::thread::spawn(move || {
        // SAFETY: COM is set up and torn down on this thread only.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|e| e.message())?;
        let result = work();
        // SAFETY: matches the CoInitializeEx above.
        unsafe { CoUninitialize() };
        result
    })
    .join()
    .map_err(|_| "The app list could not be read.".to_string())?
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the shell allocates the string; it is freed here once copied.
    unsafe {
        let name = item.GetDisplayName(kind).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        text
    }
}

fn read_apps() -> DriverResult<Vec<App>> {
    in_shell_apartment(|| {
        let mut apps = Vec::new();
        // SAFETY: COM calls on interfaces this function owns, on its own apartment.
        unsafe {
            let folder: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
                    .map_err(|e| e.message())?;
            let items: IEnumShellItems = folder
                .BindToHandler(None, &BHID_EnumItems)
                .map_err(|e| e.message())?;
            loop {
                let mut item = [None];
                let mut fetched = 0;
                if items.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                    break;
                }
                let Some(item) = item[0].take() else { break };
                let (Some(name), Some(id)) = (
                    display_name(&item, SIGDN_NORMALDISPLAY),
                    display_name(&item, SIGDN_PARENTRELATIVEPARSING),
                ) else {
                    continue;
                };
                if !name.trim().is_empty() && !id.trim().is_empty() {
                    apps.push(App { name, id });
                }
                if apps.len() >= 5000 {
                    break;
                }
            }
        }
        Ok(apps)
    })
}

fn apps(fresh: bool) -> DriverResult<Vec<App>> {
    let mut kept = APPS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, apps)) = kept.as_ref() {
        if !fresh && at.elapsed() < APPS_FRESH {
            return Ok(apps.clone());
        }
    }
    let apps = read_apps()?;
    *kept = Some((Instant::now(), apps.clone()));
    Ok(apps)
}

fn launch(app: &App) -> DriverResult<()> {
    let target = HSTRING::from(format!("shell:AppsFolder\\{}", app.id));
    let name = app.name.clone();
    in_shell_apartment(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(target.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: the structure and the string it points to live for the call.
        unsafe { ShellExecuteExW(&mut info) }
            .map_err(|e| format!("Windows could not open {name:?}: {}", e.message()))
    })
}

/// The top-level window in front.
fn front_window() -> HWND {
    // SAFETY: plain window queries.
    unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) }
}

/// Whether the Start menu's entry `id` is a program somebody installed, and not one of Windows' own
/// tools (their ids start with the system folder's), a web page or a text to read.
fn is_program(id: &str) -> bool {
    let id = id.to_lowercase();
    let not = ["{1ac14e77-", "{d65231b0-", "microsoft.windows.", "http"];
    let texts = [".txt", ".html", ".htm", ".pdf", ".chm", ".rtf", ".url"];
    !not.iter().any(|start| id.starts_with(start)) && !texts.iter().any(|end| id.ends_with(end))
}

/// The names of the installed programs, as the Start menu has them.
pub fn app_names() -> Vec<String> {
    let listed = apps(false).unwrap_or_default().into_iter();
    listed
        .filter(|app| is_program(&app.id))
        .map(|app| app.name)
        .collect()
}

/// The first of `names` that names one installed app. The list is read again once when none does.
pub fn find_app(names: &[String]) -> Option<String> {
    for fresh in [false, true] {
        let listed = apps(fresh).ok()?;
        for name in names {
            if let Pick::One(app) = pick_app(&listed, name) {
                return Some(app.name.clone());
            }
        }
    }
    None
}

/// Opens the app `name` means and waits for its window.
pub fn open_app(name: &str) -> DriverResult<String> {
    let mut listed = apps(false)?;
    let mut pick = pick_app(&listed, name);
    if pick == Pick::None {
        // Installed since the list was read, perhaps.
        listed = apps(true)?;
        pick = pick_app(&listed, name);
    }
    let app = match pick {
        Pick::One(app) => app.clone(),
        Pick::Several(found) => {
            let names: Vec<String> = found.iter().map(|a| format!("{:?}", a.name)).collect();
            return Err(format!(
                "Several apps match {name:?}: {}. Call open_app again with one of these names.",
                names.join(", ")
            ));
        }
        Pick::None => {
            return Err(format!(
                "No app in the Start menu matches {name:?}. Give the name the Start menu shows."
            ))
        }
    };
    let before: Vec<usize> = super::win_tree::titled_windows()
        .into_iter()
        .map(|(handle, _, _)| handle)
        .collect();
    let front_before = front_window();
    launch(&app)?;
    let started = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(60));
        if front_window() != front_before {
            let (title, _) = super::win_tree::foreground();
            if !title.trim().is_empty() {
                return Ok(format!(
                    "Opened {:?}; the window {:?} is in front.",
                    app.name,
                    title.trim()
                ));
            }
        }
        // Its window is there and stays behind: the system did not let it come up by itself.
        if started.elapsed() > Duration::from_millis(500) {
            if let Some((handle, title, _)) = super::win_tree::titled_windows()
                .into_iter()
                .find(|(handle, _, _)| !before.contains(handle))
            {
                let hwnd = HWND(handle as _);
                // SAFETY: plain window calls on a handle that may have closed since.
                unsafe { bring_to_front(hwnd) };
                std::thread::sleep(Duration::from_millis(120));
                if front_window() == hwnd {
                    return Ok(format!(
                        "Opened {:?}; the window {:?} is in front.",
                        app.name,
                        title.trim()
                    ));
                }
                return Ok(format!(
                    "Opened {:?}; its window {:?} came up behind another (switch_window brings it to the front).",
                    app.name,
                    title.trim()
                ));
            }
        }
        if started.elapsed() > Duration::from_secs(10) {
            return Ok(format!(
                "Started {:?}, but no new window came to the front within 10 seconds: it may still be starting, or it was already open. Take a snapshot to see the screen.",
                app.name
            ));
        }
    }
}

// --- Bringing a window to the front --------------------------------------------------------------

/// Brings a window to the front, restoring it when minimized, and places it. Answers with its
/// title.
/// The window a query names, or why there is none.
fn window_for(query: &WindowQuery) -> DriverResult<(HWND, String)> {
    super::win_tree::find_window(query.title.as_deref(), query.pid).ok_or_else(|| {
        let titles: Vec<String> = super::win_tree::titled_windows()
            .into_iter()
            .take(25)
            .map(|(_, title, _)| format!("{:?}", title.trim()))
            .collect();
        format!("No window matches. Windows: {}.", titles.join(", "))
    })
}

pub fn switch_window(query: &WindowQuery, placement: Placement) -> DriverResult<String> {
    let (hwnd, title) = window_for(query)?;
    // SAFETY: plain window calls on a window handle that may have closed since; each then fails.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        bring_to_front(hwnd);
        if placement != Placement::default() {
            let (x, y) = placement.position.unwrap_or_default();
            let (width, height) = placement.size.unwrap_or_default();
            let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
            if placement.position.is_none() {
                flags |= SWP_NOMOVE;
            }
            if placement.size.is_none() {
                flags |= SWP_NOSIZE;
            }
            SetWindowPos(
                hwnd,
                None,
                x as i32,
                y as i32,
                width as i32,
                height as i32,
                flags,
            )
            .map_err(|e| format!("{title:?} could not be moved: {}", e.message()))?;
        }
    }
    std::thread::sleep(Duration::from_millis(150));
    if front_window() != hwnd {
        return Err(format!(
            "Windows did not let {:?} come to the front. Click it, or its button on the taskbar.",
            title.trim()
        ));
    }
    Ok(title.trim().to_string())
}

/// Whether the window at a place, or the one in front, is `window`, owned by it, or a menu or list
/// of its program that has no title bar.
pub fn is_part_of(window: usize, place: Option<(i64, i64)>) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetWindowLongPtrW, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
        GA_ROOTOWNER, GWL_STYLE, WS_CAPTION,
    };
    let home = HWND(window as *mut _);
    // SAFETY: plain window queries; a handle that is gone answers nothing.
    unsafe {
        let there = match place {
            Some((x, y)) => {
                let at = POINT {
                    x: x as i32,
                    y: y as i32,
                };
                GetAncestor(WindowFromPoint(at), GA_ROOT)
            }
            None => front_window(),
        };
        if there == home || GetAncestor(there, GA_ROOTOWNER) == home {
            return true;
        }
        let program = |hwnd| {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            pid
        };
        let captioned = GetWindowLongPtrW(there, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        !captioned && program(there) != 0 && program(there) == program(home)
    }
}

/// Minimizes, maximizes, restores or closes the window in front, as its title bar's buttons do: a
/// program with unsaved work still asks.
pub fn window_command(command: WindowCommand) -> DriverResult<String> {
    let hwnd = front_window();
    let (title, _) = super::win_tree::foreground();
    if hwnd.0.is_null() {
        return Err("No window is in front.".into());
    }
    let command = match command {
        WindowCommand::Minimize => SC_MINIMIZE,
        WindowCommand::Maximize => SC_MAXIMIZE,
        WindowCommand::Restore => SC_RESTORE,
        WindowCommand::Close => SC_CLOSE,
    };
    // SAFETY: a posted message carries no pointer, and a window that is gone refuses it.
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        )
    }
    .map_err(|e| format!("{title:?} did not take the command: {}", e.message()))?;
    Ok(title.trim().to_string())
}

/// Opens a web address with the user's browser, or an existing folder with Explorer. Nothing else:
/// a program, a script or another scheme is not started this way.
pub fn open_address(address: &str) -> DriverResult<()> {
    let address = address.trim();
    let web = url::Url::parse(address)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
    if !web && !std::path::Path::new(address).is_dir() {
        return Err(format!(
            "{address:?} is neither a web address (https://...) nor a folder of this computer."
        ));
    }
    let target = HSTRING::from(address);
    let shown = address.to_string();
    in_shell_apartment(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(target.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: the structure and the string it points to live for the call.
        unsafe { ShellExecuteExW(&mut info) }
            .map_err(|e| format!("Windows could not open {shown:?}: {}", e.message()))
    })
}

/// SetForegroundWindow, with this thread's input joined to the front window's so Windows allows
/// it.
///
/// # Safety
/// Plain window calls; `hwnd` may be stale, in which case they fail.
unsafe fn bring_to_front(hwnd: HWND) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let current = GetForegroundWindow();
        let ours = GetCurrentThreadId();
        let theirs = GetWindowThreadProcessId(current, None);
        let joined =
            theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if joined {
            let _ = AttachThreadInput(ours, theirs, false);
        }
    }
}

// --- Menu bar (window_menu) -----------------------------------------------------------------------

/// How long a window is given to bring a menu's items up to date before they are read.
const MENU_INIT_MS: u32 = 500;
/// The longest menu text read.
const MENU_TEXT: usize = 256;

/// The items of a menu, each with its command id and its submenu. Separators are left out.
///
/// # Safety
/// Plain menu calls; `menu` may be stale, in which case they find nothing.
unsafe fn menu_items(menu: HMENU) -> Vec<(MenuItem, u32, Option<HMENU>)> {
    let mut items = Vec::new();
    unsafe {
        let count = GetMenuItemCount(Some(menu)).max(0);
        for position in 0..count {
            let state = GetMenuState(menu, position as u32, MF_BYPOSITION);
            if state == u32::MAX {
                continue;
            }
            // A submenu's state keeps its flags in the low byte and its item count above them.
            let flags = if state & MF_POPUP.0 != 0 {
                state & 0xff
            } else {
                state
            };
            if flags & MF_SEPARATOR.0 != 0 {
                continue;
            }
            let mut buffer = [0u16; MENU_TEXT];
            let length = GetMenuStringW(menu, position as u32, Some(&mut buffer), MF_BYPOSITION);
            let text =
                String::from_utf16_lossy(&buffer[..length.clamp(0, MENU_TEXT as i32) as usize]);
            let sub = GetSubMenu(menu, position);
            let submenu = (!sub.0.is_null()).then_some(sub);
            items.push((
                MenuItem::from_text(
                    &text,
                    flags & (MF_GRAYED.0 | MF_DISABLED.0) == 0,
                    flags & MF_CHECKED.0 != 0,
                    submenu.is_some(),
                ),
                GetMenuItemID(menu, position),
                submenu,
            ));
        }
    }
    items
}

/// Lists a menu of a window's menu bar, or chooses one of its commands, without opening a menu: the
/// menus are read with the menu calls, and a command is posted as the `WM_COMMAND` a click on it
/// sends. Before a submenu is read the window gets the `WM_INITMENUPOPUP` it gets before showing it,
/// so it can enable and check its items as it does then.
pub fn window_menu(query: &WindowQuery, path: &[String]) -> DriverResult<(String, MenuAnswer)> {
    let (hwnd, title) = window_for(query)?;
    let title = title.trim().to_string();
    // SAFETY: plain window and menu calls on handles that may have gone since; each then fails.
    unsafe {
        if IsHungAppWindow(hwnd).as_bool() {
            return Err(format!("{title:?} is not responding."));
        }
        let mut menu = GetMenu(hwnd);
        if menu.0.is_null() {
            return Err(format!(
                "{title:?} has no classic menu bar; its commands are controls. Take a snapshot with window and use press_control."
            ));
        }
        let mut walked: Vec<String> = Vec::new();
        for (depth, wanted) in path.iter().enumerate() {
            let items = menu_items(menu);
            let Some((position, (item, id, submenu))) = items
                .iter()
                .enumerate()
                .find(|(_, (item, _, _))| item.matches(wanted))
            else {
                let titles: Vec<MenuItem> = items.into_iter().map(|(item, _, _)| item).collect();
                return Err(missing_item(wanted, &walked, &titles));
            };
            walked.push(item.title.clone());
            if let Some(sub) = submenu {
                let mut answer = 0usize;
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_INITMENUPOPUP,
                    WPARAM(sub.0 as usize),
                    LPARAM(position as isize),
                    SMTO_ABORTIFHUNG,
                    MENU_INIT_MS,
                    Some(&mut answer),
                );
                menu = *sub;
                continue;
            }
            let named = path_name(&walked);
            if depth + 1 != path.len() {
                return Err(format!("{named} is a command, not a menu."));
            }
            if !item.enabled {
                return Err(format!("{named} is disabled now."));
            }
            if *id == 0 || *id == u32::MAX {
                return Err(format!("{named} has no command to choose."));
            }
            PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(*id as usize), LPARAM(0)).map_err(|e| {
                if e.code().0 as u32 == 0x8007_0005 {
                    format!("Windows refused: {title:?} runs with higher rights (as administrator), so only the user can choose {named}.")
                } else {
                    format!("{named} could not be chosen: {}", e.message())
                }
            })?;
            return Ok((title, MenuAnswer::Chose { path: walked }));
        }
        let items = menu_items(menu)
            .into_iter()
            .map(|(item, _, _)| item)
            .collect();
        Ok((
            title,
            MenuAnswer::Listed {
                path: walked,
                items,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_own_tools_pages_and_texts_are_no_programs() {
        for id in [
            "Microsoft.Office.OUTLOOK.EXE.15",
            "MSTeams_8wekyb3d8bbwe!MSTeams",
            "{6D809377-6AF0-444B-8957-A3773F02200E}\\Git\\git-bash.exe",
        ] {
            assert!(is_program(id), "{id}");
        }
        for id in [
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\narrator.exe",
            "Microsoft.Windows.Shell.RunDialog",
            "https://nodejs.org/",
            "{6D809377-6AF0-444B-8957-A3773F02200E}\\VideoLAN\\VLC\\NEWS.txt",
        ] {
            assert!(!is_program(id), "{id}");
        }
    }

    #[test]
    fn input_just_after_our_own_is_ours_and_older_input_has_an_age() {
        assert_eq!(
            own_or_age(10_000, 9_000, 0),
            Some(Duration::from_millis(1000))
        );
        assert_eq!(own_or_age(10_000, 9_050, 9_000), None);
        assert_eq!(
            own_or_age(10_000, 9_500, 9_000),
            Some(Duration::from_millis(500))
        );
        // Input of ours the system did not count (sent to another desktop) leaves the user's.
        assert_eq!(
            own_or_age(10_000, 8_000, 9_000),
            Some(Duration::from_millis(2000))
        );
        // The tick count wraps.
        assert_eq!(
            own_or_age(5, u32::MAX - 4, 0),
            Some(Duration::from_millis(10))
        );
        assert_eq!(own_or_age(5, 2, u32::MAX - 4), None);
    }

    #[test]
    fn the_real_displays_start_with_the_primary_one_at_the_origin() {
        let found = displays();
        assert!(!found.is_empty());
        assert_eq!((found[0].x, found[0].y), (0, 0));
        assert!(found.iter().all(|d| d.width > 0 && d.height > 0));
    }

    #[test]
    fn the_start_menu_lists_apps() {
        let apps = read_apps().unwrap();
        assert!(!apps.is_empty());
        assert!(apps.iter().all(|a| !a.name.is_empty() && !a.id.is_empty()));
    }
}
