//! Which windows were open: what the app reads from Tauri for `desktop-state.json`, and the windows
//! it opens from it.
//!
//! The rules live in `ai_bridge_core::desktop_state` (the file, the allowlist of pages, the merge and
//! the closing rule, the debounce, the monitor fit). This module only
//!
//! * reads the facts of a window: its URL (path and query, which follows the page's
//!   `history.pushState`), its outer position, inner size and maximized flag, and the monitors;
//! * tells the [`WindowTracker`] when a window moves, resizes, gains or loses focus (it reads the
//!   windows itself, through [`all_facts`], when its timer fires: the moment of the event is the
//!   wrong one, see `desktop_state::tracker`), and asks for the closing rule when one is closed
//!   ([`on_window_event`]);
//! * opens the windows a restore plan names ([`restore`]); on the start an update's installer made
//!   ([`Loaded::after_update`]) the windows that were minimized are minimized again once they show.

use crate::windows;
use ai_bridge_core::desktop_state::{
    self, Geometry, Loaded, MonitorArea, WindowFacts, WindowTracker,
};
use tauri::{AppHandle, Manager, Url, WebviewWindow, Window, WindowEvent};

/// The page a URL shows, as a route: path and query, with no leading slash.
pub fn route_of(url: &Url) -> String {
    let mut route = url.path().trim_start_matches('/').to_owned();
    if let Some(query) = url.query() {
        route.push('?');
        route.push_str(query);
    }
    route
}

/// What one window is showing and where it is. `None` when nothing can be said yet: the page has
/// not loaded (`about:blank`), or Tauri could not answer.
pub fn facts_of(window: &WebviewWindow) -> Option<WindowFacts> {
    let url = window.url().ok()?;
    if url.scheme() == "about" {
        return None;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let minimized = window.is_minimized().unwrap_or(false);
    // A minimized window reports a place that is on no monitor.
    let geometry = if minimized {
        None
    } else {
        let position = window.outer_position().ok()?;
        let size = window.inner_size().ok()?;
        (size.width > 0 && size.height > 0).then_some(Geometry {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        })
    };
    Some(WindowFacts {
        route: route_of(&url),
        geometry,
        maximized,
        minimized,
    })
}

/// The facts of every window that is open, with their labels.
pub fn all_facts(app: &AppHandle) -> Vec<(String, WindowFacts)> {
    let mut facts: Vec<_> = app
        .webview_windows()
        .into_iter()
        // A preview shows someone else's page and is never brought back, nor are the dictation window,
        // the voice control bar and its card.
        .filter(|(label, _)| {
            !crate::preview::is_preview_label(label)
                && !crate::system_dictation::is_dictation_label(label)
                && !crate::voice_control::is_bar_label(label)
                && !crate::voice_card::is_card_label(label)
        })
        .filter_map(|(label, window)| {
            let facts = facts_of(&window)?;
            tracing::debug!(
                window = %label,
                route = %facts.route,
                maximized = facts.maximized,
                geometry = ?facts.geometry,
                "window facts"
            );
            Some((label, facts))
        })
        .collect();
    // The windows come from a map; a stable order keeps the list the file holds stable too.
    facts.sort_by(|a, b| a.0.cmp(&b.0));
    facts
}

/// The monitors that exist now and the primary one, in physical pixels. Each is its work area (the
/// screen without the taskbar), because that is where a window can lie: a restored window is fitted
/// to it. A platform that reports no work area gets the whole screen.
pub fn monitors(app: &AppHandle) -> (Vec<MonitorArea>, Option<MonitorArea>) {
    let area = |monitor: &tauri::window::Monitor| {
        let work = monitor.work_area();
        if work.size.width > 0 && work.size.height > 0 {
            MonitorArea {
                x: work.position.x,
                y: work.position.y,
                width: work.size.width,
                height: work.size.height,
                scale: monitor.scale_factor(),
            }
        } else {
            MonitorArea {
                x: monitor.position().x,
                y: monitor.position().y,
                width: monitor.size().width,
                height: monitor.size().height,
                scale: monitor.scale_factor(),
            }
        }
    };
    let all = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(area)
        .collect();
    let primary = app.primary_monitor().ok().flatten().map(|m| area(&m));
    (all, primary)
}

/// Open the windows that `loaded` names, each on its page and where it was, and list them with the
/// tracker. Returns how many opened; none means the caller opens the usual main window.
///
/// After an update's install the windows come back as they were, the minimized ones minimized: the
/// person may have been away, and the update should not put windows in front of them that they had
/// put away. A start of Windows' own minimizes them all. Any other start shows every window, because
/// the person opened the app to see it.
pub fn restore(app: &AppHandle, tracker: &WindowTracker, loaded: Loaded) -> usize {
    let after_update = loaded.after_update;
    let quiet = crate::start_with_system::is_quiet();
    let planned = desktop_state::plan(loaded.windows, windows::new_panel_id);
    // Listed before the first opens: an event of an early window must not leave the others out of
    // the file.
    for window in &planned {
        tracker.seed(&window.label, window.window.clone());
    }
    let (monitors, primary) = monitors(app);
    let mut opened = 0;
    for planned in planned {
        if quiet || after_update && planned.window.minimized {
            windows::minimize_when_shown(&planned.label);
        }
        match windows::open_restored(
            app,
            &planned.label,
            &planned.window.route,
            planned.window.geometry,
            &monitors,
            primary,
            planned.window.maximized,
        ) {
            Ok(_) => opened += 1,
            Err(error) => {
                tracing::warn!(
                    window = %planned.label,
                    route = %planned.window.route,
                    %error,
                    "a saved window could not be opened"
                );
                tracker.forget(&planned.label);
            }
        }
    }
    tracing::info!(opened, "saved windows restored");
    opened
}

/// The window events the file cares about.
///
/// * `Moved`, `Resized` and `Focused` only tell the tracker that something happened: it reads every
///   window and writes the list shortly after the last of them.
/// * `CloseRequested` first reads every window (the pages may have moved on since the last event),
///   then applies the closing rule and writes at once. `Destroyed` is not used: a window that goes
///   because the app quits must stay in the file.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if crate::preview::is_preview_label(window.label())
        || crate::system_dictation::is_dictation_label(window.label())
        || crate::voice_control::is_bar_label(window.label())
        || crate::voice_card::is_card_label(window.label())
    {
        return;
    }
    let app = window.app_handle();
    let Some(tracker) = app.try_state::<WindowTracker>() else {
        return;
    };
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::Focused(_) => {
            tracker.touch();
        }
        WindowEvent::CloseRequested { .. } => {
            tracing::debug!(window = window.label(), "window close requested");
            tracker.observe_all(all_facts(app));
            // Written before the window goes, so that the last one is on disk when the process ends.
            tauri::async_runtime::block_on(tracker.closing(window.label()));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(text: &str) -> String {
        route_of(&Url::parse(text).unwrap())
    }

    #[test]
    fn a_route_is_the_path_and_the_query_without_the_leading_slash() {
        assert_eq!(route("http://tauri.localhost/sessions/new"), "sessions/new");
        assert_eq!(
            route("tauri://localhost/sessions/abc-123?workingDir=C%3A%5Cwork&workspace=w1"),
            "sessions/abc-123?workingDir=C%3A%5Cwork&workspace=w1"
        );
        assert_eq!(
            route("http://localhost:5173/settings/model"),
            "settings/model"
        );
        // The project selector has no route of its own: the core does not restore it.
        assert_eq!(route("http://tauri.localhost/"), "");
        // No fragment: it is not part of the page.
        assert_eq!(
            route("http://tauri.localhost/sessions/new#top"),
            "sessions/new"
        );
    }

    /// The facts of a window that a page has produced come back through the core's allowlist
    /// as the same route (the contract between the two halves).
    #[test]
    fn the_routes_the_app_builds_are_routes_the_core_restores() {
        for path in [
            windows::new_session_path(Some("C:\\work\\my app (v2)")),
            windows::session_path("0b1c2d3e-0000-4000-8000-123456789abc", Some("/home/me/p")),
            windows::settings_path(Some("/settings/model"), Some("/p")),
        ] {
            let url = Url::parse("http://tauri.localhost/")
                .unwrap()
                .join(&path)
                .unwrap();
            let route = route_of(&url);
            assert_eq!(
                desktop_state::restorable_route(&route).as_deref(),
                Some(route.as_str()),
                "{path}"
            );
        }
        // A page of no project is the project selector in the end (the page sends it there), so
        // it does not come back.
        for path in [
            windows::new_session_path(None),
            windows::settings_path(None, None),
        ] {
            let url = Url::parse("http://tauri.localhost/")
                .unwrap()
                .join(&path)
                .unwrap();
            assert_eq!(
                desktop_state::restorable_route(&route_of(&url)),
                None,
                "{path}"
            );
        }
        // A review window is built by the same functions and is not restored.
        let diff = windows::diff_path("toolu_01X", Some("/p"));
        let url = Url::parse("http://tauri.localhost/")
            .unwrap()
            .join(&diff)
            .unwrap();
        assert_eq!(desktop_state::restorable_route(&route_of(&url)), None);
    }
}
