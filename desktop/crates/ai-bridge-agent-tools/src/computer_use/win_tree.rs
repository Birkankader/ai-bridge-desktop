//! Windows: the window tree reader behind window_layout, through UI Automation.
//!
//! Ports `backend/src/agent-tools/computer-use/win-tree.ts`, which compiled a C# reader into the
//! computer-use PowerShell helper the first time it was used. This is the same reader over the
//! native `IUIAutomation` (the `windows` crate).
//!
//! Most toolkits show their controls to UI Automation: WPF, WinForms, JavaFX, Qt, Win32. Swing does not;
//! it draws its controls itself and UI Automation sees one empty window. Its controls are readable only
//! through the Java Access Bridge's client API ([`super::win_jab`]), when the bridge is on in that Java.
//! The reader uses it for AWT/Swing windows and falls back to UI Automation, saying why, when it cannot.
//!
//! [`read`] returns one JSON object: the window, then its elements in breadth-first order with their
//! parent's index, each with the properties its source names (UI Automation's or the bridge's), boxes in
//! screen pixels. Nothing is renamed here; `window_layout` does the rest.

use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use serde_json::{json, Map, Value};
use windows::core::BSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_Full, CUIAutomation, IUIAutomation, IUIAutomationCacheRequest,
    IUIAutomationElement, IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern,
    IUIAutomationTogglePattern, IUIAutomationValuePattern, ToggleState_Indeterminate,
    ToggleState_Off, ToggleState_On, TreeScope_Children, UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_FrameworkIdPropertyId, UIA_HasKeyboardFocusPropertyId, UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId,
    UIA_NativeWindowHandlePropertyId, UIA_ProcessIdPropertyId, UIA_ScrollPatternId,
    UIA_SelectionItemIsSelectedPropertyId, UIA_SelectionItemPatternId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowRect, IsIconic, GA_ROOT,
};

use super::driver::{DriverResult, WindowQuery};
use crate::jsfmt::slice_utf16;

/// The longest text a field carries; longer is cut with an ellipsis.
const MAX_TEXT: usize = 200;

/// The text of a field, cut to [`MAX_TEXT`] UTF-16 units (a surrogate pair is never split).
pub(crate) fn clip_text(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= MAX_TEXT {
        return text.to_string();
    }
    let keep = if (0xd800..0xdc00).contains(&units[MAX_TEXT - 1]) {
        MAX_TEXT - 1
    } else {
        MAX_TEXT
    };
    format!("{}\u{2026}", slice_utf16(text, keep))
}

fn put_text(map: &mut Map<String, Value>, name: &str, value: &str) {
    if !value.is_empty() {
        map.insert(name.to_string(), Value::String(clip_text(value)));
    }
}

fn bstr(value: windows::core::Result<BSTR>) -> String {
    value.map(|b| b.to_string()).unwrap_or_default()
}

fn rect_json(rect: &RECT) -> Value {
    json!([
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top
    ])
}

/// `Process.ProcessName` for every process: the executable's name without `.exe`.
fn process_names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    // SAFETY: a snapshot handle closed below; the entry is initialized with its size as the API asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let name = if exe.to_ascii_lowercase().ends_with(".exe") {
                exe[..exe.len() - 4].to_string()
            } else {
                exe
            };
            names.insert(entry.th32ProcessID, name);
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

fn system_dpi() -> i32 {
    // SAFETY: the screen DC is released.
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX);
        ReleaseDC(None, dc);
        dpi
    }
}

fn automation() -> windows::core::Result<IUIAutomation> {
    // SAFETY: joins the multithreaded apartment (an error only says the thread already has one).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }
}

// --- Choosing the window --------------------------------------------------------------------------

fn top_request(automation: &IUIAutomation) -> windows::core::Result<IUIAutomationCacheRequest> {
    // SAFETY: COM calls on interfaces this function owns.
    unsafe {
        let request = automation.CreateCacheRequest()?;
        request.AddProperty(UIA_NamePropertyId)?;
        request.AddProperty(UIA_ProcessIdPropertyId)?;
        request.AddProperty(UIA_ClassNamePropertyId)?;
        request.AddProperty(UIA_NativeWindowHandlePropertyId)?;
        request.AddProperty(UIA_FrameworkIdPropertyId)?;
        request.SetAutomationElementMode(AutomationElementMode_Full)?;
        Ok(request)
    }
}

/// The top-level windows, front to back.
fn top_windows(automation: &IUIAutomation) -> windows::core::Result<Vec<IUIAutomationElement>> {
    // SAFETY: COM calls on interfaces this function owns.
    unsafe {
        let request = top_request(automation)?;
        let all = automation.GetRootElement()?.FindAllBuildCache(
            TreeScope_Children,
            &automation.CreateTrueCondition()?,
            &request,
        )?;
        let mut windows = Vec::new();
        for index in 0..all.Length()? {
            windows.push(all.GetElement(index)?);
        }
        Ok(windows)
    }
}

fn title(element: &IUIAutomationElement) -> String {
    // SAFETY: a cached property read.
    bstr(unsafe { element.CachedName() }).trim().to_string()
}

fn process_id(element: &IUIAutomationElement) -> u32 {
    // SAFETY: a cached property read.
    unsafe { element.CachedProcessId() }.unwrap_or(0).max(0) as u32
}

fn native_handle(element: &IUIAutomationElement) -> isize {
    // SAFETY: a cached property read.
    unsafe { element.CachedNativeWindowHandle() }
        .map(|h| h.0 as isize)
        .unwrap_or(0)
}

/// The window asked for, front-most first; the others that also match go to `others`.
fn choose(
    automation: &IUIAutomation,
    tops: &[IUIAutomationElement],
    query: &WindowQuery,
    others: &mut Vec<IUIAutomationElement>,
) -> Option<IUIAutomationElement> {
    let mut found: Vec<IUIAutomationElement> = Vec::new();
    if let Some(pid) = query.pid.filter(|pid| *pid > 0) {
        // A process's untitled windows are mostly helpers, so titled ones first.
        found.extend(
            tops.iter()
                .filter(|e| u64::from(process_id(e)) == pid && !title(e).is_empty())
                .cloned(),
        );
        found.extend(
            tops.iter()
                .filter(|e| u64::from(process_id(e)) == pid && title(e).is_empty())
                .cloned(),
        );
    } else if let Some(wanted) = query.title.as_deref().filter(|t| !t.is_empty()) {
        let wanted = wanted.trim().to_lowercase();
        found.extend(
            tops.iter()
                .filter(|e| title(e).to_lowercase() == wanted)
                .cloned(),
        );
        found.extend(
            tops.iter()
                .filter(|e| {
                    let name = title(e).to_lowercase();
                    name != wanted && name.contains(&wanted)
                })
                .cloned(),
        );
    } else {
        // SAFETY: plain window queries.
        let foreground = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        found.extend(
            tops.iter()
                .filter(|e| native_handle(e) == foreground.0 as isize)
                .cloned(),
        );
        if found.is_empty() && !foreground.0.is_null() {
            if let Ok(request) = top_request(automation) {
                // SAFETY: COM call on a live interface.
                if let Ok(element) =
                    unsafe { automation.ElementFromHandleBuildCache(foreground, &request) }
                {
                    found.push(element);
                }
            }
        }
    }
    if found.is_empty() {
        return None;
    }
    let first = found.remove(0);
    others.extend(found);
    Some(first)
}

fn top_entry(element: &IUIAutomationElement, names: &HashMap<u32, String>) -> Value {
    let mut entry = Map::new();
    // SAFETY: cached property reads.
    entry.insert(
        "title".to_string(),
        Value::String(clip_text(&bstr(unsafe { element.CachedName() }))),
    );
    let pid = process_id(element);
    entry.insert("pid".to_string(), json!(pid));
    put_text(
        &mut entry,
        "process",
        names.get(&pid).map_or("", String::as_str),
    );
    put_text(
        &mut entry,
        "className",
        &bstr(unsafe { element.CachedClassName() }),
    );
    Value::Object(entry)
}

/// Reads the window asked for and its elements as one JSON object.
pub fn read(query: &WindowQuery) -> DriverResult<Value> {
    let clock = Instant::now();
    let automation =
        automation().map_err(|e| format!("UI Automation is not available: {}", e.message()))?;
    let tops = top_windows(&automation).map_err(|e| e.message())?;
    let names = process_names();
    let mut others: Vec<IUIAutomationElement> = Vec::new();
    let window = choose(&automation, &tops, query, &mut others);
    let mut result = Map::new();
    result.insert("dpi".to_string(), json!(system_dpi()));
    let Some(window) = window else {
        let listed: Vec<Value> = tops
            .iter()
            .filter(|e| !title(e).is_empty())
            .map(|e| top_entry(e, &names))
            .collect();
        result.insert("windows".to_string(), Value::Array(listed));
        return Ok(Value::Object(result));
    };
    // SAFETY: cached property reads and plain window queries.
    let hwnd = HWND(native_handle(&window) as *mut _);
    let class_name = bstr(unsafe { window.CachedClassName() });
    let pid = process_id(&window);
    let mut info = Map::new();
    info.insert(
        "title".to_string(),
        Value::String(clip_text(&bstr(unsafe { window.CachedName() }))),
    );
    info.insert("pid".to_string(), json!(pid));
    put_text(
        &mut info,
        "process",
        names.get(&pid).map_or("", String::as_str),
    );
    put_text(&mut info, "className", &class_name);
    put_text(
        &mut info,
        "frameworkId",
        &bstr(unsafe { window.CachedFrameworkId() }),
    );
    // The frame as drawn, without the invisible resize borders GetWindowRect includes.
    let mut frame = RECT::default();
    let has_frame = !hwnd.0.is_null()
        && (unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut frame as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
        }
        .is_ok()
            || unsafe { GetWindowRect(hwnd, &mut frame) }.is_ok());
    if has_frame {
        info.insert("boundingRectangle".to_string(), rect_json(&frame));
    }
    info.insert(
        "isMinimized".to_string(),
        json!(!hwnd.0.is_null() && unsafe { IsIconic(hwnd) }.as_bool()),
    );
    let foreground = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
    info.insert(
        "isForeground".to_string(),
        json!(!hwnd.0.is_null() && hwnd == foreground),
    );
    result.insert("window".to_string(), Value::Object(info));
    if !others.is_empty() {
        result.insert(
            "alsoMatched".to_string(),
            Value::Array(
                others
                    .iter()
                    .take(10)
                    .map(|e| top_entry(e, &names))
                    .collect(),
            ),
        );
    }
    if class_name.starts_with("SunAwt") && !hwnd.0.is_null() {
        match super::win_jab::read(hwnd, pid, query.max_elements, query.budget_ms, &clock) {
            Ok(walk) => {
                result.insert("source".to_string(), json!("java-access-bridge"));
                result.insert("elements".to_string(), Value::Array(walk.elements));
                result.insert("full".to_string(), json!(walk.full));
                result.insert("timedOut".to_string(), json!(walk.timed_out));
                result.insert("unread".to_string(), json!(walk.unread));
                return Ok(Value::Object(result));
            }
            Err(problem) => {
                put_text(&mut result, "java", &problem);
            }
        }
    }
    uia_walk(
        &automation,
        &window,
        query.max_elements,
        query.budget_ms,
        &clock,
        &mut result,
    )
    .map_err(|e| e.message())?;
    Ok(Value::Object(result))
}

// --- UI Automation --------------------------------------------------------------------------------

fn element_request(automation: &IUIAutomation) -> windows::core::Result<IUIAutomationCacheRequest> {
    // SAFETY: COM calls on interfaces this function owns.
    unsafe {
        let request = automation.CreateCacheRequest()?;
        for property in [
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_ClassNamePropertyId,
            UIA_FrameworkIdPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_IsPasswordPropertyId,
            // A cached pattern carries only the properties asked for beside it.
            UIA_ToggleToggleStatePropertyId,
            UIA_ValueValuePropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
        ] {
            request.AddProperty(property)?;
        }
        request.AddPattern(UIA_ScrollPatternId)?;
        request.AddPattern(UIA_TogglePatternId)?;
        request.AddPattern(UIA_ValuePatternId)?;
        request.AddPattern(UIA_SelectionItemPatternId)?;
        request.SetTreeFilter(&automation.ControlViewCondition()?)?;
        request.SetAutomationElementMode(AutomationElementMode_Full)?;
        Ok(request)
    }
}

/// UI Automation's control type ids (50000...) as the programmatic names the managed API printed.
pub fn control_type_name(id: i32) -> &'static str {
    const NAMES: [&str; 41] = [
        "Button",
        "Calendar",
        "CheckBox",
        "ComboBox",
        "Edit",
        "Hyperlink",
        "Image",
        "ListItem",
        "List",
        "Menu",
        "MenuBar",
        "MenuItem",
        "ProgressBar",
        "RadioButton",
        "ScrollBar",
        "Slider",
        "Spinner",
        "StatusBar",
        "Tab",
        "TabItem",
        "Text",
        "ToolBar",
        "ToolTip",
        "Tree",
        "TreeItem",
        "Custom",
        "Group",
        "Thumb",
        "DataGrid",
        "DataItem",
        "Document",
        "SplitButton",
        "Window",
        "Pane",
        "Header",
        "HeaderItem",
        "Table",
        "TitleBar",
        "Separator",
        "SemanticZoom",
        "AppBar",
    ];
    usize::try_from(id - 50000)
        .ok()
        .and_then(|i| NAMES.get(i))
        .copied()
        .unwrap_or("")
}

fn element_json(element: &IUIAutomationElement, parent: i64) -> Value {
    let mut map = Map::new();
    map.insert("parent".to_string(), json!(parent));
    // SAFETY: cached property and pattern reads on a live element.
    unsafe {
        put_text(
            &mut map,
            "controlType",
            control_type_name(element.CachedControlType().map(|t| t.0).unwrap_or(0)),
        );
        put_text(&mut map, "name", &bstr(element.CachedName()));
        put_text(
            &mut map,
            "automationId",
            &bstr(element.CachedAutomationId()),
        );
        put_text(&mut map, "className", &bstr(element.CachedClassName()));
        put_text(&mut map, "frameworkId", &bstr(element.CachedFrameworkId()));
        if let Ok(rect) = element.CachedBoundingRectangle() {
            // An element with no rectangle (offscreen) reads as all zeros.
            if rect.left != 0 || rect.top != 0 || rect.right != 0 || rect.bottom != 0 {
                map.insert("boundingRectangle".to_string(), rect_json(&rect));
            }
        }
        if element
            .CachedIsEnabled()
            .map(|b| !b.as_bool())
            .unwrap_or(false)
        {
            map.insert("isEnabled".to_string(), json!(false));
        }
        if element
            .CachedIsOffscreen()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            map.insert("isOffscreen".to_string(), json!(true));
        }
        if element
            .CachedHasKeyboardFocus()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            map.insert("hasKeyboardFocus".to_string(), json!(true));
        }
        if element
            .GetCachedPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            .is_ok()
        {
            map.insert("isScrollPatternAvailable".to_string(), json!(true));
        }
        if let Ok(toggle) =
            element.GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        {
            if let Ok(state) = toggle.CachedToggleState() {
                let word = if state == ToggleState_On {
                    Some("On")
                } else if state == ToggleState_Off {
                    Some("Off")
                } else if state == ToggleState_Indeterminate {
                    Some("Indeterminate")
                } else {
                    None
                };
                if let Some(word) = word {
                    map.insert("toggleState".to_string(), json!(word));
                }
            }
        }
        if let Ok(item) = element
            .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            if item
                .CachedIsSelected()
                .map(|b| b.as_bool())
                .unwrap_or(false)
            {
                map.insert("isSelected".to_string(), json!(true));
            }
        }
        if element
            .CachedIsPassword()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            map.insert("isPassword".to_string(), json!(true));
        } else if let Ok(value) =
            element.GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        {
            put_text(&mut map, "value", &bstr(value.CachedValue()));
        }
    }
    Value::Object(map)
}

fn uia_walk(
    automation: &IUIAutomation,
    window: &IUIAutomationElement,
    max: usize,
    budget_ms: u64,
    clock: &Instant,
    result: &mut Map<String, Value>,
) -> windows::core::Result<()> {
    let request = element_request(automation)?;
    // SAFETY: COM calls on interfaces this function owns.
    let walker = unsafe { automation.ControlViewWalker()? };
    let top = unsafe { window.BuildUpdatedCache(&request) }.unwrap_or_else(|_| window.clone());
    let over_budget = || clock.elapsed().as_millis() as u64 > budget_ms;

    let mut elements: Vec<Value> = vec![element_json(&top, -1)];
    let mut queue: VecDeque<(IUIAutomationElement, usize)> = VecDeque::new();
    queue.push_back((top, 0));
    let (mut timed_out, mut full) = (false, false);
    while !queue.is_empty() && !timed_out && !full {
        if over_budget() {
            timed_out = true;
            break;
        }
        let Some((parent, parent_index)) = queue.pop_front() else {
            break;
        };
        let mut child = unsafe { walker.GetFirstChildElementBuildCache(&parent, &request) }.ok();
        while let Some(current) = child {
            if elements.len() >= max {
                full = true;
                break;
            }
            elements.push(element_json(&current, parent_index as i64));
            let index = elements.len() - 1;
            queue.push_back((current.clone(), index));
            if over_budget() {
                timed_out = true;
                break;
            }
            child = unsafe { walker.GetNextSiblingElementBuildCache(&current, &request) }.ok();
        }
    }
    result.insert("source".to_string(), json!("uia"));
    result.insert("elements".to_string(), Value::Array(elements));
    result.insert("full".to_string(), json!(full));
    result.insert("timedOut".to_string(), json!(timed_out));
    result.insert("unread".to_string(), json!(queue.len()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_control_types_as_the_managed_api_did() {
        assert_eq!(control_type_name(50000), "Button");
        assert_eq!(control_type_name(50004), "Edit");
        assert_eq!(control_type_name(50032), "Window");
        assert_eq!(control_type_name(50037), "TitleBar");
        assert_eq!(control_type_name(50040), "AppBar");
        assert_eq!(control_type_name(50041), "");
        assert_eq!(control_type_name(0), "");
    }

    #[test]
    fn cuts_long_text_without_splitting_a_surrogate_pair() {
        assert_eq!(clip_text("short"), "short");
        let long = "a".repeat(250);
        assert_eq!(clip_text(&long), format!("{}\u{2026}", "a".repeat(200)));
        // The 200th unit is the first half of an emoji: it is dropped with its other half.
        let emoji = format!("{}{}", "a".repeat(199), "\u{1F600}b");
        assert_eq!(clip_text(&emoji), format!("{}\u{2026}", "a".repeat(199)));
    }

    #[test]
    fn writes_a_rectangle_as_x_y_width_height() {
        assert_eq!(
            rect_json(&RECT {
                left: 10,
                top: 20,
                right: 110,
                bottom: 70
            }),
            json!([10, 20, 100, 50])
        );
    }

    #[test]
    fn lists_the_process_names_without_the_exe_suffix() {
        let names = process_names();
        assert!(!names.is_empty());
        assert!(names
            .values()
            .all(|n| !n.to_ascii_lowercase().ends_with(".exe")));
        // This test process itself is among them.
        assert!(names.contains_key(&std::process::id()));
    }
}
