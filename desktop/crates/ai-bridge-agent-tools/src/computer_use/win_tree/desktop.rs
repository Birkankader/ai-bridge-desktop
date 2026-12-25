//! Windows: the snapshot reader. Every window on the screen and its controls, through UI Automation,
//! front window first; and finding one of those controls again before the mouse goes to it.
//!
//! Windows are chosen from calls that never wait for a window's thread ([`super::top_windows`]); a
//! window that is not responding is named and not asked. Each window is walked depth-first, so its
//! controls come in reading order, within a share of the time and of the entries. A control whose
//! middle lies under another window is left out, and a window wholly under another is only named.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::BOOL;
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Variant::{InitVariantFromInt32Array, VariantToInt32Array};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    IsHungAppWindow, IsIconic, IsWindow, WindowFromPoint, GA_ROOT, GWL_STYLE, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WS_CAPTION,
};

use super::controls::with_automation;
use super::{clip_text, control_type_name, top_windows, TopWindow};
use crate::computer_use::desktop::{
    page_still_empty, DesktopQuery, DesktopSnapshot, DesktopWindow, Element, ElementKind,
    WindowStatus,
};
use crate::computer_use::driver::{DriverResult, Located, PointedAt, Rect};
use ai_bridge_core::voice_control::CARD_TITLE;

/// The process names of the app the agent runs in: the installed app and a development build.
const OWN_APP: [&str; 2] = ["ai-bridge-desktop", "ai bridge"];
/// Top-level windows that are never worth listing.
const SKIPPED_CLASSES: [&str; 6] = [
    "IME",
    "MSCTFIME UI",
    "ForegroundStaging",
    "Internet Explorer_Hidden",
    "tooltips_class32",
    "Windows.UI.Core.CoreComponentInputSource",
];
/// The entries the taskbar may take, read last.
const TASKBAR_SHARE: usize = 60;
/// How long a Chromium window is given to fill in its page after the first reading asked for it.
const PAGE_FILL_WAIT_MS: u64 = 400;
/// The windows whose page was read again, so a page that stays empty costs the wait only once.
static READ_AGAIN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn rect(r: &RECT) -> Rect {
    Rect::new(
        i64::from(r.left),
        i64::from(r.top),
        i64::from(r.right - r.left),
        i64::from(r.bottom - r.top),
    )
}

/// The whole desktop across every display.
pub(in crate::computer_use) fn virtual_screen() -> Rect {
    // SAFETY: plain metrics queries.
    unsafe {
        Rect::new(
            i64::from(GetSystemMetrics(SM_XVIRTUALSCREEN)),
            i64::from(GetSystemMetrics(SM_YVIRTUALSCREEN)),
            i64::from(GetSystemMetrics(SM_CXVIRTUALSCREEN)),
            i64::from(GetSystemMetrics(SM_CYVIRTUALSCREEN)),
        )
    }
}

/// A window's frame as drawn, without the invisible resize borders GetWindowRect includes.
pub(in crate::computer_use) fn frame(hwnd: HWND) -> Option<Rect> {
    let mut frame = RECT::default();
    // SAFETY: out-pointers to a local of the size asked for.
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut frame as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        || unsafe { GetWindowRect(hwnd, &mut frame) }.is_ok();
    read.then(|| rect(&frame))
}

fn foreground_root() -> HWND {
    // SAFETY: plain window queries.
    unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) }
}

/// The title and process id of the window in front.
pub(in crate::computer_use) fn foreground() -> (String, u32) {
    let window = TopWindow::new(foreground_root());
    (window.title, window.pid)
}

/// Every process's name and parent.
fn processes() -> HashMap<u32, (String, u32)> {
    let mut found = HashMap::new();
    // SAFETY: the entry is initialized with its size and the snapshot stays open for the walk.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let snapshot = windows::core::Owned::new(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(*snapshot, &mut entry).is_err() {
            return found;
        }
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let name = match exe.len().checked_sub(4) {
                Some(cut) if exe.to_ascii_lowercase().ends_with(".exe") => exe[..cut].to_string(),
                _ => exe,
            };
            found.insert(entry.th32ProcessID, (name, entry.th32ParentProcessID));
            match Process32NextW(*snapshot, &mut entry) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() => break,
                Err(_) => break,
            }
        }
    }
    found
}

/// The processes of the app this helper was started by, found among its ancestors by name. Its
/// windows are the agent's own chat, so they are left out unless the model names them.
fn own_app(processes: &HashMap<u32, (String, u32)>) -> HashSet<u32> {
    let mut own = HashSet::new();
    let mut pid = std::process::id();
    for _ in 0..8 {
        let Some((name, parent)) = processes.get(&pid) else {
            break;
        };
        if OWN_APP.contains(&name.to_lowercase().as_str()) {
            own.insert(pid);
        }
        if *parent == 0 || *parent == pid {
            break;
        }
        pid = *parent;
    }
    own
}

/// A window that may be listed, with its place front to back.
struct Candidate {
    top: TopWindow,
    rect: Rect,
    /// Its part on the screen.
    visible: Rect,
    z: usize,
    taskbar: bool,
    minimized: bool,
}

/// Whether `popup` is a menu, a list or the like that is open over `main`: a window of the same
/// program, in front of it, with neither a title nor a title bar.
fn opened_by(popup: &Candidate, main: &Candidate) -> bool {
    const SHADOWS: [&str; 2] = ["SysShadow", "tooltips_class32"];
    // SAFETY: a plain window query; a window that is gone has no style.
    let style = unsafe { GetWindowLongPtrW(popup.top.hwnd, GWL_STYLE) } as u32;
    popup.top.pid == main.top.pid
        && popup.z < main.z
        && !popup.minimized
        && !popup.taskbar
        && popup.top.trimmed_title().is_empty()
        && style & WS_CAPTION.0 != WS_CAPTION.0
        && !SHADOWS.contains(&popup.top.class_name.as_str())
}

fn candidates(screen: &Rect, foreground: HWND) -> Vec<Candidate> {
    let foreground_pid = TopWindow::new(foreground).pid;
    top_windows()
        .into_iter()
        .enumerate()
        .filter_map(|(z, top)| {
            if SKIPPED_CLASSES.contains(&top.class_name.as_str()) {
                return None;
            }
            // SAFETY: a plain window query.
            if unsafe { IsIconic(top.hwnd) }.as_bool() {
                return (!top.trimmed_title().is_empty()).then(|| Candidate {
                    top,
                    rect: Rect::default(),
                    visible: Rect::default(),
                    z,
                    taskbar: false,
                    minimized: true,
                });
            }
            let rect = frame(top.hwnd)?;
            let visible = rect.intersect(screen)?;
            if visible.width < 4 || visible.height < 4 {
                return None;
            }
            let taskbar = matches!(
                top.class_name.as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            );
            let desktop = matches!(top.class_name.as_str(), "Progman" | "WorkerW");
            let wanted = if desktop {
                top.hwnd == foreground
            } else {
                taskbar
                    || !top.trimmed_title().is_empty()
                    || top.class_name == "#32768"
                    || (foreground_pid != 0 && top.pid == foreground_pid)
            };
            wanted.then_some(Candidate {
                top,
                rect,
                visible,
                z,
                taskbar,
                minimized: false,
            })
        })
        .collect()
}

fn matches(top: &TopWindow, query: &DesktopQuery) -> bool {
    if let Some(handle) = query.handle {
        return top.hwnd.0 as usize == handle;
    }
    if let Some(pid) = query.pid {
        return u64::from(top.pid) == pid;
    }
    match &query.title {
        Some(title) => top
            .trimmed_title()
            .to_lowercase()
            .contains(&title.trim().to_lowercase()),
        None => true,
    }
}

/// Reads the windows the query names, or every window on the screen.
pub(in crate::computer_use) fn read_desktop(query: &DesktopQuery) -> DriverResult<DesktopSnapshot> {
    let clock = Instant::now();
    let screen = virtual_screen();
    let foreground = foreground_root();
    let all = candidates(&screen, foreground);
    let processes = processes();
    let own = own_app(&processes);
    let named = query.names_a_window();

    // The order they are listed in: the one in front, the others front to back, the taskbar last.
    let mut order: Vec<usize> = Vec::new();
    if let Some(front) = all
        .iter()
        .position(|c| c.top.hwnd == foreground && !c.taskbar)
    {
        order.push(front);
    }
    if !query.foreground_only {
        order.extend((0..all.len()).filter(|&i| !all[i].taskbar && all[i].top.hwnd != foreground));
        order.extend((0..all.len()).filter(|&i| all[i].taskbar));
    }
    if named {
        order.retain(|&i| matches(&all[i].top, query));
        if order.is_empty() {
            let titles: Vec<String> = all
                .iter()
                .filter(|c| !c.top.trimmed_title().is_empty())
                .take(20)
                .map(|c| format!("{:?}", c.top.trimmed_title()))
                .collect();
            return Err(format!(
                "No window on the screen matches. Windows: {}.",
                titles.join(", ")
            ));
        }
    }

    // A menu or a list that is open is a window of its own over the one that opened it.
    let mut popups = 0..0;
    if query.foreground_only || query.handle.is_some() {
        if let Some(&main) = order.first() {
            let first = order.len();
            order.extend((0..all.len()).filter(|&i| i != main && opened_by(&all[i], &all[main])));
            popups = first..order.len();
        }
    }

    let mut snapshot = DesktopSnapshot::default();
    let mut statuses: Vec<WindowStatus> = Vec::new();
    for &i in &order {
        let candidate = &all[i];
        let higher = || all.iter().filter(|c| c.z < candidate.z && !c.minimized);
        // SAFETY: a plain window query that does not wait for the window's thread.
        let status = if !named && own.contains(&candidate.top.pid) {
            WindowStatus::OwnApp
        } else if candidate.minimized {
            WindowStatus::Minimized
        } else if unsafe { IsHungAppWindow(candidate.top.hwnd) }.as_bool() {
            WindowStatus::NotResponding
        } else if !named && higher().any(|c| c.visible.covers(&candidate.visible)) {
            WindowStatus::Covered
        } else {
            WindowStatus::Read
        };
        statuses.push(status);
    }
    let readable = statuses
        .iter()
        .filter(|s| **s == WindowStatus::Read)
        .count();
    let has_taskbar = order.iter().any(|&i| all[i].taskbar);

    with_automation(false, |uia| {
        let request = cache_request(uia).map_err(|e| e.message())?;
        let walker = unsafe { uia.ControlViewWalker() }.map_err(|e| e.message())?;
        let mut left_to_read = readable;
        for (position, &i) in order.iter().enumerate() {
            let candidate = &all[i];
            let mut window = DesktopWindow::new(
                candidate.top.hwnd.0 as usize,
                &candidate.top.title,
                processes
                    .get(&candidate.top.pid)
                    .map_or("", |(name, _)| name.as_str()),
                candidate.rect,
            );
            window.pid = candidate.top.pid;
            window.foreground = candidate.top.hwnd == foreground;
            window.taskbar = candidate.taskbar;
            window.status = statuses[position].clone();
            let index = snapshot.windows.len();
            if window.status == WindowStatus::Read {
                let used = snapshot.elements.len();
                let entries_left = query.max_elements.saturating_sub(used);
                let time_left = query
                    .budget_ms
                    .saturating_sub(clock.elapsed().as_millis() as u64);
                let others = left_to_read - 1;
                let (cap, time) = if entries_left == 0 || time_left == 0 {
                    (0, 0)
                } else if candidate.taskbar {
                    (entries_left.min(TASKBAR_SHARE), time_left)
                } else if window.foreground && others > 0 {
                    let reserve = if has_taskbar {
                        TASKBAR_SHARE.min(entries_left / 4)
                    } else {
                        0
                    };
                    ((entries_left - reserve) * 2 / 3, time_left / 2)
                } else {
                    let reserve = if has_taskbar && !candidate.taskbar {
                        TASKBAR_SHARE.min(entries_left / 4)
                    } else {
                        0
                    };
                    (
                        ((entries_left - reserve) / left_to_read.max(1)).max(10),
                        time_left / left_to_read.max(1) as u64,
                    )
                };
                left_to_read = left_to_read.saturating_sub(1);
                if cap == 0 || time == 0 {
                    snapshot.full = true;
                    window.status = WindowStatus::Failed(if time == 0 {
                        "out of time".into()
                    } else {
                        "the list was full".into()
                    });
                } else {
                    // Some programs list an open menu under the window too: it is read once, from
                    // its own window.
                    let over = |i: usize| !named || order[popups.clone()].contains(&i);
                    let occluders: Vec<Rect> = all
                        .iter()
                        .enumerate()
                        // The app's mouse goes through its card.
                        .filter(|(i, c)| {
                            over(*i)
                                && c.z < candidate.z
                                && !c.minimized
                                && c.top.trimmed_title() != CARD_TITLE
                        })
                        .map(|(_, c)| c.visible)
                        .collect();
                    let deadline = Instant::now() + Duration::from_millis(time);
                    let mut reading = walk_window(
                        uia, &request, &walker, candidate, index, &occluders, cap, deadline,
                    );
                    if let Some(had) = page_to_read_again(candidate, &reading, deadline) {
                        std::thread::sleep(Duration::from_millis(PAGE_FILL_WAIT_MS));
                        if let Ok(again) = walk_window(
                            uia, &request, &walker, candidate, index, &occluders, cap, deadline,
                        ) {
                            if again.0.len() > had {
                                reading = Ok(again);
                            }
                        }
                    }
                    match reading {
                        Ok((elements, partial)) => {
                            if partial {
                                window.status = WindowStatus::Partial;
                                if snapshot.elements.len() + elements.len() >= query.max_elements {
                                    snapshot.full = true;
                                }
                            }
                            snapshot.elements.extend(elements);
                        }
                        Err(error) => {
                            window.status = WindowStatus::Failed(error.message().to_string());
                        }
                    }
                }
            }
            snapshot.windows.push(window);
        }
        Ok(())
    })?;
    Ok(snapshot)
}

/// The number of elements of a first reading whose page Chromium has not filled in yet, when there is
/// time to read the window again; once per window.
fn page_to_read_again(
    candidate: &Candidate,
    reading: &windows::core::Result<(Vec<Element>, bool)>,
    deadline: Instant,
) -> Option<usize> {
    let Ok((elements, _)) = reading else {
        return None;
    };
    let time_left = deadline.saturating_duration_since(Instant::now());
    if !candidate.top.class_name.starts_with("Chrome_WidgetWin")
        || time_left < Duration::from_millis(PAGE_FILL_WAIT_MS * 2)
        || !page_still_empty(&candidate.visible, elements)
    {
        return None;
    }
    let handle = candidate.top.hwnd.0 as usize;
    let mut read_again = READ_AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    if read_again.contains(&handle) {
        return None;
    }
    read_again.push(handle);
    Some(elements.len())
}

fn cache_request(uia: &IUIAutomation) -> windows::core::Result<IUIAutomationCacheRequest> {
    // SAFETY: COM calls on interfaces this function owns.
    unsafe {
        let request = uia.CreateCacheRequest()?;
        for property in [
            UIA_RuntimeIdPropertyId,
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsKeyboardFocusablePropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_IsInvokePatternAvailablePropertyId,
            UIA_IsTogglePatternAvailablePropertyId,
            UIA_IsSelectionItemPatternAvailablePropertyId,
            UIA_IsExpandCollapsePatternAvailablePropertyId,
            // A cached pattern carries only the properties asked for beside it.
            UIA_ToggleToggleStatePropertyId,
            UIA_ValueValuePropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
            UIA_ExpandCollapseExpandCollapseStatePropertyId,
            UIA_ScrollVerticallyScrollablePropertyId,
            UIA_ScrollHorizontallyScrollablePropertyId,
            UIA_ScrollVerticalScrollPercentPropertyId,
            UIA_ScrollHorizontalScrollPercentPropertyId,
        ] {
            request.AddProperty(property)?;
        }
        for pattern in [
            UIA_TogglePatternId,
            UIA_ValuePatternId,
            UIA_SelectionItemPatternId,
            UIA_ExpandCollapsePatternId,
            UIA_ScrollPatternId,
        ] {
            request.AddPattern(pattern)?;
        }
        request.SetTreeFilter(&uia.ControlViewCondition()?)?;
        request.SetAutomationElementMode(AutomationElementMode_Full)?;
        Ok(request)
    }
}

/// Controls the mouse or keyboard acts on, by control type.
const CONTROLS: [i32; 15] = [
    UIA_ButtonControlTypeId.0,
    UIA_CheckBoxControlTypeId.0,
    UIA_ComboBoxControlTypeId.0,
    UIA_EditControlTypeId.0,
    UIA_HyperlinkControlTypeId.0,
    UIA_ListItemControlTypeId.0,
    UIA_MenuItemControlTypeId.0,
    UIA_RadioButtonControlTypeId.0,
    UIA_SliderControlTypeId.0,
    UIA_SpinnerControlTypeId.0,
    UIA_SplitButtonControlTypeId.0,
    UIA_TabItemControlTypeId.0,
    UIA_TreeItemControlTypeId.0,
    UIA_DataItemControlTypeId.0,
    UIA_HeaderItemControlTypeId.0,
];
/// Whose children are parts of it rather than controls of their own, so they are not walked.
const WHOLE: [i32; 12] = [
    UIA_ButtonControlTypeId.0,
    UIA_CheckBoxControlTypeId.0,
    UIA_ComboBoxControlTypeId.0,
    UIA_EditControlTypeId.0,
    UIA_HyperlinkControlTypeId.0,
    UIA_RadioButtonControlTypeId.0,
    UIA_SliderControlTypeId.0,
    UIA_SplitButtonControlTypeId.0,
    UIA_ProgressBarControlTypeId.0,
    UIA_ScrollBarControlTypeId.0,
    UIA_ImageControlTypeId.0,
    UIA_TextControlTypeId.0,
];

fn flag(value: windows::core::Result<BOOL>) -> bool {
    value.map(|b| b.as_bool()).unwrap_or(false)
}

/// A cached boolean property.
fn cached_bool(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: a cached property read.
    unsafe { element.GetCachedPropertyValue(property) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

fn runtime_id(element: &IUIAutomationElement) -> Vec<i32> {
    // SAFETY: a cached property read into a local buffer of its stated size.
    unsafe {
        let Ok(id) = element.GetCachedPropertyValue(UIA_RuntimeIdPropertyId) else {
            return Vec::new();
        };
        let mut buffer = [0; 64];
        let mut count = 0;
        if VariantToInt32Array(&id, &mut buffer, &mut count).is_err() {
            return Vec::new();
        }
        buffer
            .get(..count as usize)
            .map(<[i32]>::to_vec)
            .unwrap_or_default()
    }
}

/// What one element is, when it is worth a line, and whether its children are walked.
fn classify(
    element: &IUIAutomationElement,
    window: usize,
    visible: Rect,
    ancestor_name: Option<&str>,
) -> (Option<Element>, bool) {
    // SAFETY: cached property and pattern reads on a live element.
    unsafe {
        let role_id = element.CachedControlType().map(|t| t.0).unwrap_or(0);
        let name = element
            .CachedName()
            .map(|b| b.to_string())
            .unwrap_or_default();
        let focusable = flag(element.CachedIsKeyboardFocusable());
        let actionable = cached_bool(element, UIA_IsInvokePatternAvailablePropertyId)
            || cached_bool(element, UIA_IsTogglePatternAvailablePropertyId)
            || cached_bool(element, UIA_IsSelectionItemPatternAvailablePropertyId)
            || cached_bool(element, UIA_IsExpandCollapsePatternAvailablePropertyId);
        let scroll = element
            .GetCachedPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            .ok()
            .and_then(|p| {
                let vertical = flag(p.CachedVerticallyScrollable())
                    .then(|| p.CachedVerticalScrollPercent().ok())
                    .flatten();
                let horizontal = flag(p.CachedHorizontallyScrollable())
                    .then(|| p.CachedHorizontalScrollPercent().ok())
                    .flatten();
                (vertical.is_some() || horizontal.is_some()).then_some((vertical, horizontal))
            });
        let control = CONTROLS.contains(&role_id)
            || (role_id == UIA_DocumentControlTypeId.0 && focusable)
            || (actionable && (focusable || !name.trim().is_empty()));
        let kind = if control {
            ElementKind::Control
        } else if scroll.is_some() {
            ElementKind::Scroll
        } else if role_id == UIA_TextControlTypeId.0
            && !name.trim().is_empty()
            && ancestor_name.map(str::trim) != Some(name.trim())
        {
            ElementKind::Text
        } else {
            return (None, true);
        };
        let walk = !(WHOLE.contains(&role_id)
            || (role_id == UIA_MenuItemControlTypeId.0
                && element
                    .GetCachedPatternAs::<IUIAutomationExpandCollapsePattern>(
                        UIA_ExpandCollapsePatternId,
                    )
                    .and_then(|p| p.CachedExpandCollapseState())
                    .map(|s| s != ExpandCollapseState_Expanded)
                    .unwrap_or(true)));
        let mut found = Element::new(
            window,
            kind,
            control_type_name(role_id),
            &clip_text(&name),
            visible,
        );
        found.role_id = role_id;
        found.scroll = scroll;
        if kind == ElementKind::Text {
            return (Some(found), walk);
        }
        found.automation_id = clip_text(
            &element
                .CachedAutomationId()
                .map(|b| b.to_string())
                .unwrap_or_default(),
        );
        found.enabled = element
            .CachedIsEnabled()
            .map(|b| b.as_bool())
            .unwrap_or(true);
        found.focused = flag(element.CachedHasKeyboardFocus());
        found.password = flag(element.CachedIsPassword());
        if !found.password {
            found.value = element
                .GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|p| p.CachedValue())
                .ok()
                .map(|b| clip_text(&b.to_string()))
                .filter(|v| !v.is_empty());
        }
        if let Ok(toggle) =
            element.GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        {
            found.toggle = match toggle.CachedToggleState() {
                Ok(s) if s == ToggleState_On => Some("on"),
                Ok(s) if s == ToggleState_Off => Some("off"),
                Ok(s) if s == ToggleState_Indeterminate => Some("mixed"),
                _ => None,
            };
        }
        found.selected = element
            .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .and_then(|p| p.CachedIsSelected())
            .map(|b| b.as_bool())
            .unwrap_or(false);
        found.expanded = element
            .GetCachedPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            .and_then(|p| p.CachedExpandCollapseState())
            .ok()
            .and_then(|s| {
                if s == ExpandCollapseState_Expanded {
                    Some(true)
                } else if s == ExpandCollapseState_Collapsed {
                    Some(false)
                } else {
                    None
                }
            });
        found.runtime_id = runtime_id(element);
        (Some(found), walk)
    }
}

/// One window, depth-first: the elements kept, and whether the walk stopped early.
#[allow(clippy::too_many_arguments)]
fn walk_window(
    uia: &IUIAutomation,
    request: &IUIAutomationCacheRequest,
    walker: &IUIAutomationTreeWalker,
    candidate: &Candidate,
    window: usize,
    occluders: &[Rect],
    cap: usize,
    deadline: Instant,
) -> windows::core::Result<(Vec<Element>, bool)> {
    // SAFETY: COM calls on interfaces this function owns.
    let root = unsafe { uia.ElementFromHandleBuildCache(candidate.top.hwnd, request)? };
    let text_cap = cap / 3;
    let mut kept: Vec<Element> = Vec::new();
    let mut texts = 0;
    let mut visited = 0usize;
    let visit_cap = cap * 12 + 400;
    // (element, the name of the nearest listed ancestor), deepest last.
    let mut stack: Vec<(IUIAutomationElement, Option<String>)> = Vec::new();
    let children = |parent: &IUIAutomationElement| -> Vec<IUIAutomationElement> {
        let mut found = Vec::new();
        // SAFETY: COM calls on live elements.
        let mut child = unsafe { walker.GetFirstChildElementBuildCache(parent, request) }.ok();
        while let Some(current) = child {
            child = unsafe { walker.GetNextSiblingElementBuildCache(&current, request) }.ok();
            found.push(current);
            if found.len() > 2000 {
                break;
            }
        }
        found
    };
    for child in children(&root).into_iter().rev() {
        stack.push((child, None));
    }
    let mut partial = false;
    while let Some((element, ancestor)) = stack.pop() {
        if Instant::now() > deadline || kept.len() >= cap || visited >= visit_cap {
            partial = true;
            break;
        }
        visited += 1;
        // SAFETY: cached property reads on a live element.
        let (offscreen, bounds) = unsafe {
            (
                flag(element.CachedIsOffscreen()),
                element
                    .CachedBoundingRectangle()
                    .map(|r| rect(&r))
                    .unwrap_or_default(),
            )
        };
        if offscreen {
            continue;
        }
        let visible = if bounds.is_empty() {
            None
        } else {
            match bounds.intersect(&candidate.visible) {
                Some(visible) => Some(visible),
                // Outside its window: scrolled away. Its children are too.
                None => continue,
            }
        };
        let (found, walk) = match visible {
            Some(visible) => classify(&element, window, visible, ancestor.as_deref()),
            None => (None, true),
        };
        let mut nearest = ancestor;
        if let Some(found) = found {
            let (x, y) = found.rect.center();
            let hidden = occluders.iter().any(|o| o.contains(x, y));
            let room = found.kind != ElementKind::Text || texts < text_cap;
            if !hidden && room {
                if found.kind == ElementKind::Text {
                    texts += 1;
                }
                nearest = Some(found.name.clone());
                kept.push(found);
            }
        }
        if walk {
            for child in children(&element).into_iter().rev() {
                stack.push((child, nearest.clone()));
            }
        }
    }
    Ok((kept, partial))
}

/// Finds a control of a snapshot again in its window.
pub(super) fn find(
    uia: &IUIAutomation,
    window: &DesktopWindow,
    element: &Element,
) -> Result<Option<(HWND, IUIAutomationElement)>, String> {
    let hwnd = HWND(window.handle as _);
    // SAFETY: plain window queries.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err("its window has closed".into());
    }
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        return Err(format!("its window {:?} is not responding", window.title));
    }
    if element.runtime_id.is_empty() {
        return Ok(None);
    }
    // SAFETY: COM calls on interfaces this function owns.
    let found = unsafe {
        let condition = uia
            .CreatePropertyCondition(
                UIA_RuntimeIdPropertyId,
                &InitVariantFromInt32Array(&element.runtime_id).map_err(|e| e.message())?,
            )
            .map_err(|e| e.message())?;
        uia.ElementFromHandle(hwnd)
            .and_then(|root| root.FindFirst(TreeScope_Subtree, &condition))
    };
    match found {
        Ok(found) => Ok(Some((hwnd, found))),
        // Too slow to tell: the snapshot's own position stands.
        Err(e) if e.code().0 as u32 == UIA_E_TIMEOUT => Ok(None),
        Err(_) => Err("it is no longer in its window".into()),
    }
}

/// Where a control of a snapshot is now, and whether another program's window lies over its middle.
pub(in crate::computer_use) fn locate(
    window: &DesktopWindow,
    element: &Element,
) -> DriverResult<Option<Located>> {
    with_automation(false, |uia| {
        let Some((hwnd, found)) = find(uia, window, element)? else {
            return Ok(None);
        };
        // SAFETY: current property reads on a live element.
        let (bounds, offscreen, role) = unsafe {
            (
                found
                    .CurrentBoundingRectangle()
                    .map(|r| rect(&r))
                    .unwrap_or_default(),
                flag(found.CurrentIsOffscreen()),
                found.CurrentControlType().map(|t| t.0).unwrap_or(0),
            )
        };
        if role != element.role_id {
            return Err("it has changed".into());
        }
        let screen = virtual_screen();
        let visible = frame(hwnd)
            .and_then(|f| f.intersect(&screen))
            .and_then(|f| bounds.intersect(&f));
        let Some(visible) = visible.filter(|_| !offscreen && !bounds.is_empty()) else {
            return Err("it is no longer on the screen".into());
        };
        let (x, y) = visible.center();
        // SAFETY: plain window queries.
        let at = unsafe {
            GetAncestor(
                WindowFromPoint(POINT {
                    x: x as i32,
                    y: y as i32,
                }),
                GA_ROOT,
            )
        };
        let over = TopWindow::new(at);
        let covered_by = (!at.0.is_null()
            && at != hwnd
            && over.pid != window.pid
            && over.class_name != super::super::win_frame::CLASS_NAME
            && over.class_name != super::super::win_marks::CLASS_NAME
            && over.class_name != "tooltips_class32")
            .then(|| {
                if over.trimmed_title().is_empty() {
                    over.class_name.clone()
                } else {
                    over.trimmed_title().to_string()
                }
            });
        Ok(Some(Located {
            rect: visible,
            covered_by,
        }))
    })
}

/// The control under a place of the screen.
pub(in crate::computer_use) fn element_at(x: i64, y: i64) -> DriverResult<Option<PointedAt>> {
    with_automation(false, |uia| {
        // SAFETY: COM calls on interfaces this function owns.
        let found = unsafe {
            uia.ElementFromPoint(POINT {
                x: x as i32,
                y: y as i32,
            })
        };
        Ok(found.ok().map(|element| pointed(uia, &element)))
    })
}

/// The control that has the keyboard.
pub(in crate::computer_use) fn focused_element() -> DriverResult<Option<PointedAt>> {
    with_automation(false, |uia| {
        // SAFETY: COM calls on interfaces this function owns.
        let found = unsafe { uia.GetFocusedElement() };
        Ok(found.ok().map(|element| pointed(uia, &element)))
    })
}

/// What a live element is, and the window it is in. An element without a name of its own, the text
/// or picture inside a button, is named by the control around it.
fn pointed(uia: &IUIAutomation, element: &IUIAutomationElement) -> PointedAt {
    // SAFETY: current property reads on live elements; a failed read counts as empty.
    unsafe {
        let role = |e: &IUIAutomationElement| {
            control_type_name(e.CurrentControlType().map(|t| t.0).unwrap_or(0))
        };
        let name = |e: &IUIAutomationElement| {
            clip_text(e.CurrentName().unwrap_or_default().to_string().trim())
        };
        let mut chosen = element.clone();
        if matches!(role(element), "Text" | "Image" | "Group" | "Pane" | "") {
            if let Ok(walker) = uia.ControlViewWalker() {
                let mut around = element.clone();
                for _ in 0..3 {
                    let Ok(parent) = walker.GetParentElement(&around) else {
                        break;
                    };
                    if matches!(
                        role(&parent),
                        "Button"
                            | "Hyperlink"
                            | "MenuItem"
                            | "ListItem"
                            | "TabItem"
                            | "TreeItem"
                            | "CheckBox"
                            | "RadioButton"
                            | "SplitButton"
                    ) {
                        chosen = parent;
                        break;
                    }
                    around = parent;
                }
            }
        }
        let password = flag(chosen.CurrentIsPassword());
        let pid = chosen.CurrentProcessId().unwrap_or(0) as u32;
        let foreground = TopWindow::new(foreground_root());
        let window = if foreground.pid == pid {
            foreground.trimmed_title().to_string()
        } else {
            String::new()
        };
        PointedAt {
            role: role(&chosen).to_string(),
            name: name(&chosen),
            automation_id: chosen.CurrentAutomationId().unwrap_or_default().to_string(),
            password,
            enabled: flag(chosen.CurrentIsEnabled()),
            window,
            process: processes()
                .get(&pid)
                .map(|(name, _)| name.clone())
                .unwrap_or_default(),
            value: (!password)
                .then(|| {
                    chosen
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|p| p.CurrentValue())
                        .ok()
                        .map(|b| clip_text(&b.to_string()))
                })
                .flatten(),
        }
    }
}

/// The value a control of a snapshot shows now.
pub(in crate::computer_use) fn read_value(
    window: &DesktopWindow,
    element: &Element,
) -> DriverResult<Option<String>> {
    with_automation(false, |uia| {
        let Some((_, found)) = find(uia, window, element)? else {
            return Ok(None);
        };
        // SAFETY: a current pattern read on a live element.
        Ok(unsafe {
            found
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|p| p.CurrentValue())
                .ok()
                .map(|b| b.to_string())
        })
    })
}

/// A visible top-level window by a part of its title or its process id, the one in front first.
pub(in crate::computer_use) fn find_window(
    title: Option<&str>,
    pid: Option<u64>,
) -> Option<(HWND, String)> {
    let query = crate::computer_use::driver::WindowQuery {
        title: title.map(str::to_string),
        pid,
        max_elements: 0,
        budget_ms: 0,
    };
    let mut others = Vec::new();
    let tops: Vec<TopWindow> = top_windows()
        .into_iter()
        .filter(|w| !SKIPPED_CLASSES.contains(&w.class_name.as_str()))
        .collect();
    super::choose(&tops, &query, &mut others).map(|w| (w.hwnd, w.title))
}

/// The visible top-level windows with a title: handle, title, process id.
pub(in crate::computer_use) fn titled_windows() -> Vec<(usize, String, u32)> {
    top_windows()
        .into_iter()
        .filter(|w| !w.trimmed_title().is_empty())
        .map(|w| (w.hwnd.0 as usize, w.title, w.pid))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_app_is_found_among_the_ancestors_by_name() {
        let me = std::process::id();
        let processes: HashMap<u32, (String, u32)> = [
            (me, ("ai-bridge-agent-tools".to_string(), 20)),
            (20, ("claude".to_string(), 10)),
            (10, ("AI Bridge".to_string(), 4)),
            (4, ("explorer".to_string(), 0)),
        ]
        .into_iter()
        .collect();
        assert_eq!(own_app(&processes), HashSet::from([10]));
        let alone: HashMap<u32, (String, u32)> = [
            (me, ("cargo-test".to_string(), 4)),
            (4, ("explorer".to_string(), 0)),
        ]
        .into_iter()
        .collect();
        assert!(own_app(&alone).is_empty());
    }

    #[test]
    fn every_process_has_a_name_and_this_one_is_among_them() {
        let found = processes();
        assert!(found.contains_key(&std::process::id()));
        assert!(found
            .values()
            .all(|(name, _)| !name.to_ascii_lowercase().ends_with(".exe")));
    }
}
