use super::{control_type_name, walk_elements, TopWindow};
use crate::computer_use::{
    app_test::AppTest,
    controls::{Action, Snapshot, Target, Window},
    driver::DriverResult,
};
use std::{
    sync::{Arc, Once},
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, BSTR},
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{
            Com::{
                CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
            },
            StationsAndDesktops::EnumDesktopWindows,
            Variant::{InitVariantFromInt32Array, VariantToInt32Array},
        },
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{GetAncestor, GetForegroundWindow, IsHungAppWindow, GA_ROOT},
        },
    },
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(super) fn with_automation<T>(
    test: bool,
    work: impl FnOnce(&IUIAutomation) -> DriverResult<T>,
) -> DriverResult<T> {
    // One use of the multithreaded apartment for as long as the program runs: without it every read
    // that ends unloads UI Automation, and the next one loads it again.
    static KEPT: Once = Once::new();
    KEPT.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|e| e.message())?;
    let _apartment = Apartment;
    let automation: IUIAutomation2 =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| e.message())?;
    unsafe {
        if test {
            automation.SetAutoSetFocus(false).map_err(|e| e.message())?;
        }
        automation
            .SetConnectionTimeout(1500)
            .map_err(|e| e.message())?;
        automation
            .SetTransactionTimeout(1500)
            .map_err(|e| e.message())?;
    }
    // Named, so it is let go of before the apartment: a temporary of the last expression outlives the
    // locals, and the last apartment takes UI Automation's library with it.
    let automation: IUIAutomation = automation.cast().map_err(|e| e.message())?;
    work(&automation)
}

fn foreground() -> HWND {
    unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) }
}

fn check_window(expected: &Window) -> DriverResult<HWND> {
    let hwnd = HWND(expected.handle as _);
    if let Some(test) = &expected.test {
        if !test_windows(test)?
            .iter()
            .any(|w| w.hwnd == hwnd && w.pid == expected.pid)
        {
            return Err("The test window closed or changed".into());
        }
    } else if hwnd.0.is_null() || foreground() != hwnd {
        return Err("Foreground window changed".into());
    }
    let window = TopWindow::new(hwnd);
    if window.pid != expected.pid || window.title != expected.title {
        return Err("Window identity changed".into());
    }
    Ok(hwnd)
}

pub(in crate::computer_use) fn list_controls() -> DriverResult<Snapshot> {
    snapshot(foreground(), None)
}

fn test_windows(test: &AppTest) -> DriverResult<Vec<TopWindow>> {
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        EnumDesktopWindows(Some(test.handle()), Some(super::collect_window), LPARAM(&mut handles as *mut _ as isize))
            .map_err(|e| format!("No test window could be listed yet ({e}). Check the launch command and wait for its window."))?;
    }
    Ok(handles
        .into_iter()
        .filter(|h| unsafe { super::IsWindowVisible(*h).as_bool() })
        .map(TopWindow::new)
        .filter(|w| test.owns(w.pid))
        .collect())
}

pub(in crate::computer_use) fn list_test_controls(
    test: &Arc<AppTest>,
    title: Option<&str>,
) -> DriverResult<Snapshot> {
    let windows = test_windows(test)?;
    let window = match title {
        Some(title) => windows.iter().find(|w| w.title == title),
        None => windows
            .iter()
            .find(|w| {
                !w.title.is_empty()
                    && unsafe {
                        windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(w.hwnd)
                            .as_bool()
                    }
            })
            .or_else(|| windows.first()),
    };
    let window = window.ok_or_else(|| {
        let titles: Vec<_> = windows.iter().map(|w| &w.title).collect();
        format!("No matching window in the test application. Test windows: {titles:?}. Wait for startup or check the launch command.")
    })?;
    snapshot(window.hwnd, Some(test.clone()))
}

fn snapshot(hwnd: HWND, test: Option<Arc<AppTest>>) -> DriverResult<Snapshot> {
    with_automation(test.is_some(), |uia| {
        if hwnd.0.is_null() || unsafe { IsHungAppWindow(hwnd) }.as_bool() {
            return Err("The window is unavailable.".into());
        }
        let top = TopWindow::new(hwnd);
        let window = Window {
            test,
            handle: hwnd.0 as usize,
            pid: top.pid,
            title: top.title,
        };
        let (targets, partial) =
            scan(uia, hwnd, window.test.as_deref()).map_err(|e| e.message())?;
        check_window(&window)?;
        Ok(Snapshot {
            window,
            targets,
            partial,
        })
    })
}

fn scan(
    uia: &IUIAutomation,
    hwnd: HWND,
    test: Option<&AppTest>,
) -> windows::core::Result<(Vec<Target>, bool)> {
    let started = Instant::now();
    // Cache only what the action checks. No control values are fetched during discovery.
    let (root, request) = unsafe {
        let request = uia.CreateCacheRequest()?;
        if test.is_some() {
            request.AddProperty(UIA_ProcessIdPropertyId)?;
        }
        for id in [
            UIA_RuntimeIdPropertyId,
            UIA_NamePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_ControlTypePropertyId,
            UIA_IsPasswordPropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            request.AddProperty(id)?;
        }
        (uia.ElementFromHandle(hwnd)?, request)
    };
    let mut processes = std::collections::HashMap::new();
    let walk = walk_elements(uia, &root, &request, 200, 1200, &started, |e, parent| {
        if parent < 0 {
            return None;
        }
        unsafe {
            if let Some(test) = test {
                let pid = e.CachedProcessId().ok()? as u32;
                if !*processes.entry(pid).or_insert_with(|| test.owns(pid)) {
                    return None;
                }
            }
            if e.CachedIsOffscreen().ok()?.as_bool() || e.CachedIsPassword().ok()?.as_bool() {
                return None;
            }
            let name = e.CachedName().ok()?.to_string();
            let automation_id = e.CachedAutomationId().ok()?.to_string();
            if name.is_empty() && automation_id.is_empty() {
                return None;
            }
            let role = e.CachedControlType().ok()?.0;
            let id = e.GetCachedPropertyValue(UIA_RuntimeIdPropertyId).ok()?;
            let mut buffer = [0; 64];
            let mut count = 0;
            VariantToInt32Array(&id, &mut buffer, &mut count).ok()?;
            let runtime_id = buffer.get(..count as usize)?.to_vec();
            if runtime_id.is_empty() {
                return None;
            }
            Some(Target {
                runtime_id,
                name,
                automation_id,
                role,
                kind: control_type_name(role).into(),
                enabled: e.CachedIsEnabled().ok()?.as_bool(),
            })
        }
    })?;
    Ok((
        walk.elements.into_iter().flatten().collect(),
        walk.timed_out || walk.full,
    ))
}

fn resolve(
    uia: &IUIAutomation,
    hwnd: HWND,
    target: &Target,
) -> windows::core::Result<IUIAutomationElement> {
    unsafe {
        let condition = uia.CreatePropertyCondition(
            UIA_RuntimeIdPropertyId,
            &InitVariantFromInt32Array(&target.runtime_id)?,
        )?;
        uia.ElementFromHandle(hwnd)?
            .FindFirst(TreeScope_Descendants, &condition)
    }
}

pub(in crate::computer_use) fn control_step(
    window: &Window,
    target: &Target,
    action: &Action,
) -> DriverResult<()> {
    let until = Instant::now() + Duration::from_secs(2);
    with_automation(window.test.is_some(), |uia| loop {
        let hwnd = check_window(window)?;
        let e = resolve(uia, hwnd, target)
            .map_err(|_| "The observed control is no longer available")?;
        // Use a newly resolved UIA element for the operation itself. No input is routed by focus.
        unsafe {
            let current =
                |r: windows::core::Result<BSTR>| r.map(|s| s.to_string()).map_err(|e| e.message());
            if current(e.CurrentAutomationId())? != target.automation_id
                || current(e.CurrentName())? != target.name
                || e.CurrentControlType().map_err(|e| e.message())?.0 != target.role
                || e.CurrentIsPassword().map_err(|e| e.message())?.as_bool()
                || e.CurrentIsOffscreen().map_err(|e| e.message())?.as_bool()
                || (window
                    .test
                    .as_ref()
                    .is_some_and(|test| !test.owns(e.CurrentProcessId().unwrap_or(0) as u32)))
            {
                return Err("Control changed, is hidden, or is protected".into());
            }
            if !e.CurrentIsEnabled().map_err(|e| e.message())?.as_bool() {
                if matches!(action, Action::WaitEnabled { .. }) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(75));
                    continue;
                }
                return Err("Control is disabled".into());
            }
            match action {
                Action::WaitEnabled { .. } => {
                    check_window(window)?;
                }
                Action::Invoke { .. } => {
                    let p = e
                        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        .map_err(|_| "Control does not support invoke")?;
                    check_window(window)?;
                    p.Invoke()
                        .map_err(|err| format!("Invoke outcome uncertain: {}", err.message()))?;
                }
                Action::SetValue { value: s, .. } | Action::VerifyValue { value: s, .. } => {
                    let p = e
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .map_err(|_| "Control does not expose a value")?;
                    check_window(window)?;
                    if matches!(action, Action::SetValue { .. }) {
                        p.SetValue(&BSTR::from(s.as_str())).map_err(|err| {
                            format!("Set value outcome uncertain: {}", err.message())
                        })?;
                    } else if current(p.CurrentValue())? != *s {
                        return Err("Control value did not match".into());
                    }
                }
            }
        }
        return Ok(());
    })
}
