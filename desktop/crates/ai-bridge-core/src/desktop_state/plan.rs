//! Which label a restored window gets.
//!
//! The label of a window is its `panelId`: the router and the session subscriptions know a window
//! by it. The first restored window takes the `main` label, the label the window of a plain start
//! has; the others get fresh panel ids. The one exception is a window on the settings: the settings
//! window is a singleton found by its label (`settings`), so the first of them gets that label back
//! and "open the settings" keeps reusing it. The next window then takes `main`.

use super::SavedWindow;

/// The label of the window that exists from startup.
pub const MAIN_LABEL: &str = "main";

/// The label of the settings window ("open the settings in a new window" reuses it).
pub const SETTINGS_LABEL: &str = "settings";

/// A window to open: its label and what was saved of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub label: String,
    pub window: SavedWindow,
}

/// Labels for `windows`, in order: `settings` for the first window on the settings, `main` for the
/// first of the others, and `fresh_label()` for every window after that.
pub fn plan(windows: Vec<SavedWindow>, mut fresh_label: impl FnMut() -> String) -> Vec<Planned> {
    let (mut settings_taken, mut main_taken) = (false, false);
    windows
        .into_iter()
        .map(|window| {
            let label = if is_settings(&window.route) && !settings_taken {
                settings_taken = true;
                SETTINGS_LABEL.to_owned()
            } else if !main_taken {
                main_taken = true;
                MAIN_LABEL.to_owned()
            } else {
                fresh_label()
            };
            Planned { label, window }
        })
        .collect()
}

fn is_settings(route: &str) -> bool {
    route
        .strip_prefix("settings")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(route: &str) -> SavedWindow {
        SavedWindow {
            route: route.into(),
            geometry: None,
            maximized: false,
            minimized: false,
        }
    }

    fn labels(routes: &[&str]) -> Vec<String> {
        let mut next = 0;
        plan(routes.iter().map(|r| window(r)).collect(), || {
            next += 1;
            format!("w-{next}")
        })
        .into_iter()
        .map(|p| p.label)
        .collect()
    }

    #[test]
    fn the_first_window_is_main_and_the_others_get_fresh_panel_ids() {
        assert_eq!(
            labels(&["sessions/a", "sessions/new", "sessions/b"]),
            ["main", "w-1", "w-2"]
        );
    }

    #[test]
    fn the_settings_window_gets_its_own_label_back_and_main_goes_to_the_next_window() {
        assert_eq!(
            labels(&["settings/model", "sessions/a"]),
            ["settings", "main"]
        );
        assert_eq!(labels(&["sessions/a", "settings"]), ["main", "settings"]);
        assert_eq!(
            labels(&["sessions/a", "sessions/b", "settings?workingDir=%2Fp"]),
            ["main", "w-1", "settings"]
        );
        // Only the settings route counts as the settings, not a name that starts the same.
        assert_eq!(labels(&["settingsx", "sessions/a"]), ["main", "w-1"]);
    }

    #[test]
    fn a_second_window_on_the_settings_is_an_ordinary_window() {
        // Two settings windows cannot both be labelled `settings` (a label is unique).
        assert_eq!(
            labels(&["settings", "settings/model", "sessions/a"]),
            ["settings", "main", "w-1"]
        );
    }

    #[test]
    fn nothing_to_restore_plans_nothing() {
        assert!(plan(Vec::new(), || unreachable!()).is_empty());
    }
}
