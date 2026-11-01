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
use std::path::PathBuf;
use std::sync::Arc;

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

    /// Show `path` in the OS file manager, selected. The core has already checked
    /// that it is inside the project or an absolute path the user is looking at.
    async fn reveal_path(&self, _path: &str) -> HostResult<()> {
        Err(HostError::Rejected("this host has no file manager".into()))
    }

    /// Open a URL in the OS browser. Only `http`, `https` and `mailto` are opened.
    async fn open_url(&self, url: &str) -> HostResult<()>;

    /// A native file/folder dialog. Cancelling returns no paths.
    async fn pick_files(&self, mode: PickMode, multiple: bool) -> HostResult<Vec<String>>;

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
    /// install of an update. A failure costs the save, never the caller's work.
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

    /// Ask the update feed whether a newer version exists. Downloads nothing; remembers what it
    /// found, so [`Host::download_update`] needs no second question.
    async fn check_update(&self) -> HostResult<UpdateCheck> {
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

    /// Where a native provider credential can be kept. A host with no secret store answers with a
    /// file store, which is the truth for Linux, macOS and the hosts of tests; `DesktopHost` offers
    /// Windows Credential Manager on Windows.
    fn credential_store(&self) -> Arc<dyn crate::credential_store::CredentialStore> {
        Arc::new(crate::credential_store::FileOnly)
    }
}
