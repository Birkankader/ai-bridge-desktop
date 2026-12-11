//! Windows: acting on a control of a snapshot through UI Automation's patterns, without the mouse or
//! the keyboard (press_control, set_control_text, scroll_control).
//!
//! Every call goes to the control's own provider: a button is invoked, a check box toggled, a list
//! item selected, a field's value set, an area scrolled. No input reaches the window and it is not
//! brought to the front, so it may lie behind others and the user keeps the mouse and the keyboard.
//! UI Automation is told not to move the focus to the control (`SetAutoSetFocus(false)`).
//!
//! What would open over the user's work - a drop-down list, a menu - is refused here and left to the
//! mouse tools, which take the screen openly.

use std::time::Duration;

use windows::core::{Interface, BSTR};
use windows::Win32::UI::Accessibility::*;

use super::controls::with_automation;
use crate::computer_use::background::{new_text, Background, Direction, Done};
use crate::computer_use::desktop::{DesktopWindow, Element};
use crate::computer_use::driver::DriverResult;

/// How long a field is given to show what was set before it is read back.
const SETTLES: Duration = Duration::from_millis(60);
/// Small increments per step of scroll_control: a mouse-wheel notch scrolls about three lines.
const INCREMENTS_PER_STEP: u32 = 3;
/// How far up the tree the area that scrolls is looked for.
const SCROLL_ANCESTORS: usize = 30;

/// A failed UI Automation call, said for the model.
fn failed(what: &str, error: &windows::core::Error) -> String {
    match error.code().0 as u32 {
        0x8007_0005 => "Windows refused: its window runs with higher rights (as administrator), so only the user can do this step.".to_string(),
        UIA_E_ELEMENTNOTAVAILABLE => "it is no longer there. Take a snapshot again.".to_string(),
        UIA_E_ELEMENTNOTENABLED => "it is disabled.".to_string(),
        UIA_E_TIMEOUT => format!("the app did not answer in time, so whether it was {what} is not known. Take a snapshot to see."),
        UIA_E_NOTSUPPORTED | UIA_E_INVALIDOPERATION => format!("the app would not let it be {what} this way. Use the mouse tools with the label."),
        _ => format!("it could not be {what}: {}", error.message()),
    }
}

fn pattern<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: a current pattern read on a live element.
    unsafe { element.GetCurrentPatternAs::<T>(id) }.ok()
}

/// Acts on `element` of `window` as `action` asks.
pub(in crate::computer_use) fn act(
    window: &DesktopWindow,
    element: &Element,
    action: &Background,
) -> DriverResult<Done> {
    // `true`: UI Automation does not move the focus to the control it acts on.
    with_automation(true, |uia| {
        let Some((_, found)) = super::desktop::find(uia, window, element)? else {
            return Err("it could not be found again in time. Take a snapshot again.".to_string());
        };
        // SAFETY: current property reads on a live element.
        let (role, enabled, password) = unsafe {
            (
                found.CurrentControlType().map(|t| t.0).unwrap_or(0),
                found
                    .CurrentIsEnabled()
                    .map(|b| b.as_bool())
                    .unwrap_or(true),
                found
                    .CurrentIsPassword()
                    .map(|b| b.as_bool())
                    .unwrap_or(false),
            )
        };
        if role != element.role_id {
            return Err("it has changed since the snapshot. Take a snapshot again.".into());
        }
        if !enabled && !matches!(action, Background::Scroll { .. }) {
            return Err("it is disabled.".into());
        }
        match action {
            Background::Press => press(&found, role),
            Background::SetText { text, mode } => {
                if password || element.password {
                    return Err("it is a password field: ask the user to type the password.".into());
                }
                set_text(&found, text, *mode)
            }
            Background::Scroll { direction, amount } => {
                scroll(uia, &found, *direction, *amount, window.handle)
            }
        }
    })
}

fn press(found: &IUIAutomationElement, role: i32) -> DriverResult<Done> {
    let expands = pattern::<IUIAutomationExpandCollapsePattern>(found, UIA_ExpandCollapsePatternId);
    if role == UIA_ComboBoxControlTypeId.0 {
        return Err("it is a drop-down list, and opening it would draw over the user's work. If it takes text, use set_control_text; else left_click it with the label, which takes the mouse.".into());
    }
    if role == UIA_MenuItemControlTypeId.0 && expands.is_some() {
        return Err("it opens a menu, which takes the keyboard from the user. For a menu bar use window_menu; else left_click it with the label, which takes the mouse.".into());
    }
    let toggle = || -> Option<DriverResult<Done>> {
        let toggle = pattern::<IUIAutomationTogglePattern>(found, UIA_TogglePatternId)?;
        // SAFETY: pattern calls on a live element.
        Some(unsafe {
            toggle
                .Toggle()
                .map_err(|e| failed("toggled", &e))
                .map(|()| {
                    Done::Toggled(toggle.CurrentToggleState().ok().and_then(|s| {
                        if s == ToggleState_On {
                            Some("on")
                        } else if s == ToggleState_Off {
                            Some("off")
                        } else if s == ToggleState_Indeterminate {
                            Some("mixed")
                        } else {
                            None
                        }
                    }))
                })
        })
    };
    let select = || -> Option<DriverResult<Done>> {
        let item = pattern::<IUIAutomationSelectionItemPattern>(found, UIA_SelectionItemPatternId)?;
        // SAFETY: a pattern call on a live element.
        Some(
            unsafe { item.Select() }
                .map_err(|e| failed("selected", &e))
                .map(|()| Done::Selected),
        )
    };
    // A check box is toggled and a radio button selected even where they can be invoked as well
    // (Win32's can), so the answer says what they are now.
    if role == UIA_CheckBoxControlTypeId.0 {
        if let Some(done) = toggle() {
            return done;
        }
    }
    if role == UIA_RadioButtonControlTypeId.0 {
        if let Some(done) = select() {
            return done;
        }
    }
    // SAFETY: pattern calls on live elements.
    unsafe {
        if let Some(invoke) = pattern::<IUIAutomationInvokePattern>(found, UIA_InvokePatternId) {
            invoke.Invoke().map_err(|e| failed("pressed", &e))?;
            return Ok(Done::Invoked);
        }
        if let Some(done) = toggle().or_else(select) {
            return done;
        }
        if let Some(expands) = expands {
            let collapsed = expands
                .CurrentExpandCollapseState()
                .map(|s| s != ExpandCollapseState_Expanded)
                .unwrap_or(true);
            return if collapsed {
                expands.Expand().map_err(|e| failed("expanded", &e))?;
                Ok(Done::Expanded)
            } else {
                expands.Collapse().map_err(|e| failed("collapsed", &e))?;
                Ok(Done::Collapsed)
            };
        }
        if let Some(legacy) =
            pattern::<IUIAutomationLegacyIAccessiblePattern>(found, UIA_LegacyIAccessiblePatternId)
        {
            let action = legacy
                .CurrentDefaultAction()
                .map(|b| b.to_string())
                .unwrap_or_default();
            if !action.trim().is_empty() {
                legacy
                    .DoDefaultAction()
                    .map_err(|e| failed("pressed", &e))?;
                return Ok(Done::DefaultAction(action));
            }
        }
    }
    Err("it offers no action that works without the mouse. left_click it with the label, which takes the mouse.".into())
}

fn set_text(
    found: &IUIAutomationElement,
    text: &str,
    mode: Option<crate::computer_use::background::TextMode>,
) -> DriverResult<Done> {
    let Some(value) = pattern::<IUIAutomationValuePattern>(found, UIA_ValuePatternId) else {
        return Err("it takes no text without the keyboard. Use type with the label, which takes the keyboard.".into());
    };
    // SAFETY: pattern calls on a live element.
    unsafe {
        if value
            .CurrentIsReadOnly()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            return Err("its text cannot be set without the keyboard, as is usual for rich-text editors, documents and chat message boxes. Use type with the label, which takes the keyboard.".into());
        }
        let before = value
            .CurrentValue()
            .map(|b| b.to_string())
            .unwrap_or_default();
        let expected = new_text(&before, text, mode)?;
        value
            .SetValue(&BSTR::from(expected.as_str()))
            .map_err(|e| failed("set", &e))?;
        std::thread::sleep(SETTLES);
        let now = value.CurrentValue().ok().map(|b| b.to_string());
        Ok(Done::Text {
            before,
            now,
            expected,
            mode,
        })
    }
}

/// The scroll percentages and whether it can scroll at all, each way.
fn position(scroll: &IUIAutomationScrollPattern) -> (Option<f64>, Option<f64>) {
    // SAFETY: current property reads of a live pattern.
    unsafe {
        let vertical = scroll
            .CurrentVerticallyScrollable()
            .map(|b| b.as_bool())
            .unwrap_or(false)
            .then(|| scroll.CurrentVerticalScrollPercent().ok())
            .flatten();
        let horizontal = scroll
            .CurrentHorizontallyScrollable()
            .map(|b| b.as_bool())
            .unwrap_or(false)
            .then(|| scroll.CurrentHorizontalScrollPercent().ok())
            .flatten();
        (vertical, horizontal)
    }
}

fn scroll(
    uia: &IUIAutomation,
    found: &IUIAutomationElement,
    direction: Direction,
    amount: u32,
    window: usize,
) -> DriverResult<Done> {
    // The control itself, or the nearest area around it that scrolls this way.
    // SAFETY: COM calls on interfaces this function owns.
    let walker = unsafe { uia.ControlViewWalker() }.map_err(|e| e.message())?;
    let mut current = found.clone();
    let mut area = None;
    for _ in 0..SCROLL_ANCESTORS {
        if let Some(scroll) = pattern::<IUIAutomationScrollPattern>(&current, UIA_ScrollPatternId) {
            let (vertical, horizontal) = position(&scroll);
            if (direction.vertical() && vertical.is_some())
                || (!direction.vertical() && horizontal.is_some())
            {
                area = Some(scroll);
                break;
            }
        }
        // SAFETY: COM calls on live elements; the walk stops at the window itself.
        let top = unsafe { current.CurrentNativeWindowHandle() }
            .map(|h| h.0 as usize == window)
            .unwrap_or(false);
        if top {
            break;
        }
        match unsafe { walker.GetParentElement(&current) } {
            Ok(parent) => current = parent,
            Err(_) => break,
        }
    }
    let Some(area) = area else {
        return Err(format!(
            "it is not in an area that scrolls {} without the mouse. Use scroll with the label, which takes the mouse.",
            if direction.vertical() { "up and down" } else { "sideways" }
        ));
    };
    let read = |(vertical, horizontal): (Option<f64>, Option<f64>)| {
        if direction.vertical() {
            vertical
        } else {
            horizontal
        }
    };
    let before = position(&area);
    let at_end = read(before).is_some_and(|p| {
        if direction.forward() {
            p >= 99.999
        } else {
            p <= 0.001
        }
    });
    if at_end {
        return Ok(Done::Scrolled {
            direction,
            moved: false,
            vertical: before.0,
            horizontal: before.1,
        });
    }
    let step = if direction.forward() {
        ScrollAmount_SmallIncrement
    } else {
        ScrollAmount_SmallDecrement
    };
    let (horizontal, vertical) = if direction.vertical() {
        (ScrollAmount_NoAmount, step)
    } else {
        (step, ScrollAmount_NoAmount)
    };
    for done in 0..amount * INCREMENTS_PER_STEP {
        // SAFETY: a pattern call on a live element.
        if let Err(error) = unsafe { area.Scroll(horizontal, vertical) } {
            // The end came before the last step.
            if done > 0 {
                break;
            }
            return Err(failed("scrolled", &error));
        }
    }
    let after = position(&area);
    Ok(Done::Scrolled {
        direction,
        moved: read(after) != read(before),
        vertical: after.0,
        horizontal: after.1,
    })
}
