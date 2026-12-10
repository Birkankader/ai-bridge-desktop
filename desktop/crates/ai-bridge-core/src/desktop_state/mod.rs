//! Which windows were open when the app last quit: `~/.ai-bridge/desktop-state.json`.
//!
//! The JetBrains plugin restored its chat tabs after an IDE restart (`EditorTabStateService`: each
//! tab's page and title). The desktop form is this file (ARCHITECTURE section 7): every window that
//! was open when the app last quit comes back on the page it was showing, where it was.
//!
//! ```text
//! { "version": 1,
//!   "windows": [{ "route": "sessions/<id>?workingDir=...",
//!                 "x": 120, "y": 80, "width": 1280, "height": 820, "maximized": false }],
//!   "updateRestart": 1765360000000 }
//! ```
//!
//! * `route` is the page's path and query as the window has it now, without the leading slash.
//! * `x`, `y`, `width` and `height` are physical pixels: the outer position of the window and the
//!   inner size. While a window is maximized they stay the last normal geometry, so that
//!   un-maximizing a restored window gives a sensible size; `maximized` says it was maximized.
//! * `minimized: true` (absent otherwise) says the window was minimized. Only a start that follows an
//!   update brings it back minimized; any other start shows it, because the person opened the app to
//!   see it.
//! * `updateRestart` (milliseconds since 1970) is written with the list by the save before an
//!   update's install ([`WindowTracker::save_for_update`]), and every other write takes it out. A
//!   start that finds it no older than [`UPDATE_RESTART_WINDOW`] is the start the installer made
//!   ([`Loaded::after_update`]): the windows come back as they were, minimized ones minimized.
//! * The first window in the list takes the `main` label on the next start; the others get fresh
//!   panel ids. A window on the settings keeps the `settings` label the singleton is found by
//!   ([`plan`]).
//!
//! # What lives here, and what does not
//!
//! The core owns the rules: the file format and its leniency ([`load`]), which routes may come
//! back ([`restorable_route`]), the merge of one window's facts into the list and the closing rule
//! ([`WindowTracker`]), the debounce, and whether a saved place still exists on the monitors of
//! today ([`place`]). The app crate only reads the facts from Tauri (url, position, size, the
//! maximized flag, the monitors), hands them over, and builds the windows the plan names. The
//! install path asks for a save through the Host (`Host::save_window_state`).
//!
//! # Rules
//!
//! * **Never a failure.** A missing, empty, unreadable or too-new file means the start the app always
//!   had: one main window. The cause is logged. An unreadable file is moved to
//!   `desktop-state.json.bad` (one copy, overwritten) so it is neither lost nor read again.
//! * **Only chat and settings windows.** A route has to start with `sessions/` or `settings` and
//!   carry only query keys the page knows, among them the `workingDir` the page needs. A review
//!   window (`diff/...`) belongs to one tool call and is never restored; neither is anything else,
//!   and such a window drops out of the list.
//! * **The browser rule.** Closing a window while others stay open removes it from the list, two
//!   seconds later ([`CLOSE_GRACE`]: a log-off may close the windows one by one, and then all of
//!   them stay); closing the last one keeps it, and so does quitting and the updater's install.
//!   The last window you closed comes back.
//! * **Writes are atomic and keep unknown keys**, like the other `~/.ai-bridge` files
//!   ([`update_json_file`](crate::settings::atomic_json::update_json_file)).

mod file;
mod geometry;
mod plan;
mod route;
mod tracker;

use serde_json::{Map, Value};

pub use file::{
    load, Loaded, BAD_SUFFIX, FORMAT_VERSION, MAX_WINDOWS, UPDATE_RESTART_KEY,
    UPDATE_RESTART_WINDOW,
};
pub use geometry::{place, Defaults, MonitorArea, Placement, MIN_VISIBLE_PX, TITLE_AREA_PX};
pub use plan::{plan, Planned, MAIN_LABEL, SETTINGS_LABEL};
pub use route::{restorable_route, KNOWN_QUERY_KEYS};
pub use tracker::{Refresh, WindowFacts, WindowTracker, CLOSE_GRACE, SAVE_DELAY};

/// `~/.ai-bridge/desktop-state.json`
pub const FILE_NAME: &str = "desktop-state.json";

/// The largest width or height a saved window may have. Anything above is not a screen.
const MAX_DIMENSION: u64 = 32_767;

/// A window's place, in physical pixels: the outer position and the inner size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// One window of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedWindow {
    /// The page, as [`restorable_route`] normalizes it.
    pub route: String,
    /// Where it was. `None` when that was never known (a window minimized before anything was read)
    /// or the file did not say: the window then opens at the default place and size.
    pub geometry: Option<Geometry>,
    pub maximized: bool,
    /// It was minimized (`geometry` is then its last normal place).
    pub minimized: bool,
}

impl SavedWindow {
    /// The entry as written to the file. Geometry that is unknown is left out.
    pub fn to_json(&self) -> Value {
        let mut entry = Map::new();
        entry.insert("route".into(), self.route.clone().into());
        if let Some(g) = &self.geometry {
            entry.insert("x".into(), g.x.into());
            entry.insert("y".into(), g.y.into());
            entry.insert("width".into(), g.width.into());
            entry.insert("height".into(), g.height.into());
        }
        entry.insert("maximized".into(), self.maximized.into());
        if self.minimized {
            entry.insert("minimized".into(), true.into());
        }
        Value::Object(entry)
    }

    /// Read one entry of the file. `Err` names why this window cannot come back; a geometry that is
    /// missing or makes no sense is not a reason (the window opens at the default place).
    pub fn from_json(entry: &Value) -> Result<Self, String> {
        let Some(object) = entry.as_object() else {
            return Err("the entry is not an object".into());
        };
        let Some(route) = object.get("route").and_then(Value::as_str) else {
            return Err("the entry has no route".into());
        };
        let Some(route) = restorable_route(route) else {
            return Err(format!("the route {route:?} is not a page that comes back"));
        };
        let geometry = (|| {
            let x = integer(object.get("x")?)?;
            let y = integer(object.get("y")?)?;
            let width = integer(object.get("width")?)?;
            let height = integer(object.get("height")?)?;
            let fits = |n: i64| (1..=MAX_DIMENSION as i64).contains(&n);
            if !fits(width) || !fits(height) {
                return None;
            }
            Some(Geometry {
                x: i32::try_from(x).ok()?,
                y: i32::try_from(y).ok()?,
                width: width as u32,
                height: height as u32,
            })
        })();
        let maximized = object
            .get("maximized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let minimized = object
            .get("minimized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(Self {
            route,
            geometry,
            maximized,
            minimized,
        })
    }
}

/// A JSON number that is a whole number, as `i64`. A hand-edited `120.0` counts.
fn integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 1e15)
            .map(|f| f as i64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_entry_round_trips_through_its_json() {
        let window = SavedWindow {
            route: "sessions/abc?workingDir=C%3A%5Cwork".into(),
            geometry: Some(Geometry {
                x: -1920,
                y: 40,
                width: 1280,
                height: 820,
            }),
            maximized: true,
            minimized: false,
        };
        let json = window.to_json();
        assert_eq!(
            json,
            json!({
                "route": "sessions/abc?workingDir=C%3A%5Cwork",
                "x": -1920, "y": 40, "width": 1280, "height": 820, "maximized": true
            })
        );
        assert_eq!(SavedWindow::from_json(&json), Ok(window));
    }

    #[test]
    fn a_minimized_window_says_so_and_an_older_file_means_it_was_not() {
        let window = SavedWindow {
            route: "board".into(),
            geometry: None,
            maximized: false,
            minimized: true,
        };
        let json = window.to_json();
        assert_eq!(
            json,
            json!({ "route": "board", "maximized": false, "minimized": true })
        );
        assert_eq!(SavedWindow::from_json(&json), Ok(window));
        let older = SavedWindow::from_json(&json!({ "route": "board" })).unwrap();
        assert!(!older.minimized);
    }

    #[test]
    fn a_geometry_that_makes_no_sense_opens_the_window_at_the_default_place() {
        for entry in [
            json!({ "route": "sessions/new?workingDir=%2Fp" }),
            json!({ "route": "sessions/new?workingDir=%2Fp", "x": 1, "y": 2, "width": 0, "height": 5 }),
            json!({ "route": "sessions/new?workingDir=%2Fp", "x": 1, "y": 2, "width": 99999, "height": 5 }),
            json!({ "route": "sessions/new?workingDir=%2Fp", "x": "1", "y": 2, "width": 800, "height": 600 }),
            json!({ "route": "sessions/new?workingDir=%2Fp", "x": 5000000000i64, "y": 2, "width": 800, "height": 600 }),
        ] {
            let window = SavedWindow::from_json(&entry).unwrap();
            assert_eq!(window.route, "sessions/new?workingDir=%2Fp");
            assert_eq!(window.geometry, None, "{entry}");
            assert!(!window.maximized);
        }
        // A whole number written as 120.0 is still a whole number.
        let window = SavedWindow::from_json(
            &json!({ "route": "settings?workingDir=%2Fp", "x": 120.0, "y": 80, "width": 800.0, "height": 600 }),
        )
        .unwrap();
        assert_eq!(
            window.geometry,
            Some(Geometry {
                x: 120,
                y: 80,
                width: 800,
                height: 600
            })
        );
    }

    #[test]
    fn an_entry_that_is_not_a_page_that_comes_back_is_refused_with_its_reason() {
        assert!(SavedWindow::from_json(&json!("sessions/new?workingDir=%2Fp")).is_err());
        assert!(SavedWindow::from_json(&json!({ "x": 1 })).is_err());
        let refused = SavedWindow::from_json(&json!({ "route": "diff/toolu_1" })).unwrap_err();
        assert!(refused.contains("diff/toolu_1"), "{refused}");
    }
}
