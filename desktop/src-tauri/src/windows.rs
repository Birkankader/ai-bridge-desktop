//! Windows: where the UI lives, how new ones are opened and what they may navigate to.
//!
//! A window is one former WebSocket connection; its label plays the role of `panelId`. The pages are
//! the webview's own routes, opened at the full path with their query: `/sessions/new?workingDir=...`,
//! `/sessions/<id>?workingDir=...`, `/diff/<id>?workingDir=...`. Tauri's asset resolver falls back to
//! `index.html` for a path that is not a file, so a deep link loads the single-page app and React
//! Router takes it from there.

use crate::opener;
use ai_bridge_core::desktop_state::{self, Defaults, Geometry, MonitorArea, Placement};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

/// The product title; a window with no name of its own shows this.
pub const DEFAULT_TITLE: &str = "AI Bridge";
/// The window that exists from startup (`desktop_state` names it, since a restore hands it out).
pub const MAIN_LABEL: &str = desktop_state::MAIN_LABEL;

const SIZE: (f64, f64) = (1280.0, 820.0);
const MIN_SIZE: (f64, f64) = (900.0, 600.0);
const DIFF_SIZE: (f64, f64) = (1100.0, 760.0);
const SETTINGS_LABEL: &str = desktop_state::SETTINGS_LABEL;

/// The sizes the monitor fit of a restored window falls back on and clamps to. The frame is not
/// known until a window exists (`open_restored` measures it).
pub const DEFAULTS: Defaults = Defaults {
    size: SIZE,
    min_size: MIN_SIZE,
    frame: (0, 0),
};

/// Percent-encode one URL component (a path segment or a query value): everything except the RFC
/// 3986 unreserved characters.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// `path` plus `?workingDir=...` when there is a project.
pub fn with_working_dir(path: &str, working_dir: Option<&str>) -> String {
    match working_dir.filter(|d| !d.is_empty()) {
        Some(dir) => format!("{path}?workingDir={}", encode_component(dir)),
        None => path.to_owned(),
    }
}

pub fn new_session_path(working_dir: Option<&str>) -> String {
    with_working_dir("sessions/new", working_dir)
}

pub fn session_path(session_id: &str, working_dir: Option<&str>) -> String {
    with_working_dir(
        &format!("sessions/{}", encode_component(session_id)),
        working_dir,
    )
}

pub fn diff_path(tool_use_id: &str, working_dir: Option<&str>) -> String {
    with_working_dir(
        &format!("diff/{}", encode_component(tool_use_id)),
        working_dir,
    )
}

/// A settings page: `path` is the route the webview asked for (`/settings/model`), else the landing page.
pub fn settings_path(path: Option<&str>, working_dir: Option<&str>) -> String {
    let route = path
        .map(|p| p.trim_start_matches('/'))
        .filter(|p| p.starts_with("settings"))
        .unwrap_or("settings");
    // The route may carry a query of its own (`/settings/model?x=1`): keep it, add the project.
    match route.split_once('?') {
        Some((route, query)) => {
            let mut full = format!("{route}?{query}");
            if let Some(dir) = working_dir.filter(|d| !d.is_empty()) {
                full.push_str(&format!("&workingDir={}", encode_component(dir)));
            }
            full
        }
        None => with_working_dir(route, working_dir),
    }
}

/// A window label: Tauri allows alphanumerics and `-`, `/`, `:`, `_`.
pub fn sanitize_label(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn diff_label(tool_use_id: &str) -> String {
    format!("diff-{}", sanitize_label(tool_use_id))
}

/// A fresh label, which becomes the new window's `panelId`.
pub fn new_panel_id() -> String {
    format!("w-{}", uuid::Uuid::new_v4().simple())
}

/// Whether `url` belongs to the app: the bundled UI (`tauri://localhost`, `http(s)://tauri.localhost`),
/// the dev server while `tauri dev` runs, or an empty page.
pub fn is_app_url(url: &Url, dev_url: Option<&Url>) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" if url.host_str() == Some("tauri.localhost") => true,
        "about" => url.as_str() == "about:blank",
        _ => dev_url.is_some_and(|dev| {
            url.scheme() == dev.scheme()
                && url.host_str() == dev.host_str()
                && url.port_or_known_default() == dev.port_or_known_default()
        }),
    }
}

fn dev_url(app: &AppHandle) -> Option<Url> {
    if tauri::is_dev() {
        app.config().build.dev_url.clone()
    } else {
        None
    }
}

/// The native title for a page whose `document.title` is `document_title`.
///
/// The page names its window by setting `document.title` (a chat is named after its conversation,
/// the settings and a review after their page). WebView2 does not copy that to the native window,
/// so every window would read "AI Bridge" in the taskbar and Alt+Tab; the title hook of
/// [`page_builder`] sets it. A page with no title (the boot page's is blank on purpose) is the
/// product title, and so is the address a browser engine shows for a page with none (`host/path`),
/// compared with `url`.
pub fn native_title(document_title: &str, url: Option<&Url>) -> String {
    let title = document_title.trim();
    let address_default = url.is_some_and(|url| {
        let host = url.host_str().unwrap_or_default();
        let host = match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        };
        let mut address = format!("{host}{}", url.path());
        if let Some(query) = url.query() {
            address.push('?');
            address.push_str(query);
        }
        title == url.as_str() || title == address || title == address.trim_end_matches('/')
    });
    if title.is_empty() || address_default {
        DEFAULT_TITLE.to_owned()
    } else {
        title.to_owned()
    }
}

/// Every window follows the page's title (see [`native_title`]).
fn follow_document_title(window: WebviewWindow, document_title: String) {
    let title = native_title(&document_title, window.url().ok().as_ref());
    if let Err(error) = window.set_title(&title) {
        tracing::debug!(%error, "the window title was not set");
    }
}

/// Navigation guard: the window stays on the app. A web link goes to the OS browser instead, and
/// anything else (a `file:` path, a custom scheme) goes nowhere.
pub(crate) fn navigation_guard(app: &AppHandle) -> impl Fn(&Url) -> bool + Send + 'static {
    let dev = dev_url(app);
    move |url| {
        if is_app_url(url, dev.as_ref()) {
            return true;
        }
        tracing::warn!(
            scheme = url.scheme(),
            host = url.host_str().unwrap_or(""),
            "blocked navigation away from the app"
        );
        if let Err(error) = opener::open_in_os_browser(url.as_str()) {
            tracing::debug!(%error, "navigation target not opened externally");
        }
        false
    }
}

/// `window.open` and `target=_blank` never create a window of their own (it would have no IPC): a
/// web link opens in the OS browser, everything else is dropped.
pub(crate) fn new_window_guard(
    url: Url,
    _features: tauri::webview::NewWindowFeatures,
) -> NewWindowResponse<tauri::Wry> {
    if let Err(error) = opener::open_in_os_browser(url.as_str()) {
        tracing::debug!(%error, "new-window target not opened externally");
    }
    NewWindowResponse::Deny
}

/// The `main` window from its `tauri.conf.json` entry (it is `create: false` there, so it can get
/// the guards, which a config-created window cannot).
pub fn open_main(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
        .cloned()
        .ok_or_else(|| tauri::Error::WindowNotFound)?;
    let builder = WebviewWindowBuilder::from_config(app, &config)?
        .decorations(decorations())
        .shadow(true)
        .visible(false)
        .on_navigation(navigation_guard(app))
        .on_new_window(new_window_guard)
        .on_document_title_changed(follow_document_title);
    let window = page_drops(builder).build()?;
    opened(&window);
    Ok(window)
}

/// Whether the OS draws a title bar. On Windows the app header is the title bar
/// (its empty space drags, and it carries minimize/maximize/close); Linux and
/// macOS keep their own decorations, so the app draws no controls there.
fn decorations() -> bool {
    !cfg!(windows)
}

/// What every window gets once it is built: a watch on its web view process (a page whose process
/// ended is loaded again, see `hang_watch`), the guard that keeps tao's keyboard handling from
/// stopping the window thread (`key_reentry`), the files its page hands over after a drop on
/// Windows (`native_drop`), the microphone of its own page (`microphone`) and the
/// fallback that shows it.
fn opened(window: &WebviewWindow) {
    crate::hang_watch::watch_webview(window);
    crate::key_reentry::guard(window);
    crate::native_drop::take_page_drops(window);
    crate::microphone::allow_for_app_page(window);
    crate::badge::apply(window);
    show_if_the_page_never_does(window);
}

/// A window is opened hidden and shown when its page reports `WINDOW_READY`, so a
/// start (or a restore) never flashes white before the first paint. If the page
/// never gets that far, show it anyway: a window nobody can see is worse than one
/// that paints late.
fn show_if_the_page_never_does(window: &WebviewWindow) {
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        if window.is_visible().is_ok_and(|visible| !visible) {
            if let Err(error) = show(&window) {
                tracing::debug!(%error, "a window that never reported ready was not shown");
            }
        }
    });
}

/// The windows that show minimized: the ones that were minimized when an update was installed
/// (`window_state::restore`). Each label is taken out the first time its window shows.
static MINIMIZE_WHEN_SHOWN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The window `label` is to be minimized again once it shows (see [`show`]).
pub fn minimize_when_shown(label: &str) {
    MINIMIZE_WHEN_SHOWN
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashSet::new)
        .insert(label.to_owned());
}

/// Show a window that was opened hidden: when its page reports ready, or when it never does. A
/// window that was minimized before an update's install is shown and minimized at once, so it is
/// in the taskbar again and not in front of the person. (It is shown first because a hidden window
/// that is only minimized would be visible to Windows and hidden to Tauri.)
pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()?;
    let minimize = MINIMIZE_WHEN_SHOWN
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_mut()
        .is_some_and(|labels| labels.remove(window.label()));
    if minimize {
        if let Err(error) = window.minimize() {
            tracing::debug!(%error, "a window that was minimized before the update was not minimized");
        }
    }
    Ok(())
}

/// How long the page gets to report its first paint before the window is shown anyway.
const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(5);

/// On Windows a window is built without Tauri's drop handling: it cannot take a drop from today's
/// WebView2, and with it on WebView2 refuses every drop. The page takes the drop and hands its files
/// over (`native_drop`). Linux and macOS keep Tauri's handling.
fn page_drops(
    builder: WebviewWindowBuilder<'_, tauri::Wry, AppHandle>,
) -> WebviewWindowBuilder<'_, tauri::Wry, AppHandle> {
    if cfg!(windows) {
        builder.disable_drag_drop_handler()
    } else {
        builder
    }
}

fn page_builder<'a>(
    app: &'a AppHandle,
    label: &str,
    path: &str,
    title: &str,
    size: (f64, f64),
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(path.into()))
        .title(title)
        .inner_size(size.0, size.1)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .decorations(decorations())
        .shadow(true)
        // Kept: a frameless window still has to be resized from its edges.
        .resizable(true)
        .visible(false)
        .on_navigation(navigation_guard(app))
        .on_new_window(new_window_guard)
        .on_document_title_changed(follow_document_title);
    page_drops(builder)
}

/// Open a window on one of the app's pages (`path` as built by the `*_path` functions).
pub fn open_page(
    app: &AppHandle,
    label: &str,
    path: &str,
    title: &str,
    size: (f64, f64),
) -> tauri::Result<WebviewWindow> {
    let window = page_builder(app, label, path, title, size).build()?;
    opened(&window);
    Ok(window)
}

/// Open a window that was open when the app last quit: on its page (`route`, which the core has
/// already checked against the allowlist), where `placement` says, maximized when it was.
///
/// A window that has a place is built hidden, put there in physical pixels (position first, so a
/// monitor with another scale has taken it before the size is set) and shown, so that it never
/// flashes at the default place first. The window is still `WebviewUrl::App` with the navigation
/// guard, like every other page.
pub fn open_restored(
    app: &AppHandle,
    label: &str,
    route: &str,
    saved: Option<Geometry>,
    monitors: &[MonitorArea],
    primary: Option<MonitorArea>,
    maximized: bool,
) -> tauri::Result<WebviewWindow> {
    let builder = page_builder(app, label, route, DEFAULT_TITLE, SIZE);
    if saved.is_none() && !maximized {
        let window = builder.build()?;
        opened(&window);
        return Ok(window);
    }
    let window = builder.build()?;
    // The frame of a window (its title bar and borders) is known only once one exists, and the fit
    // of the saved place needs it: the page is cut to the work area, the window around it must
    // lie on it too.
    let defaults = Defaults {
        frame: frame_of(&window),
        ..DEFAULTS
    };
    let geometry = match desktop_state::place(saved, monitors, primary, defaults) {
        Placement::Saved(g) | Placement::Centered(g) => Some(g),
        Placement::Default => None,
    };
    // Best effort: a window that cannot be placed is still a window the user can move.
    if let Some(g) = geometry {
        if let Err(error) = window.set_position(PhysicalPosition::new(g.x, g.y)) {
            tracing::debug!(%error, "a restored window was not moved");
        }
        if let Err(error) = window.set_size(PhysicalSize::new(g.width, g.height)) {
            tracing::debug!(%error, "a restored window was not resized");
        }
    }
    if maximized {
        if let Err(error) = window.maximize() {
            tracing::debug!(%error, "a restored window was not maximized");
        }
    }
    opened(&window);
    Ok(window)
}

/// What a window's outer size has beyond its inner size (the title bar and the borders), in physical
/// pixels; `(0, 0)` when either cannot be read.
fn frame_of(window: &WebviewWindow) -> (u32, u32) {
    match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        ),
        _ => (0, 0),
    }
}

pub fn open_new_session_window(
    app: &AppHandle,
    working_dir: Option<&str>,
) -> tauri::Result<WebviewWindow> {
    open_page(
        app,
        &new_panel_id(),
        &new_session_path(working_dir),
        DEFAULT_TITLE,
        SIZE,
    )
}

pub fn open_session_window(
    app: &AppHandle,
    session_id: &str,
    working_dir: Option<&str>,
) -> tauri::Result<WebviewWindow> {
    open_page(
        app,
        &new_panel_id(),
        &session_path(session_id, working_dir),
        DEFAULT_TITLE,
        SIZE,
    )
}

/// The window already showing the session `session_id`, if any.
pub fn find_session_window(app: &AppHandle, session_id: &str) -> Option<WebviewWindow> {
    let wanted = format!("/sessions/{}", encode_component(session_id));
    app.webview_windows().into_values().find(|window| {
        // A preview's page can have any path at all.
        !crate::preview::is_preview_label(window.label())
            && window.url().is_ok_and(|url| {
                url.path() == wanted || url.path() == format!("/sessions/{session_id}")
            })
    })
}

pub fn open_diff_window(
    app: &AppHandle,
    tool_use_id: &str,
    working_dir: Option<&str>,
) -> tauri::Result<WebviewWindow> {
    open_page(
        app,
        &diff_label(tool_use_id),
        &diff_path(tool_use_id, working_dir),
        DEFAULT_TITLE,
        DIFF_SIZE,
    )
}

/// Show the settings in their own window, reusing it when it is already open.
pub fn open_settings_window(
    app: &AppHandle,
    path: Option<&str>,
    working_dir: Option<&str>,
) -> tauri::Result<WebviewWindow> {
    let page = settings_path(path, working_dir);
    if let Some(existing) = app.get_webview_window(SETTINGS_LABEL) {
        if let Ok(mut url) = existing.url() {
            // Same origin, new page: navigate rather than open a second window.
            if let Ok(target) = url.join(&format!("/{page}")) {
                url = target;
                existing.navigate(url)?;
            }
        }
        focus(&existing);
        return Ok(existing);
    }
    open_page(app, SETTINGS_LABEL, &page, DEFAULT_TITLE, SIZE)
}

/// Bring a window to the front, whatever state it was in.
pub fn focus(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// The last maximize state pushed for each window, so a resize burst (which a
/// maximize drag produces) sends one message rather than one per pixel.
#[derive(Default)]
pub struct LastMaximized(std::sync::Mutex<std::collections::HashMap<String, bool>>);

/// Tell a window that its maximize state may have changed (a resize, or it came
/// forward). Only a real change is pushed.
pub fn push_maximize_change(window: &tauri::Window, last: &LastMaximized) {
    let Ok(maximized) = window.is_maximized() else {
        return;
    };
    let label = window.label().to_owned();
    {
        let mut states = last.0.lock().unwrap_or_else(|p| p.into_inner());
        if states.insert(label.clone(), maximized) == Some(maximized) {
            return;
        }
    }
    let Some(services) = window
        .app_handle()
        .try_state::<Arc<ai_bridge_core::Services>>()
    else {
        return;
    };
    ai_bridge_core::window_chrome::push_window_state(services.sink.as_ref(), &label, maximized);
}

/// A window is gone: forget its state, so a reused label starts clean.
pub fn forget_maximize(label: &str, last: &LastMaximized) {
    let _ = last
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(label);
}

/// A second launch: show the main window (or any window that is left).
pub fn focus_any(app: &AppHandle) {
    let window = app
        .get_webview_window(MAIN_LABEL)
        .or_else(|| crate::preview::app_windows(app).into_iter().next());
    if let Some(window) = window {
        focus(&window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn components_are_percent_encoded_except_unreserved_characters() {
        assert_eq!(encode_component("abc-._~XYZ019"), "abc-._~XYZ019");
        assert_eq!(
            encode_component("C:\\Users\\me\\my app"),
            "C%3A%5CUsers%5Cme%5Cmy%20app"
        );
        assert_eq!(encode_component("/a/b?c=d&e"), "%2Fa%2Fb%3Fc%3Dd%26e");
        assert_eq!(encode_component("é"), "%C3%A9");
    }

    #[test]
    fn pages_are_the_webview_routes_with_their_query() {
        assert_eq!(new_session_path(None), "sessions/new");
        assert_eq!(new_session_path(Some("")), "sessions/new");
        assert_eq!(
            new_session_path(Some("C:\\work\\app")),
            "sessions/new?workingDir=C%3A%5Cwork%5Capp"
        );
        assert_eq!(
            session_path("abc-123", Some("/p")),
            "sessions/abc-123?workingDir=%2Fp"
        );
        assert_eq!(
            diff_path("toolu_01X", Some("/p q")),
            "diff/toolu_01X?workingDir=%2Fp%20q"
        );
        assert_eq!(diff_path("toolu_01X", None), "diff/toolu_01X");
    }

    #[test]
    fn a_page_path_survives_the_trip_through_url_join_the_way_tauri_builds_it() {
        // Tauri resolves WebviewUrl::App(path) with `Url::join`.
        let base = url("http://tauri.localhost/");
        let joined = base
            .join(&new_session_path(Some("C:\\work\\my app&co")))
            .unwrap();
        assert_eq!(joined.path(), "/sessions/new");
        let pairs: Vec<_> = joined.query_pairs().collect();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, "workingDir");
        assert_eq!(pairs[0].1, "C:\\work\\my app&co");
        let diff = base.join(&diff_path("toolu_1", Some("/p"))).unwrap();
        assert_eq!(diff.path(), "/diff/toolu_1");
    }

    #[test]
    fn settings_land_on_the_requested_page_or_the_landing_page() {
        assert_eq!(settings_path(None, None), "settings");
        assert_eq!(
            settings_path(Some("/settings/model"), None),
            "settings/model"
        );
        assert_eq!(
            settings_path(Some("/settings/claude-code"), Some("/p")),
            "settings/claude-code?workingDir=%2Fp"
        );
        assert_eq!(
            settings_path(Some("/settings/model?row=cliPath"), Some("/p")),
            "settings/model?row=cliPath&workingDir=%2Fp"
        );
        // Only settings routes are honoured.
        assert_eq!(settings_path(Some("/sessions/new"), None), "settings");
    }

    #[test]
    fn a_window_takes_the_title_of_its_page() {
        let chat = url("http://tauri.localhost/sessions/abc?workingDir=%2Fp");
        assert_eq!(native_title("Fix the build", Some(&chat)), "Fix the build");
        assert_eq!(
            native_title(
                "  Fix the build 
",
                Some(&chat)
            ),
            "Fix the build"
        );
        assert_eq!(native_title("Settings", None), "Settings");
        assert_eq!(native_title("AI Bridge", Some(&chat)), "AI Bridge");
    }

    #[test]
    fn a_page_with_no_title_is_the_product_title_not_a_blank_or_an_address() {
        let chat = url("http://tauri.localhost/sessions/abc?workingDir=%2Fp");
        for title in [
            "",
            "   ",
            // What a browser engine shows for a page without a title: its address.
            "tauri.localhost/sessions/abc?workingDir=%2Fp",
            "http://tauri.localhost/sessions/abc?workingDir=%2Fp",
        ] {
            assert_eq!(native_title(title, Some(&chat)), DEFAULT_TITLE, "{title:?}");
        }
        // Only the exact address counts: a real title that merely starts like one stays.
        assert_eq!(
            native_title("tauri.localhost/sessions/abc", Some(&chat)),
            "tauri.localhost/sessions/abc"
        );
        let root = url("http://tauri.localhost/");
        assert_eq!(native_title("tauri.localhost/", Some(&root)), DEFAULT_TITLE);
        assert_eq!(native_title("tauri.localhost", Some(&root)), DEFAULT_TITLE);
        let dev = url("http://localhost:5173/sessions/new");
        assert_eq!(
            native_title("localhost:5173/sessions/new", Some(&dev)),
            DEFAULT_TITLE
        );
    }

    /// WebView2 does not copy `document.title` to the native window, so a window whose builder has no
    /// title hook reads "AI Bridge" for ever (the taskbar and Alt+Tab cannot tell the chats apart).
    /// Every builder in this file must have the hook.
    #[test]
    fn every_window_builder_follows_the_document_title() {
        let source = include_str!("windows.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let builders = production.matches("WebviewWindowBuilder::new(").count()
            + production
                .matches("WebviewWindowBuilder::from_config(")
                .count();
        let hooks = production
            .matches(".on_document_title_changed(follow_document_title)")
            .count();
        assert_eq!(builders, 2, "a new window builder needs the title hook too");
        assert_eq!(hooks, builders);
    }

    /// With Tauri's drop handling on, today's WebView2 refuses every file dropped on a Windows
    /// window (`native_drop`). Every builder in this file must go through `page_drops`.
    #[test]
    fn every_window_builder_lets_the_page_take_drops() {
        let source = include_str!("windows.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let builders = production.matches("WebviewWindowBuilder::new(").count()
            + production
                .matches("WebviewWindowBuilder::from_config(")
                .count();
        assert_eq!(production.matches("page_drops(builder)").count(), builders);
    }

    /// A window whose web view process ends shows its last picture and answers nothing, unless the
    /// page is loaded again; `opened` registers that. Every window built in this file must go through it.
    #[test]
    fn every_built_window_is_watched() {
        let source = include_str!("windows.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let built = production.matches(".build()?").count();
        let watched = production.matches("opened(&window);").count();
        assert_eq!(built, 4, "a new window build needs `opened` too");
        assert_eq!(watched, built);
    }

    #[test]
    fn labels_are_valid_tauri_labels() {
        assert_eq!(sanitize_label("toolu_01AbC-9"), "toolu_01AbC-9");
        assert_eq!(sanitize_label("a b/c.d"), "a_b_c_d");
        assert_eq!(diff_label("toolu_1"), "diff-toolu_1");
        let a = new_panel_id();
        let b = new_panel_id();
        assert_ne!(a, b);
        assert!(a.starts_with("w-") && a.len() == 34, "{a}");
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }

    /// One title bar: on Windows the app header is the title bar, so every window
    /// builder must start undecorated (and hidden, so no white frame flashes before
    /// the page's first paint). Linux and macOS keep the OS frame.
    #[test]
    fn windows_draw_their_own_title_bar_on_windows_only() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        // The config's window starts the app, and `open_main` builds it.
        assert_eq!(config["app"]["windows"][0]["decorations"], false);
        assert_eq!(decorations(), !cfg!(windows));
        let source = include_str!("windows.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert_eq!(production.matches(".decorations(decorations())").count(), 2);
        assert_eq!(production.matches(".visible(false)").count(), 2);
        assert!(production.contains(".shadow(true)") && production.contains(".resizable(true)"));
    }

    #[test]
    fn the_bundled_ui_is_the_app_and_the_web_is_not() {
        assert!(is_app_url(
            &url("tauri://localhost/sessions/new?workingDir=x"),
            None
        ));
        assert!(is_app_url(&url("http://tauri.localhost/"), None));
        assert!(is_app_url(&url("https://tauri.localhost/diff/1"), None));
        assert!(is_app_url(&url("about:blank"), None));
        for outside in [
            "https://example.com/",
            "http://localhost:5173/",
            "https://tauri.localhost.evil.com/",
            "http://evil.com/tauri.localhost",
            "file:///C:/Windows/win.ini",
            "tauri://evil/",
            "javascript:alert(1)",
            "about:srcdoc",
            "data:text/html,hi",
        ] {
            assert!(!is_app_url(&url(outside), None), "{outside}");
        }
    }

    #[test]
    fn the_dev_server_is_the_app_only_while_it_is_the_dev_url() {
        let dev = url("http://localhost:5173");
        assert!(is_app_url(
            &url("http://localhost:5173/sessions/new"),
            Some(&dev)
        ));
        assert!(!is_app_url(&url("http://localhost:5174/"), Some(&dev)));
        assert!(!is_app_url(&url("http://127.0.0.1:5173/"), Some(&dev)));
        assert!(!is_app_url(&url("https://localhost:5173/"), Some(&dev)));
    }
}
