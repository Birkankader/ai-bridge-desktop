//! The `Host` trait: the only way the core reaches the desktop environment.
//!
//! This is the Bridge of CLAUDE.md ("The Bridge Is the Only Two-Way Path Between Environment and
//! Backend"), ported from `backend/src/bridge/bridge-interface.ts`. The core never touches the
//! windowing system, the OS opener or a dialog directly; it asks the host. `DesktopHost` in the
//! app crate implements it for Tauri, and [`crate::testing::RecordingHost`] implements it for tests.
//!
//! Every capability declared here must be achieved by every implementation. The
//! IDE-shaped ones ([`Host::refresh_files`], [`Host::notify_review_base_changed`],
//! [`Host::redraw_review`]) genuinely do nothing on desktop: there are no editor
//! buffers and no host-drawn review, so nobody loses anything. The window methods
//! default to "this host has no windows", which is true of the hosts of tests and
//! never of `DesktopHost` (its own test pins that every one is overridden). The
//! update methods default to "not configured": that is the answer of a host
//! without an updater, and it is the one thing they may not do differently.
//!
//! Methods that are not implemented yet return [`HostError::NotImplemented`] with a message that
//! names the capability and the milestone that fills it in.

use async_trait::async_trait;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

/// Browsers for which the Windows desktop ships a tab bridge.
#[derive(Debug, Copy, Clone, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BridgeBrowser {
    Chrome,
    Edge,
}

#[derive(Debug, Default)]
pub struct BrowserBridgeSetup {
    pub folder: Option<PathBuf>,
    pub browsers: Vec<BridgeBrowser>,
}

/// Why a host operation did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HostError {
    /// The capability exists in the contract but this build does not provide it yet.
    #[error("{capability} is not implemented yet ({milestone})")]
    NotImplemented {
        capability: &'static str,
        milestone: &'static str,
    },
    /// The request was refused (for example a URL scheme the host will not open).
    #[error("{0}")]
    Rejected(String),
    /// The operating system or the window toolkit reported a failure.
    #[error("{0}")]
    Failed(String),
}

impl HostError {
    pub fn not_implemented(capability: &'static str, milestone: &'static str) -> Self {
        Self::NotImplemented {
            capability,
            milestone,
        }
    }
}

pub type HostResult<T> = Result<T, HostError>;

/// What `pick_files` may choose (`PICK_FILES` payload `mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickMode {
    Files,
    Folders,
    Both,
}

impl PickMode {
    /// `files` | `folders` | `both`; anything else is `files`, as in `pickFilesHandler`.
    pub fn parse(text: &str) -> Self {
        match text {
            "folders" => Self::Folders,
            "both" => Self::Both,
            _ => Self::Files,
        }
    }
}

/// Why a review can no longer simply be approved (`notifyReviewBaseChanged` in the Bridge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewBaseChange {
    /// The file merely moved, so a refresh restates the proposal.
    Changed,
    /// The file is gone; there is nothing to apply the edit to.
    Unreadable,
    /// The file is fine, but the edit no longer fits it.
    NoLongerApplies,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewBaseNotice {
    pub tool_use_id: String,
    pub file_path: String,
    pub reason: ReviewBaseChange,
    /// Whether the disk change lands under something the reviewer kept.
    pub overlaps_accepted: bool,
    /// True when an approval was refused, false when a save was merely noticed.
    pub blocked_approval: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRedraw {
    pub tool_use_id: String,
    pub file_path: String,
    pub old_content: String,
    pub new_content: String,
}

/// Keeps a file watch alive; dropping it stops the watch.
pub struct WatchHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl WatchHandle {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }

    /// A handle that watches nothing (best-effort watches that could not start).
    pub fn inert() -> Self {
        Self { stop: None }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl std::fmt::Debug for WatchHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchHandle")
            .field("active", &self.stop.is_some())
            .finish()
    }
}

/// Called (from any thread) when a watched file's content moved.
pub type FileChanged = Arc<dyn Fn() + Send + Sync>;

/// Where the `aib` command stands on this machine (`GET_AIB_COMMAND`): AI Bridge's built-in agent
/// from a console, the helper's `run` under a short name.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AibCommand {
    /// This install has the command: the installer's `bin/aib` on Windows, the helper elsewhere.
    pub available: bool,
    /// A terminal opened from now on finds it: its folder is on the user's own PATH (Windows), or
    /// the link `~/.local/bin/aib` points at it (elsewhere).
    pub installed: bool,
    /// The folder that goes on PATH (Windows), or the link (elsewhere).
    pub location: Option<String>,
    /// Elsewhere than Windows: the link's folder is not on PATH yet, which only the user's shell
    /// profile can change.
    pub folder_missing_from_path: bool,
}

/// What a host with no installed app answers when asked to install the `aib` command.
pub const NO_AIB_COMMAND: &str = "This build of AI Bridge has no aib command.";

/// A newer version of the app than the one running (`Host::check_update`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// The version on offer, as the feed names it.
    pub version: String,
    /// The version that is running.
    pub current_version: String,
    /// The release notes the feed carries, when it carries any.
    pub notes: Option<String>,
    /// The publication date the feed carries (RFC 3339), when it carries one.
    pub date: Option<String>,
}

/// Which feed a check reads (the global setting `updateChannel`). Stable reads the public feed
/// and only that; beta also reads the beta feed, with the same signing key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    /// `beta` is beta; anything else, a missing setting included, is stable.
    pub fn parse(text: Option<&str>) -> Self {
        match text {
            Some("beta") => Self::Beta,
            _ => Self::Stable,
        }
    }
}

/// What an update check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// This host has no updater: a build made without an update key and feed.
    NotConfigured,
    /// The running version is the newest one the feed offers.
    UpToDate,
    /// A newer version exists. Nothing has been downloaded.
    Available(UpdateInfo),
}

/// How much of an update has been downloaded so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    /// The size of the download, when the server said.
    pub total: Option<u64>,
}

/// Called (from any thread, once per received chunk) while an update downloads.
pub type UpdateProgress = Arc<dyn Fn(DownloadProgress) + Send + Sync>;

/// What a host without an updater answers to a request to download or install an update.
pub const UPDATES_NOT_CONFIGURED: &str = "This build of AI Bridge has no update feed.";

/// What a preview window reports (`Host::open_preview`). All but `Closed` come from the page, which
/// is not trusted: the core decides what each is worth (`crate::preview`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewEvent {
    /// The page's script says the user clicked an element: its own JSON, unread.
    Picked(String),
    /// The page's script says the user pressed Escape while picking.
    PickCancelled,
    /// The page went to another address.
    Navigated(String),
    /// The window is gone.
    Closed,
}

/// Called (from any thread) for what happens in one preview window.
pub type PreviewEvents = Arc<dyn Fn(PreviewEvent) + Send + Sync>;

/// Where a preview is drawn inside its chat window: logical pixels from the corner of the window's
/// content (`Host::set_preview_bounds`). The core has checked that every number is finite and not
/// negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The window frame a webview must draw its own controls into (`GET_WINDOW_CHROME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowChrome {
    /// The window has an OS title bar. False on Windows, where the app header is
    /// the title bar: it carries the drag area and the minimize/maximize/close buttons.
    pub decorated: bool,
    /// The window is maximized right now (the maximize button shows "restore").
    pub maximized: bool,
}

/// Which palette a window's native frame and background follow (`SET_WINDOW_THEME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowTheme {
    Light,
    Dark,
}

/// The taskbar state of one window (`SET_TASKBAR_STATE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarState {
    /// A turn runs in this window: the taskbar shows indeterminate progress until it stops.
    pub running: bool,
    /// Ask for the user's attention (a taskbar flash) when the window is not focused:
    /// a run started waiting for approval, or one finished.
    pub attention: bool,
}

/// How much of the computer the host keeps from idling (`Host::set_keep_awake`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Awake {
    /// Nothing: the system sleeps, turns the display off and locks the screen as it is set to.
    #[default]
    Off,
    /// The computer does not go to sleep on its own; the display may turn off and the screen lock.
    Computer,
    /// As [`Awake::Computer`], and the display stays on and the screen does not lock on its own
    /// (`keepScreenAwake`).
    Screen,
}

#[async_trait]
pub trait Host: Send + Sync {
    /// Open a file at a line and column. Resolution order (ADR section 4): the `openFilesWith`
    /// setting for `working_dir` (merged over the global one), a detected editor (VS Code family
    /// gets `--goto file:line:col`), then the OS default.
    async fn open_file(
        &self,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        working_dir: Option<&str>,
    ) -> HostResult<()>;

    /// Open the review window `diff-<id>` at `/diff/<id>?workingDir=...` (or focus it when it is
    /// already open).
    async fn open_diff_window(
        &self,
        tool_use_id: &str,
        working_dir: Option<&str>,
    ) -> HostResult<()>;

    /// Close the window opened by [`Host::open_diff_window`]; a no-op when none is open.
    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()>;

    /// Watch `path` for content changes (review-base-changed, #359). The parent folder is watched,
    /// not the file, so a file that does not exist yet and editors that save by rename both work.
    /// Best effort by contract: a watch that misses is a missed early warning, not a lost file.
    async fn watch_file(&self, path: PathBuf, on_changed: FileChanged) -> HostResult<WatchHandle>;

    /// A new window on `/sessions/new?workingDir=...`. Its label becomes the new window's `panelId`.
    async fn open_new_window(&self, working_dir: Option<&str>) -> HostResult<()>;

    /// Show a session: focus the window that has it open, else a new window on
    /// `/sessions/<id>?workingDir=...`.
    async fn open_session(&self, session_id: &str, working_dir: Option<&str>) -> HostResult<()>;

    /// Name a window; an empty `name` returns it to the product title.
    async fn set_window_title(&self, panel_id: &str, name: &str) -> HostResult<()>;

    /// Show the settings (in-page on desktop; kept for the shortcut).
    async fn open_settings(&self, working_dir: Option<&str>, path: Option<&str>) -> HostResult<()>;

    /// The OS terminal at `working_dir`.
    async fn open_terminal(&self, working_dir: &str) -> HostResult<()>;

    /// DevTools of the window `panel_id`, else the focused one. Needs the `devtools` build feature.
    async fn open_devtools(&self, panel_id: Option<&str>) -> HostResult<()>;

    /// The window's frame: whether the app must draw its own title bar, and whether
    /// it is maximized (`GET_WINDOW_CHROME`).
    ///
    /// The window methods below default to "no window of that label", which is the
    /// honest answer of a host with no windows (the hosts of tests). A host with
    /// windows must implement them, and `desktop/src-tauri`'s own test pins that
    /// `DesktopHost` does.
    async fn window_chrome(&self, _panel_id: &str) -> HostResult<WindowChrome> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Minimize the window `panel_id`.
    async fn window_minimize(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Maximize the window `panel_id`, or restore it when it is maximized.
    async fn window_toggle_maximize(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Close the window `panel_id` through the same path as the OS close button, so
    /// every close handler (`desktop-state.json`) still runs.
    async fn window_close(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Begin dragging the window `panel_id` from where the pointer went down.
    async fn window_start_dragging(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// The page has painted: show the window, which the host opened hidden so that a
    /// start or a resize never shows a white flash.
    async fn window_ready(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Follow a palette in the window's native frame and its background colour, at
    /// start and whenever the theme changes.
    async fn set_window_theme(&self, _panel_id: &str, _theme: WindowTheme) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Taskbar progress and attention for one window. Progress while a turn runs,
    /// cleared when it stops; attention only when that window is not focused.
    async fn set_taskbar_state(&self, _panel_id: &str, _state: TaskbarState) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Show `url` (http or https, already checked) in the preview of `panel_id`, opening it when it
    /// has none. The preview is drawn inside that chat window, where `set_preview_bounds` last said,
    /// and stays hidden until it has said. The page gets no IPC whatever it does, stays off the
    /// app's own origins and can start nothing; what it says reaches `on_event` as untrusted data. A
    /// preview that is already open keeps the `on_event` it was opened with.
    async fn open_preview(
        &self,
        _panel_id: &str,
        _url: &str,
        _on_event: PreviewEvents,
    ) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Turn element picking on or off in the preview window of `panel_id`.
    async fn set_preview_picking(&self, _panel_id: &str, _on: bool) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Close the preview window of `panel_id`; a no-op when it has none.
    async fn close_preview(&self, _panel_id: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Where the preview of `panel_id` is drawn inside its window, or `None` to hide it (its panel
    /// is not on screen, or something of the app's is drawn where it would be). Remembered for a
    /// preview that is not open yet, so it opens in place; a hidden preview keeps its page.
    async fn set_preview_bounds(
        &self,
        _panel_id: &str,
        _bounds: Option<PreviewBounds>,
    ) -> HostResult<()> {
        Err(HostError::Rejected("this host has no windows".into()))
    }

    /// Show `path` in the OS file manager, selected. The core has already checked
    /// that it is inside the project or an absolute path the user is looking at.
    async fn reveal_path(&self, _path: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no file manager".into()))
    }

    /// Open a URL in the OS browser. Only `http`, `https` and `mailto` are opened.
    async fn open_url(&self, url: &str) -> HostResult<()>;

    /// Open a local HTML page the core wrote (a canvas document) with the operating system's own
    /// opener, which shows it in the user's browser. The core has written `path` itself, in its
    /// own temp folder; nothing else is handed here.
    async fn open_page(&self, _path: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no browser".into()))
    }

    /// A native file/folder dialog. Cancelling returns no paths.
    async fn pick_files(&self, mode: PickMode, multiple: bool) -> HostResult<Vec<String>>;

    /// A native save dialog that starts on `file_name`. Cancelling returns no path.
    async fn pick_save_path(&self, file_name: &str) -> HostResult<Option<String>>;

    /// An OS notification, plus taskbar attention when the app is unfocused.
    async fn show_notification(
        &self,
        title: &str,
        body: &str,
        session_id: Option<&str>,
    ) -> HostResult<()>;

    /// Write down which windows are open, and where, so that they come back at the next start
    /// (`desktop-state.json`, [`crate::desktop_state`]). The app calls this itself while it runs; the
    /// core asks for it where the process is about to end without the exit path, which is the
    /// install of an update; the save marks the file as that one
    /// ([`crate::desktop_state::WindowTracker::save_for_update`]), so the start the installer makes
    /// brings the windows back as they were, the minimized ones minimized. A failure costs the save,
    /// never the caller's work.
    ///
    /// A host with no windows of its own (the hosts of tests) has nothing to write, and the default
    /// says so; a host that has windows must implement it.
    async fn save_window_state(&self) -> HostResult<()> {
        Ok(())
    }

    /// Whether this host can check for and install updates of the app. Cheap and offline: it
    /// says whether an update feed was built in, not whether the feed can be reached.
    ///
    /// The three update methods below default to "not configured", which is what a host without
    /// an updater answers (the hosts of tests, and a build made without an update key).
    fn updates_configured(&self) -> bool {
        false
    }

    /// Ask the update feed of `channel` whether a newer version exists. Downloads nothing; remembers
    /// what it found, so [`Host::download_update`] needs no second question. On the beta channel the
    /// newer of the two feeds wins, and a beta feed that fails answers as stable
    /// ([`crate::app_update::newest_of_channels`]).
    async fn check_update(&self, _channel: UpdateChannel) -> HostResult<UpdateCheck> {
        Ok(UpdateCheck::NotConfigured)
    }

    /// Download the update the last check found, and verify its signature. `progress` is called
    /// for every chunk. Nothing is installed: the app stays fully usable, and a failure leaves
    /// it as it was.
    async fn download_update(&self, _progress: UpdateProgress) -> HostResult<()> {
        Err(HostError::Rejected(UPDATES_NOT_CONFIGURED.into()))
    }

    /// Install what [`Host::download_update`] fetched and start the new version. On Windows the
    /// installer takes over and the process ends; elsewhere the app restarts. So it returns only
    /// when installing failed - and the caller must already have ended the app's own work (the
    /// CLIs it started), because the process goes away without the exit path running.
    async fn install_update(&self) -> HostResult<()> {
        Err(HostError::Rejected(UPDATES_NOT_CONFIGURED.into()))
    }

    /// Start listening for other devices on exactly this address, and say where it ended up (a port
    /// of zero asks the system for one). Off until the user turns it on (`crate::remote`).
    ///
    /// The default is the answer of a host that cannot listen (the hosts of tests); a host that can
    /// must implement both, and `desktop/src-tauri`'s own test pins that `DesktopHost` does.
    async fn start_remote_listener(&self, _address: SocketAddr) -> HostResult<SocketAddr> {
        Err(HostError::Rejected("this host cannot listen".into()))
    }

    /// Close the listener and every socket it opened. Nothing listens when this returns; a turn that
    /// a device started goes on. A no-op when nothing listens.
    async fn stop_remote_listener(&self) -> HostResult<()> {
        Ok(())
    }

    /// Where the `aib` command stands (`GET_AIB_COMMAND`).
    ///
    /// The three `aib` methods default to "this build has none", the answer of a host with no
    /// installed app (the hosts of tests); a host that has one must implement them, and
    /// `desktop/src-tauri`'s own test pins that `DesktopHost` does.
    async fn aib_command(&self) -> HostResult<AibCommand> {
        Ok(AibCommand::default())
    }

    /// Put the `aib` command where a terminal finds it: on Windows the install folder's `bin`, which
    /// holds nothing else, goes on the user's own PATH; elsewhere the link `~/.local/bin/aib` points at
    /// the helper. Terminals opened afterwards find it; nothing else on PATH changes.
    async fn install_aib_command(&self) -> HostResult<AibCommand> {
        Err(HostError::Rejected(NO_AIB_COMMAND.into()))
    }

    /// Undo [`Host::install_aib_command`]: take that folder off PATH, or remove that link when it
    /// still points at this app. Nothing else is touched.
    async fn uninstall_aib_command(&self) -> HostResult<AibCommand> {
        Err(HostError::Rejected(NO_AIB_COMMAND.into()))
    }

    /// The installed extension folder and browsers that can load it. Empty on hosts without the bundle.
    async fn browser_bridge_setup(&self) -> HostResult<BrowserBridgeSetup> {
        Ok(BrowserBridgeSetup::default())
    }

    /// Prepare the native host and open the chosen browser's extension manager.
    async fn open_browser_bridge_setup(&self, _browser: BridgeBrowser) -> HostResult<()> {
        Err(HostError::Rejected(
            "Browser bridge setup requires an installed Windows build.".into(),
        ))
    }

    /// Type `text` into the program that has the keyboard focus, as the user's own key presses: the
    /// words of dictation anywhere on the computer. A host that cannot says so.
    async fn type_text(&self, _text: &str) -> HostResult<()> {
        Err(HostError::Rejected(
            "Typing into other programs needs the Windows build.".into(),
        ))
    }

    /// Show the voice control bar, a small window over every program, at the place the user chose
    /// (`Config::place`); an open one goes back there.
    async fn open_voice_control(&self) -> HostResult<()> {
        Err(HostError::Rejected(
            "Voice control needs the Windows build.".into(),
        ))
    }

    /// Take the voice control bar away.
    async fn close_voice_control(&self) -> HostResult<()> {
        Ok(())
    }

    /// Make the bar this large, in logical pixels, keeping its middle and top where they are.
    async fn resize_voice_control(&self, _width: f64, _height: f64) -> HostResult<()> {
        Ok(())
    }

    /// Show the card with a longer answer of voice control, a window of its own beside the bar that
    /// never takes the keyboard; an open one stays where it is.
    async fn open_voice_card(&self) -> HostResult<()> {
        Err(HostError::Rejected(
            "Voice control needs the Windows build.".into(),
        ))
    }

    /// Take the card away.
    async fn close_voice_card(&self) -> HostResult<()> {
        Ok(())
    }

    /// Make the card this high, in logical pixels, as far as the screen has room for it.
    async fn resize_voice_card(&self, _height: f64) -> HostResult<()> {
        Ok(())
    }

    /// Give the keyboard to the bar's text box, or back to the program that had it.
    async fn focus_voice_control(&self, _wanted: bool) -> HostResult<()> {
        Ok(())
    }

    /// The keys that open and close voice control in any program; `None` is none. An error says why
    /// they cannot be had, such as another program holding them.
    async fn set_voice_control_shortcut(
        &self,
        _shortcut: Option<crate::voice_control::store::Shortcut>,
    ) -> HostResult<()> {
        Ok(())
    }

    /// Whether the app starts by itself, minimized, when the user signs in; `None` where this build
    /// cannot.
    async fn starts_with_system(&self) -> HostResult<Option<bool>> {
        Ok(None)
    }

    /// Turn that on or off for this user.
    async fn set_starts_with_system(&self, _on: bool) -> HostResult<()> {
        Err(HostError::Rejected(
            "Starting with the computer needs the Windows build.".into(),
        ))
    }

    /// Genuine no-op on desktop: there are no editor buffers to reload.
    async fn refresh_files(&self, _paths: &[String]) -> HostResult<()> {
        Ok(())
    }

    /// Genuine no-op on desktop: the review is drawn by the webview, which is told directly.
    async fn notify_review_base_changed(&self, _notice: ReviewBaseNotice) -> HostResult<()> {
        Ok(())
    }

    /// Genuine no-op on desktop: the webview redraws its own review.
    async fn redraw_review(&self, _redraw: ReviewRedraw) -> HostResult<()> {
        Ok(())
    }

    /// Hold off sleep from being idle while the agent works, and with [`Awake::Screen`] also the
    /// display turning off and the screen locking; [`Awake::Off`] stops holding them off. Called only
    /// when that changes, by one owner that counts the running turns. The user's own choice to sleep
    /// or lock still wins, and a machine that sleeps anyway costs a wait: the turn's recovery goes on
    /// after it wakes.
    ///
    /// The default is the answer of a host with no machine of its own (the hosts of tests); a host
    /// that has one must implement it, and `desktop/src-tauri`'s own test pins that `DesktopHost` does.
    fn set_keep_awake(&self, _awake: Awake) {}

    /// Shows `count` on the app's icon in the taskbar or dock, and nothing for 0: how many lines of the
    /// office's chat tagged the user and were not read.
    ///
    /// The default is the answer of a host with no icon (the hosts of tests, the console); a host that
    /// has one must implement it, and `desktop/src-tauri`'s own test pins that `DesktopHost` does.
    fn show_badge(&self, _count: u64) {}

    /// Where a native provider credential can be kept. A host with no secret store answers with a
    /// file store, which is the truth for Linux, macOS and the hosts of tests; `DesktopHost` offers
    /// Windows Credential Manager on Windows.
    fn credential_store(&self) -> Arc<dyn crate::credential_store::CredentialStore> {
        Arc::new(crate::credential_store::FileOnly)
    }
}
