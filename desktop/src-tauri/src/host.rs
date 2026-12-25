//! `DesktopHost`: the core's [`Host`] on Tauri.
//!
//! Every capability is real:
//!
//! * windows: new windows, showing a session, the review window, the settings window, window
//!   titles, DevTools, and writing down which windows are open (`save_window_state`, for the
//!   install of an update, which ends the process without the exit path);
//! * updates of the app itself (`tauri-plugin-updater`): asking the feed, downloading and verifying
//!   an update, handing over to the installer. Present only in a build that was given an update
//!   key and feed (`tauri.updater.conf.json`); without one every update call answers "not
//!   configured";
//! * the OS: opening a URL, opening a file in the user's editor and a project in their terminal
//!   (the launch logic is `ai_bridge_core::apps::open`, started through the OS), native file and
//!   folder dialogs (`tauri-plugin-dialog`), notifications (`tauri-plugin-notification`) with
//!   taskbar attention, and watching a file for content changes (`notify`);
//! * the `aib` command on the user's PATH, from Settings (`crate::aib_command`).
//!
//! # Notifications and clicks
//!
//! The notification plugin gives no click callback on desktop, so a click on the toast cannot bring
//! the session's window forward from here. What the host does instead is flag the window that
//! asked: the window showing `session_id`, else the main window, flashes in the taskbar until the
//! user focuses it, when it is not the window in front. The toast itself is the operating system's:
//! on Windows an installed app's toasts carry the app's name and icon; a development build's carry
//! PowerShell's.

use crate::keep_awake::KeepAwake;
use crate::remote::RemoteListener;
use crate::{aib_command, ipc, opener, preview, start_with_system, window_state, windows};
use ai_bridge_core::app_update::newest_of_channels;
use ai_bridge_core::apps::open::AppOpener;
use ai_bridge_core::desktop_state::WindowTracker;
use ai_bridge_core::files::watch::watch_file_content;
use ai_bridge_core::host::{
    AibCommand, Awake, DownloadProgress, FileChanged, Host, HostError, HostResult, PickMode,
    PreviewBounds, PreviewEvents, TaskbarState, UpdateChannel, UpdateCheck, UpdateInfo,
    UpdateProgress, WatchHandle, WindowChrome, WindowTheme, UPDATES_NOT_CONFIGURED,
};
use ai_bridge_core::Paths;
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

/// How long the feed gets to answer a check. A download has no overall limit: its size is not ours.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// The window background per theme. The same colours as `--surface-base-rgb` in
/// `webview/src/index.css`: the frame and the page never meet as two shades, and a
/// resize or a slow first paint shows the page's own colour instead of white.
const LIGHT_BACKGROUND: tauri::window::Color = tauri::window::Color(245, 247, 249, 255);
const DARK_BACKGROUND: tauri::window::Color = tauri::window::Color(22, 27, 33, 255);

/// The update the last check found, and its installer once downloaded.
struct PendingUpdate {
    update: Update,
    /// The verified installer, kept after a download so that an install that was put off (a reply
    /// started meanwhile) or that failed is tried again without downloading twice.
    downloaded: Option<Vec<u8>>,
}

pub struct DesktopHost {
    app: AppHandle,
    /// Opens files and terminals: the settings under the user's data directory, the detected
    /// applications, and the OS to start them.
    opener: AppOpener,
    /// The updater plugin is registered: the build has a public key and a feed.
    updates_configured: bool,
    pending: Mutex<Option<PendingUpdate>>,
    /// The list of open windows that `desktop-state.json` holds (shared with the window events).
    window_state: WindowTracker,
    keep_awake: KeepAwake,
    /// Listens for other devices once the user has turned that on, and not before.
    remote: RemoteListener,
}

impl DesktopHost {
    pub fn new(
        app: AppHandle,
        paths: Paths,
        updates_configured: bool,
        window_state: WindowTracker,
        remote: RemoteListener,
    ) -> Self {
        Self {
            app,
            opener: AppOpener::native(paths),
            updates_configured,
            pending: Mutex::new(None),
            window_state,
            keep_awake: KeepAwake::default(),
            remote,
        }
    }

    fn pending(&self) -> MutexGuard<'_, Option<PendingUpdate>> {
        self.pending.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Ask one feed: the one the build names (`None`) or another under the same key.
    async fn ask_feed(&self, endpoint: Option<tauri::Url>) -> HostResult<Option<Update>> {
        let mut builder = self.app.updater_builder().timeout(CHECK_TIMEOUT);
        if let Some(endpoint) = endpoint {
            builder = builder.endpoints(vec![endpoint]).map_err(update_failed)?;
        }
        let updater = builder.build().map_err(update_failed)?;
        updater.check().await.map_err(update_failed)
    }

    /// The beta channel: the newer of the two feeds, and a beta feed that fails costs nothing.
    async fn ask_beta_and_stable(&self) -> HostResult<Option<Update>> {
        let beta = match beta_endpoint(self.app.config()) {
            Some(endpoint) => self.ask_feed(Some(endpoint)).await,
            None => Err(HostError::Failed(
                "the update feed of this build has no beta feed".into(),
            )),
        };
        let stable = self.ask_feed(None).await;
        newest_of_channels(beta, stable, |update: &Update| update.version.as_str())
    }

    fn window(&self, label: &str) -> Option<tauri::WebviewWindow> {
        self.app.get_webview_window(label)
    }

    /// The window the user is looking at, else any.
    fn focused_window(&self) -> Option<tauri::WebviewWindow> {
        let windows = preview::app_windows(&self.app);
        windows
            .iter()
            .find(|w| w.is_focused().unwrap_or(false))
            .or_else(|| windows.first())
            .cloned()
    }

    /// The window a notification is about: the one showing the session, else the main window,
    /// else any.
    fn notification_window(&self, session_id: Option<&str>) -> Option<tauri::WebviewWindow> {
        session_id
            .and_then(|id| windows::find_session_window(&self.app, id))
            .or_else(|| self.window(windows::MAIN_LABEL))
            .or_else(|| preview::app_windows(&self.app).into_iter().next())
    }
}

fn failed(error: tauri::Error) -> HostError {
    HostError::Failed(error.to_string())
}

fn update_failed(error: tauri_plugin_updater::Error) -> HostError {
    HostError::Failed(error.to_string())
}

/// The beta feed of a build. Its update configuration names the `latest.json` of the release GitHub
/// marks Latest (`<repository>/releases/latest/download/latest.json`); the beta feed is the
/// `latest.json` of the prerelease tagged `beta` in the same repository, which every beta replaces.
/// The public feed itself is never moved or rewritten, and the signature is checked against the same
/// public key. `None` for a configuration that names no such feed.
fn beta_endpoint(config: &tauri::Config) -> Option<tauri::Url> {
    let section = config.plugins.0.get("updater")?.clone();
    let updater: tauri_plugin_updater::Config = serde_json::from_value(section).ok()?;
    beta_feed(updater.endpoints.first()?)
}

fn beta_feed(stable: &tauri::Url) -> Option<tauri::Url> {
    let repository = stable
        .path()
        .strip_suffix("/releases/latest/download/latest.json")?;
    if repository.is_empty() || stable.query().is_some() {
        return None;
    }
    let mut beta = stable.clone();
    beta.set_path(&format!("{repository}/releases/download/beta/latest.json"));
    Some(beta)
}

/// The save dialog's file type, from the extension of the name it starts on: a Markdown chat, a
/// PDF of comments, a chat file. A name without one offers every file.
fn save_filter(file_name: &str) -> Option<(&'static str, String)> {
    let extension = std::path::Path::new(file_name)
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    let name = match extension.as_str() {
        "md" => "Markdown",
        "pdf" => "PDF",
        "json" => "JSON",
        _ => "File",
    };
    Some((name, extension))
}

/// What a check found, as the core reports it. The date is the feed's own `pub_date` text.
fn update_info(update: &Update) -> UpdateInfo {
    UpdateInfo {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        date: update
            .raw_json
            .get("pub_date")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    }
}

#[async_trait]
impl Host for DesktopHost {
    async fn open_file(
        &self,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        working_dir: Option<&str>,
    ) -> HostResult<()> {
        self.opener
            .open_file(path, line, column, working_dir)
            .await
            .map_err(|e| HostError::Failed(e.to_string()))
    }

    async fn open_diff_window(
        &self,
        tool_use_id: &str,
        working_dir: Option<&str>,
    ) -> HostResult<()> {
        if let Some(existing) = self.window(&windows::diff_label(tool_use_id)) {
            windows::focus(&existing);
            return Ok(());
        }
        windows::open_diff_window(&self.app, tool_use_id, working_dir).map_err(failed)?;
        Ok(())
    }

    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()> {
        if let Some(window) = self.window(&windows::diff_label(tool_use_id)) {
            window.close().map_err(failed)?;
        }
        Ok(())
    }

    async fn watch_file(&self, path: PathBuf, on_changed: FileChanged) -> HostResult<WatchHandle> {
        Ok(watch_file_content(path, on_changed))
    }

    async fn open_new_window(&self, working_dir: Option<&str>) -> HostResult<()> {
        windows::open_new_session_window(&self.app, working_dir).map_err(failed)?;
        Ok(())
    }

    async fn open_session(&self, session_id: &str, working_dir: Option<&str>) -> HostResult<()> {
        if let Some(existing) = windows::find_session_window(&self.app, session_id) {
            windows::focus(&existing);
            return Ok(());
        }
        windows::open_session_window(&self.app, session_id, working_dir).map_err(failed)?;
        Ok(())
    }

    async fn set_window_title(&self, panel_id: &str, name: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        let name = name.trim();
        window
            .set_title(if name.is_empty() {
                windows::DEFAULT_TITLE
            } else {
                name
            })
            .map_err(failed)
    }

    async fn open_settings(&self, working_dir: Option<&str>, path: Option<&str>) -> HostResult<()> {
        windows::open_settings_window(&self.app, path, working_dir).map_err(failed)?;
        Ok(())
    }

    async fn open_terminal(&self, working_dir: &str) -> HostResult<()> {
        self.opener
            .open_terminal(working_dir)
            .await
            .map_err(|e| HostError::Failed(e.to_string()))
    }

    async fn open_devtools(&self, panel_id: Option<&str>) -> HostResult<()> {
        #[cfg(any(debug_assertions, feature = "devtools"))]
        {
            let window = panel_id
                .and_then(|label| self.window(label))
                .or_else(|| self.focused_window())
                .ok_or_else(|| HostError::Failed("no window to inspect".into()))?;
            window.open_devtools();
            Ok(())
        }
        #[cfg(not(any(debug_assertions, feature = "devtools")))]
        {
            let _ = (panel_id, self.focused_window());
            Err(HostError::Rejected(
                "DevTools are not included in this build".into(),
            ))
        }
    }

    async fn window_chrome(&self, panel_id: &str) -> HostResult<WindowChrome> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        Ok(WindowChrome {
            // Every builder in `windows.rs` starts undecorated on Windows and keeps
            // the OS frame elsewhere; the window itself does not report this.
            decorated: !cfg!(windows),
            maximized: window.is_maximized().map_err(failed)?,
        })
    }

    async fn window_minimize(&self, panel_id: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        window.minimize().map_err(failed)
    }

    async fn window_toggle_maximize(&self, panel_id: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        if window.is_maximized().map_err(failed)? {
            window.unmaximize().map_err(failed)
        } else {
            window.maximize().map_err(failed)
        }
    }

    async fn window_close(&self, panel_id: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        // The same request the OS close button sends, so `CloseRequested` and the
        // window-state save still run.
        window.close().map_err(failed)
    }

    async fn window_start_dragging(&self, panel_id: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        window.start_dragging().map_err(failed)
    }

    async fn window_ready(&self, panel_id: &str) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        if !window.is_visible().unwrap_or(false) {
            windows::show(&window).map_err(failed)?;
        }
        Ok(())
    }

    async fn set_window_theme(&self, panel_id: &str, theme: WindowTheme) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        let (theme, background) = match theme {
            WindowTheme::Dark => (tauri::Theme::Dark, DARK_BACKGROUND),
            WindowTheme::Light => (tauri::Theme::Light, LIGHT_BACKGROUND),
        };
        // The frame palette is best effort (Linux has no such call); the
        // background colour is what stops the white flash and works everywhere.
        if let Err(error) = window.set_theme(Some(theme)) {
            tracing::debug!(%error, "the window frame theme was not set");
        }
        // The voice control bar and its card are clear around their rounded corners; a colour would
        // fill them.
        if [crate::voice_control::LABEL, crate::voice_card::LABEL].contains(&panel_id) {
            return Ok(());
        }
        window
            .set_background_color(Some(background))
            .map_err(failed)
    }

    async fn set_taskbar_state(&self, panel_id: &str, state: TaskbarState) -> HostResult<()> {
        let window = self
            .window(panel_id)
            .ok_or_else(|| HostError::Failed(format!("no window {panel_id}")))?;
        window
            .set_progress_bar(tauri::window::ProgressBarState {
                status: Some(if state.running {
                    tauri::window::ProgressBarStatus::Indeterminate
                } else {
                    tauri::window::ProgressBarStatus::None
                }),
                progress: None,
            })
            .map_err(failed)?;
        // The OS clears the flash when the window comes forward; it is only asked
        // for while that window is behind something else.
        if state.attention && !window.is_focused().unwrap_or(false) {
            window
                .request_user_attention(Some(UserAttentionType::Informational))
                .map_err(failed)?;
        }
        Ok(())
    }

    async fn open_preview(
        &self,
        panel_id: &str,
        url: &str,
        on_event: PreviewEvents,
    ) -> HostResult<()> {
        preview::open(&self.app, panel_id, url, on_event).map_err(failed)
    }

    async fn set_preview_picking(&self, panel_id: &str, on: bool) -> HostResult<()> {
        match preview::set_picking(&self.app, panel_id, on).map_err(failed)? {
            true => Ok(()),
            false => Err(HostError::Failed("the preview is closed".into())),
        }
    }

    async fn close_preview(&self, panel_id: &str) -> HostResult<()> {
        preview::close(&self.app, panel_id).map_err(failed)
    }

    async fn set_preview_bounds(
        &self,
        panel_id: &str,
        bounds: Option<PreviewBounds>,
    ) -> HostResult<()> {
        preview::set_bounds(&self.app, panel_id, bounds).map_err(failed)
    }

    async fn reveal_path(&self, path: &str) -> HostResult<()> {
        self.opener
            .reveal_path(path)
            .await
            .map_err(|e| HostError::Failed(e.to_string()))
    }

    async fn open_url(&self, url: &str) -> HostResult<()> {
        opener::open_in_os_browser(url).map_err(|reason| {
            if opener::is_openable(url) {
                HostError::Failed(reason)
            } else {
                HostError::Rejected(reason)
            }
        })
    }

    async fn open_page(&self, path: &str) -> HostResult<()> {
        self.opener
            .open_with_os_default(path)
            .await
            .map_err(|e| HostError::Failed(e.to_string()))
    }

    /// A native dialog over the window the user is in. Cancelling answers no paths. A request for
    /// files *and* folders (`both`) shows the file dialog, as the dialogs of the Node bridge did:
    /// no platform has one dialog that picks either.
    async fn pick_files(&self, mode: PickMode, multiple: bool) -> HostResult<Vec<String>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let dialog = self.app.dialog().file();
        let dialog = match self.focused_window() {
            Some(parent) => dialog.set_parent(&parent),
            None => dialog,
        };
        let deliver = move |picked: Vec<tauri_plugin_dialog::FilePath>| {
            let paths: Vec<String> = picked
                .into_iter()
                .filter_map(|p| p.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let _ = tx.send(paths);
        };
        match (mode, multiple) {
            (PickMode::Folders, true) => dialog
                .set_title("Select folders")
                .pick_folders(move |picked| deliver(picked.unwrap_or_default())),
            (PickMode::Folders, false) => dialog
                .set_title("Select a folder")
                .pick_folder(move |picked| deliver(picked.into_iter().collect())),
            (PickMode::Files | PickMode::Both, true) => dialog
                .set_title("Select files")
                .pick_files(move |picked| deliver(picked.unwrap_or_default())),
            (PickMode::Files | PickMode::Both, false) => dialog
                .set_title("Select a file")
                .pick_file(move |picked| deliver(picked.into_iter().collect())),
        }
        rx.await
            .map_err(|_| HostError::Failed("the dialog closed without an answer".into()))
    }

    /// The native save dialog over the window the user is in. The OS asks about replacing a file
    /// that exists, so the answer is a path the user has agreed to write.
    async fn pick_save_path(&self, file_name: &str) -> HostResult<Option<String>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let dialog = self.app.dialog().file();
        let dialog = match self.focused_window() {
            Some(parent) => dialog.set_parent(&parent),
            None => dialog,
        };
        let dialog = dialog.set_file_name(file_name);
        let dialog = match save_filter(file_name) {
            Some((name, extension)) => dialog.add_filter(name, &[extension.as_str()]),
            None => dialog,
        };
        dialog.save_file(move |picked| {
            let path = picked
                .and_then(|path| path.into_path().ok())
                .map(|path| path.to_string_lossy().into_owned());
            let _ = tx.send(path);
        });
        rx.await
            .map_err(|_| HostError::Failed("the dialog closed without an answer".into()))
    }

    /// An OS notification, and the taskbar flash for the window it is about when that window is
    /// not the one in front.
    async fn show_notification(
        &self,
        title: &str,
        body: &str,
        session_id: Option<&str>,
    ) -> HostResult<()> {
        self.app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|e| HostError::Failed(e.to_string()))?;

        if let Some(window) = self.notification_window(session_id) {
            if !window.is_focused().unwrap_or(false) {
                if let Err(error) =
                    window.request_user_attention(Some(UserAttentionType::Informational))
                {
                    tracing::debug!(%error, "could not flag the window in the taskbar");
                }
            }
        }
        Ok(())
    }

    /// Read every window as it is now and write the list at once, marked as the save before an
    /// update's install, so that the start the installer makes brings the windows back as they were
    /// (the minimized ones minimized). The windows are asked on a thread of their own: each answer
    /// is a round trip to the main thread.
    async fn save_window_state(&self) -> HostResult<()> {
        let app = self.app.clone();
        let facts = tauri::async_runtime::spawn_blocking(move || window_state::all_facts(&app))
            .await
            .map_err(|e| HostError::Failed(e.to_string()))?;
        self.window_state.observe_all(facts);
        self.window_state.save_for_update().await;
        Ok(())
    }

    fn updates_configured(&self) -> bool {
        self.updates_configured
    }

    /// Asks the feed named in `tauri.updater.conf.json`, and on the beta channel the beta feed too.
    /// Whatever it finds is kept for `download_update`; a version that was already downloaded keeps
    /// its installer.
    async fn check_update(&self, channel: UpdateChannel) -> HostResult<UpdateCheck> {
        if !self.updates_configured {
            return Ok(UpdateCheck::NotConfigured);
        }
        let found = match channel {
            UpdateChannel::Stable => self.ask_feed(None).await?,
            UpdateChannel::Beta => self.ask_beta_and_stable().await?,
        };
        match found {
            Some(update) => {
                let info = update_info(&update);
                let mut pending = self.pending();
                let kept = pending
                    .take()
                    .filter(|old| old.update.version == update.version)
                    .and_then(|old| old.downloaded);
                *pending = Some(PendingUpdate {
                    update,
                    downloaded: kept,
                });
                Ok(UpdateCheck::Available(info))
            }
            None => {
                *self.pending() = None;
                Ok(UpdateCheck::UpToDate)
            }
        }
    }

    async fn download_update(&self, progress: UpdateProgress) -> HostResult<()> {
        if !self.updates_configured {
            return Err(HostError::Rejected(UPDATES_NOT_CONFIGURED.into()));
        }
        let (update, kept) = {
            let pending = self.pending();
            let Some(pending) = pending.as_ref() else {
                return Err(HostError::Rejected("No update has been found yet.".into()));
            };
            (
                pending.update.clone(),
                pending.downloaded.as_ref().map(Vec::len),
            )
        };
        if let Some(len) = kept {
            let len = len as u64;
            progress(DownloadProgress {
                downloaded: len,
                total: Some(len),
            });
            return Ok(());
        }
        let mut downloaded = 0_u64;
        // Verified against the public key of this build before it returns.
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded += chunk as u64;
                    progress(DownloadProgress { downloaded, total });
                },
                || {},
            )
            .await
            .map_err(update_failed)?;
        let mut pending = self.pending();
        if let Some(pending) = pending
            .as_mut()
            .filter(|p| p.update.version == update.version)
        {
            pending.downloaded = Some(bytes);
        }
        Ok(())
    }

    /// Windows: the plugin starts the installer (passive mode, which restarts the app afterwards)
    /// and ends this process, so nothing after it runs. Elsewhere the new copy replaces this one
    /// and the app restarts itself. A failure to start the installer is returned.
    async fn install_update(&self) -> HostResult<()> {
        let (update, bytes) = {
            let mut pending = self.pending();
            let Some(pending) = pending.as_mut() else {
                return Err(HostError::Rejected("No update has been found yet.".into()));
            };
            let Some(bytes) = pending.downloaded.take() else {
                return Err(HostError::Rejected(
                    "The update has not been downloaded yet.".into(),
                ));
            };
            (pending.update.clone(), bytes)
        };
        let app = self.app.clone();
        let outcome = tauri::async_runtime::spawn_blocking(move || match update.install(&bytes) {
            // Reached off Windows only: on Windows the process has ended by now.
            Ok(()) => restart_after_install(&app),
            Err(error) => Err((update_failed(error), bytes)),
        })
        .await
        .map_err(|e| HostError::Failed(e.to_string()))?;
        match outcome {
            Ok(()) => Ok(()),
            Err((error, bytes)) => {
                // Kept, so that trying again does not download again.
                if let Some(pending) = self.pending().as_mut() {
                    pending.downloaded = Some(bytes);
                }
                Err(error)
            }
        }
    }

    async fn start_remote_listener(
        &self,
        address: std::net::SocketAddr,
    ) -> HostResult<std::net::SocketAddr> {
        let router = self
            .app
            .try_state::<ipc::AppState>()
            .ok_or_else(|| HostError::Failed("the app is still starting".into()))?
            .router
            .clone();
        self.remote
            .start(address, router)
            .await
            .map_err(|error| HostError::Failed(error.to_string()))
    }

    async fn stop_remote_listener(&self) -> HostResult<()> {
        self.remote.stop().await;
        Ok(())
    }

    fn set_keep_awake(&self, awake: Awake) {
        self.keep_awake.set(awake);
    }

    fn show_badge(&self, count: u64) {
        crate::badge::show(&self.app, count);
    }

    /// Windows Credential Manager on Windows; elsewhere the provider file is the only place this
    /// app can keep a key, and the store says so instead of pretending otherwise.
    fn credential_store(&self) -> Arc<dyn ai_bridge_core::credential_store::CredentialStore> {
        ai_bridge_core::credential_store::platform_store()
    }

    #[cfg(windows)]
    async fn browser_bridge_setup(&self) -> HostResult<ai_bridge_core::host::BrowserBridgeSetup> {
        let install = aib_command::app_folder(&self.app)?;
        blocking(move || Ok(crate::browser_bridge::setup(&install))).await
    }

    #[cfg(windows)]
    async fn open_browser_bridge_setup(
        &self,
        browser: ai_bridge_core::host::BridgeBrowser,
    ) -> HostResult<()> {
        let install = aib_command::app_folder(&self.app)?;
        blocking(move || crate::browser_bridge::open_setup(&install, browser)).await
    }

    #[cfg(windows)]
    async fn type_text(&self, text: &str) -> HostResult<()> {
        let text = text.to_owned();
        blocking(move || crate::system_dictation::type_text(&text).map_err(HostError::Rejected))
            .await
    }

    #[cfg(windows)]
    async fn open_voice_control(&self) -> HostResult<()> {
        crate::voice_control::open(&self.app).map_err(failed)
    }

    async fn close_voice_control(&self) -> HostResult<()> {
        crate::voice_control::close(&self.app).map_err(failed)
    }

    async fn resize_voice_control(&self, width: f64, height: f64) -> HostResult<()> {
        crate::voice_control::resize(&self.app, width, height).map_err(failed)
    }

    async fn open_voice_card(&self) -> HostResult<()> {
        crate::voice_card::open(&self.app).map_err(failed)
    }

    async fn close_voice_card(&self) -> HostResult<()> {
        crate::voice_card::close(&self.app).map_err(failed)
    }

    async fn resize_voice_card(&self, height: f64) -> HostResult<()> {
        crate::voice_card::resize(&self.app, height).map_err(failed)
    }

    async fn focus_voice_control(&self, wanted: bool) -> HostResult<()> {
        crate::voice_control::focus(&self.app, wanted).map_err(failed)
    }

    async fn set_voice_control_shortcut(
        &self,
        shortcut: Option<ai_bridge_core::voice_control::store::Shortcut>,
    ) -> HostResult<()> {
        let app = self.app.clone();
        blocking(move || {
            crate::voice_control::set_shortcut(app, shortcut).map_err(HostError::Rejected)
        })
        .await
    }

    async fn starts_with_system(&self) -> HostResult<Option<bool>> {
        blocking(start_with_system::state).await
    }

    async fn set_starts_with_system(&self, on: bool) -> HostResult<()> {
        blocking(move || start_with_system::set(on)).await
    }

    async fn aib_command(&self) -> HostResult<AibCommand> {
        let folder = aib_command::app_folder(&self.app)?;
        blocking(move || aib_command::state(&folder)).await
    }

    async fn install_aib_command(&self) -> HostResult<AibCommand> {
        let folder = aib_command::app_folder(&self.app)?;
        blocking(move || aib_command::install(&folder)).await
    }

    async fn uninstall_aib_command(&self) -> HostResult<AibCommand> {
        let folder = aib_command::app_folder(&self.app)?;
        blocking(move || aib_command::uninstall(&folder)).await
    }
}

/// Registry, file and broadcast work off the async threads: telling every window of a change waits for
/// each of them for a moment.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> HostResult<T> + Send + 'static,
) -> HostResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| HostError::Failed(error.to_string()))?
}

/// The update is installed: start it. Windows' installer has already restarted the app, so
/// nothing is left to do; the other systems restart themselves here.
#[cfg(not(windows))]
fn restart_after_install(app: &AppHandle) -> Result<(), (HostError, Vec<u8>)> {
    app.restart()
}

#[cfg(windows)]
fn restart_after_install(_app: &AppHandle) -> Result<(), (HostError, Vec<u8>)> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_save_dialog_offers_the_type_of_the_name_it_starts_on() {
        assert_eq!(save_filter("chat.md"), Some(("Markdown", "md".into())));
        assert_eq!(
            save_filter("PR-42 yorumlar.PDF"),
            Some(("PDF", "pdf".into()))
        );
        assert_eq!(
            save_filter("chat.aibchat"),
            Some(("File", "aibchat".into()))
        );
        assert_eq!(save_filter("notes"), None);
    }

    /// The public feed is a contract: stable asks it as the build names it, and beta is the feed of
    /// the `beta` release of the same repository.
    #[test]
    fn the_beta_feed_is_the_beta_release_of_the_public_repository_and_the_public_feed_stays() {
        let example: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.updater.conf.json.example")).unwrap();
        let mut config = tauri::Config::default();
        let mut section = example["plugins"]["updater"].clone();
        section["pubkey"] = "dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=".into();
        config.plugins.0.insert("updater".into(), section);
        assert_eq!(
            beta_endpoint(&config).unwrap().as_str(),
            "https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json"
        );
        assert_eq!(
            example["plugins"]["updater"]["endpoints"],
            serde_json::json!([
                "https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json"
            ])
        );

        // No updater section, or a feed of another shape: no beta, and stable goes on as it is.
        assert!(beta_endpoint(&tauri::Config::default()).is_none());
        for other in [
            "https://example.com/update/{{target}}",
            "https://birkankader.com/apps/ai-bridge/latest.json",
            "https://github.com/releases/latest/download/latest.json",
            "https://github.com/o/r/releases/latest/download/latest.json?x=1",
            "https://github.com/o/r/releases/download/v1.0.0/latest.json",
        ] {
            let other = tauri::Url::parse(other).unwrap();
            assert!(beta_feed(&other).is_none(), "{other}");
        }
    }

    /// The stable channel must not take the path that sets endpoints: it reads what the build names.
    #[test]
    fn the_stable_channel_reads_the_feed_of_the_build_and_nothing_else() {
        let source = include_str!("host.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(production.contains("UpdateChannel::Stable => self.ask_feed(None).await?"));
    }

    /// `Host::save_window_state` has a default that does nothing (the hosts of tests have no
    /// windows), so a missing override would compile and silently lose the windows at the install
    /// of an update. This pins that `DesktopHost` has one that asks the windows and saves, with the
    /// mark of an update restart (`save_for_update`), so the next start keeps minimized windows down.
    #[test]
    fn desktop_host_saves_the_windows_for_real() {
        let source = include_str!("host.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let implementation = production
            .split("impl Host for DesktopHost")
            .nth(1)
            .expect("the Host implementation");
        let body = implementation
            .split("async fn save_window_state")
            .nth(1)
            .expect("DesktopHost implements save_window_state");
        let body = body.split("fn updates_configured").next().unwrap();
        assert!(body.contains("window_state::all_facts"), "{body}");
        assert!(body.contains("save_for_update().await"), "{body}");
    }

    /// The title bar, the palette and the taskbar are real window work: each
    /// capability must reach the window and the OS, not a stub that ACKs.
    #[test]
    fn desktop_host_reaches_the_window_for_its_frame_theme_and_taskbar() {
        let source = include_str!("host.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let implementation = production
            .split("impl Host for DesktopHost")
            .nth(1)
            .expect("the Host implementation")
            .replace("\r\n", "\n");
        for marker in [
            "window.start_dragging()",
            "window.minimize()",
            "window.maximize()",
            "window.unmaximize()",
            "window.close()",
            "window.is_maximized()",
            "set_theme(Some(theme))",
            "set_background_color(Some(background))",
            "ProgressBarStatus::Indeterminate",
            "request_user_attention(Some(UserAttentionType::Informational))",
            "reveal_path(path)",
            "open_with_os_default(path)",
            "preview::open(&self.app, panel_id, url, on_event)",
            "preview::set_picking(&self.app, panel_id, on)",
            "preview::close(&self.app, panel_id)",
            "preview::set_bounds(&self.app, panel_id, bounds)",
            "self.keep_awake.set(awake)",
            "self.remote\n            .start(address, router)",
            "self.remote.stop().await",
            // The aib command defaults to "this build has none": these must be the real ones.
            "blocking(start_with_system::state)",
            "start_with_system::set(on)",
            "aib_command::state(&folder)",
            "aib_command::install(&folder)",
            "aib_command::uninstall(&folder)",
        ] {
            assert!(implementation.contains(marker), "DesktopHost: {marker}");
        }
        // The background colours are the page's surface token, light and dark.
        assert!(
            production.contains("Color(245, 247, 249, 255)"),
            "{production}"
        );
        assert!(
            production.contains("Color(22, 27, 33, 255)"),
            "{production}"
        );
    }
}
