//! The card of voice control: a window beside the bar that shows a longer answer, such as a summary.
//!
//! * Like the bar it never takes the focus, lies over every program and is left out of pictures.
//! * It opens at the side of the screen, where it covers the least of the program the user works in,
//!   and later cards open where the user moved it to.
//! * What the app clicks for the user goes through it to the program below; the helper does that.
use ai_bridge_core::voice_control::CARD_TITLE;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize};

/// The card's label, which the capability names; never restored at the next start.
pub const LABEL: &str = "voice-card";
/// The card's page.
const ROUTE: &str = "voice-card";
/// Logical width, and the height until the page says how high it is.
const SIZE: (f64, f64) = (440.0, 140.0);
/// Logical gap between the card and the edges of the work area.
const MARGIN: f64 = 14.0;
/// The most of the work area's height it takes; the rest of a long text scrolls.
const MOST: f64 = 0.8;

/// Where the last card was when it closed.
static LEFT_AT: Mutex<Option<PhysicalPosition<i32>>> = Mutex::new(None);

pub fn is_card_label(label: &str) -> bool {
    label == LABEL
}

/// Shows the card; an open one stays as it is and its page shows the new text.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let window = crate::voice_control::build(app, LABEL, ROUTE, CARD_TITLE, SIZE)?;
    let left_at = LEFT_AT.lock().unwrap_or_else(|e| e.into_inner()).take();
    let known = left_at.filter(|at| {
        let there = app.monitor_from_point(f64::from(at.x), f64::from(at.y));
        there.is_ok_and(|monitor| monitor.is_some())
    });
    let bar = app.get_webview_window(crate::voice_control::LABEL);
    let monitor = bar
        .and_then(|bar| bar.current_monitor().ok().flatten())
        .or_else(|| crate::voice_control::pointed_monitor(app));
    if let Some(at) = known {
        window.set_position(at)?;
    } else if let Some(monitor) = monitor {
        let (area, scale) = (monitor.work_area(), monitor.scale_factor());
        let margin = (MARGIN * scale).round() as i32;
        let width = (SIZE.0 * scale).round() as i32;
        // The bar has the other side.
        let across = match crate::voice_control::place(app).across {
            1 => margin,
            _ => area.size.width as i32 - width - margin,
        };
        window.set_position(PhysicalPosition::new(
            area.position.x + across,
            area.position.y + margin,
        ))?;
    }
    crate::system_dictation::show_without_focus(&window);
    Ok(())
}

pub fn close(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    *LEFT_AT.lock().unwrap_or_else(|e| e.into_inner()) = window.outer_position().ok();
    window.close()
}

/// How high the card is and where its top goes, when `wanted` high at `top` in an area.
fn fitted(wanted: i32, top: i32, (first, height): (i32, i32)) -> (i32, i32) {
    let high = wanted.min((f64::from(height) * MOST) as i32);
    (high, top.min(first + height - high).max(first))
}

pub fn resize(app: &AppHandle, height: f64) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let scale = window.scale_factor()?;
    let wanted = (height * scale).ceil() as i32;
    let width = (SIZE.0 * scale).round() as u32;
    let at = window.outer_position()?;
    let Some(monitor) = window.current_monitor()? else {
        return window.set_size(PhysicalSize::new(width, wanted as u32));
    };
    let area = monitor.work_area();
    let room = (area.position.y, area.size.height as i32);
    let (high, top) = fitted(wanted, at.y, room);
    window.set_size(PhysicalSize::new(width, high as u32))?;
    if top != at.y {
        window.set_position(PhysicalPosition::new(at.x, top))?;
    }
    Ok(())
}

/// The card's window is gone, however it went.
pub fn closed(app: &AppHandle) {
    if let Some(services) = app.try_state::<Arc<ai_bridge_core::Services>>() {
        let services = Arc::clone(&services);
        tauri::async_runtime::spawn(async move {
            if let Some(session) = services.voice_control.session() {
                session.close_card();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_card_leaves_room_and_stays_on_the_screen() {
        let screen = (0, 1000);
        assert_eq!(fitted(300, 14, screen), (300, 14));
        assert_eq!(fitted(2_000, 14, screen), (800, 14));
        assert_eq!(fitted(300, 900, screen), (300, 700));
        assert_eq!(fitted(300, -40, (-1080, 1040)), (300, -340));
        assert!(is_card_label("voice-card") && !is_card_label("voice-control"));
    }
}
