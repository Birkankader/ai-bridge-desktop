//! Test doubles: a recording [`Sink`], a recording [`Host`] and a rig that wires them to real
//! [`Services`] over a temporary home directory. No window, no network, no real `claude`.

use crate::host::{
    AibCommand, Awake, DownloadProgress, FileChanged, Host, HostError, HostResult, PickMode,
    PreviewEvent, PreviewEvents, TaskbarState, UpdateChannel, UpdateCheck, UpdateProgress,
    WatchHandle, WindowChrome, WindowTheme,
};
use crate::paths::Paths;
use crate::protocol::Envelope;
use crate::router::{Router, Sink, SinkError};
use crate::services::{AppInfo, Services};
use async_trait::async_trait;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Everything the core pushed, in order.
#[derive(Default)]
pub(crate) struct RecordingSink {
    sent: Mutex<Vec<(String, Envelope)>>,
    broadcasts: Mutex<Vec<Envelope>>,
}

impl RecordingSink {
    /// What was sent to one connection, oldest first.
    pub(crate) fn sent_to(&self, connection: &str) -> Vec<Envelope> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(to, _)| to == connection)
            .map(|(_, envelope)| envelope.clone())
            .collect()
    }

    pub(crate) fn broadcasts(&self) -> Vec<Envelope> {
        self.broadcasts.lock().unwrap().clone()
    }
}

impl Sink for RecordingSink {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent
            .lock()
            .unwrap()
            .push((connection.to_owned(), envelope));
        Ok(())
    }

    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.broadcasts.lock().unwrap().push(envelope);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HostCall {
    StartRemoteListener(std::net::SocketAddr),
    StopRemoteListener,
    OpenFile(String, Option<u32>, Option<u32>, Option<String>),
    OpenDiffWindow(String, Option<String>),
    CloseDiffWindow(String),
    WatchFile(PathBuf),
    OpenNewWindow(Option<String>),
    OpenSession(String, Option<String>),
    SetWindowTitle(String, String),
    OpenSettings(Option<String>, Option<String>),
    OpenTerminal(String),
    OpenDevtools(Option<String>),
    WindowChrome(String),
    WindowMinimize(String),
    WindowToggleMaximize(String),
    WindowClose(String),
    WindowStartDragging(String),
    WindowReady(String),
    SetWindowTheme(String, WindowTheme),
    SetTaskbarState(String, TaskbarState),
    OpenPreview(String, String),
    SetPreviewPicking(String, bool),
    ClosePreview(String),
    /// The bounds as whole pixels (x, y, width, height); `None` hides the preview.
    SetPreviewBounds(String, Option<[i64; 4]>),
    RevealPath(String),
    OpenUrl(String),
    OpenPage(String),
    PickFiles(PickMode, bool),
    PickSavePath(String),
    ShowNotification(String, String, Option<String>),
    SaveWindowState,
    CheckUpdate,
    CheckBetaUpdate,
    DownloadUpdate,
    InstallUpdate,
    SetKeepAwake(Awake),
    ShowBadge(u64),
    InstallAibCommand,
    UninstallAibCommand,
}

/// A [`Host`] that records every call and can be told to fail or to pick some paths.
///
/// Its updater is off until [`RecordingHost::set_updater`] gives it answers: then
/// `updates_configured` is true and the three update calls answer as told.
#[derive(Default)]
pub(crate) struct RecordingHost {
    calls: Mutex<Vec<HostCall>>,
    failure: Mutex<Option<HostError>>,
    picked: Mutex<Vec<String>>,
    updater: Mutex<Option<UpdaterScript>>,
    /// What each open preview window reports to, so a test can be the page.
    preview_events: Mutex<std::collections::HashMap<String, PreviewEvents>>,
    /// What `window_chrome` answers; a decorated, unmaximized window by default.
    chrome: Mutex<Option<WindowChrome>>,
    /// The native provider's secret store. A fake: the real store and a real key are never touched.
    credentials: Arc<crate::credential_store::FakeCredentialStore>,
    /// The `aib` command, once [`RecordingHost::set_aib_command`] gives this host one; until then it
    /// answers as a host with none.
    aib_command: Mutex<Option<AibCommand>>,
    /// Whether the app starts with the computer.
    pub(crate) starts_with_system: AtomicBool,
}

/// What a recording host's updater answers.
#[derive(Clone)]
pub(crate) struct UpdaterScript {
    pub check: HostResult<UpdateCheck>,
    pub download: HostResult<()>,
    pub install: HostResult<()>,
    /// Reported to the `progress` callback of a download, in order.
    pub chunks: Vec<DownloadProgress>,
    /// Called as each of `DownloadUpdate`, `SaveWindowState` and `InstallUpdate` happens (after it
    /// is recorded): a test starts work in the middle of an install, or looks at the gate.
    pub on_call: Option<OnCall>,
}

/// What an [`UpdaterScript`] calls as an update call happens.
pub(crate) type OnCall = Arc<dyn Fn(&HostCall) + Send + Sync>;

impl Default for UpdaterScript {
    fn default() -> Self {
        Self {
            check: Ok(UpdateCheck::UpToDate),
            download: Ok(()),
            install: Ok(()),
            chunks: Vec::new(),
            on_call: None,
        }
    }
}

impl RecordingHost {
    pub(crate) fn calls(&self) -> Vec<HostCall> {
        self.calls.lock().unwrap().clone()
    }

    pub(crate) fn fail_with(&self, error: HostError) {
        *self.failure.lock().unwrap() = Some(error);
    }

    pub(crate) fn set_picked(&self, paths: Vec<String>) {
        *self.picked.lock().unwrap() = paths;
    }

    /// What `window_chrome` answers from now on.
    pub(crate) fn set_chrome(&self, chrome: WindowChrome) {
        *self.chrome.lock().unwrap() = Some(chrome);
    }

    /// Be the preview window of `panel_id`: report `event` as its page or its frame would.
    pub(crate) fn fire_preview(&self, panel_id: &str, event: PreviewEvent) {
        let events = self.preview_events.lock().unwrap().get(panel_id).cloned();
        events.expect("a preview is open")(event);
    }

    /// Give the host an updater that answers as `script` says.
    pub(crate) fn set_updater(&self, script: UpdaterScript) {
        *self.updater.lock().unwrap() = Some(script);
    }

    /// The fake secret store, so a test can look at what was written or make it refuse.
    pub(crate) fn credentials(&self) -> &crate::credential_store::FakeCredentialStore {
        &self.credentials
    }

    /// Give the host an `aib` command in this state; install and uninstall then flip `installed`.
    pub(crate) fn set_aib_command(&self, state: AibCommand) {
        *self.aib_command.lock().unwrap() = Some(state);
    }

    /// Record `call`, then set the command's `installed` as it says, when this host has one.
    fn change_aib_command(&self, call: HostCall, installed: bool) -> HostResult<AibCommand> {
        self.record(call)?;
        let mut state = self.aib_command.lock().unwrap();
        let state = state
            .as_mut()
            .ok_or_else(|| HostError::Rejected(crate::host::NO_AIB_COMMAND.into()))?;
        state.installed = installed;
        Ok(state.clone())
    }

    fn updater_script(&self) -> Option<UpdaterScript> {
        self.updater.lock().unwrap().clone()
    }

    /// Tell the script's `on_call` that `call` happened.
    fn notify(&self, call: &HostCall) {
        if let Some(on_call) = self.updater_script().and_then(|script| script.on_call) {
            on_call(call);
        }
    }

    fn record(&self, call: HostCall) -> HostResult<()> {
        self.calls.lock().unwrap().push(call);
        match self.failure.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[async_trait]
impl Host for RecordingHost {
    async fn open_file(
        &self,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        working_dir: Option<&str>,
    ) -> HostResult<()> {
        self.record(HostCall::OpenFile(
            path.into(),
            line,
            column,
            working_dir.map(Into::into),
        ))
    }

    async fn open_diff_window(
        &self,
        tool_use_id: &str,
        working_dir: Option<&str>,
    ) -> HostResult<()> {
        self.record(HostCall::OpenDiffWindow(
            tool_use_id.into(),
            working_dir.map(Into::into),
        ))
    }

    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()> {
        self.record(HostCall::CloseDiffWindow(tool_use_id.into()))
    }

    async fn watch_file(&self, path: PathBuf, _on_changed: FileChanged) -> HostResult<WatchHandle> {
        self.record(HostCall::WatchFile(path))?;
        Ok(WatchHandle::inert())
    }

    async fn open_new_window(&self, working_dir: Option<&str>) -> HostResult<()> {
        self.record(HostCall::OpenNewWindow(working_dir.map(Into::into)))
    }

    async fn open_session(&self, session_id: &str, working_dir: Option<&str>) -> HostResult<()> {
        self.record(HostCall::OpenSession(
            session_id.into(),
            working_dir.map(Into::into),
        ))
    }

    async fn set_window_title(&self, panel_id: &str, name: &str) -> HostResult<()> {
        self.record(HostCall::SetWindowTitle(panel_id.into(), name.into()))
    }

    async fn open_settings(&self, working_dir: Option<&str>, path: Option<&str>) -> HostResult<()> {
        self.record(HostCall::OpenSettings(
            working_dir.map(Into::into),
            path.map(Into::into),
        ))
    }

    async fn open_terminal(&self, working_dir: &str) -> HostResult<()> {
        self.record(HostCall::OpenTerminal(working_dir.into()))
    }

    async fn open_devtools(&self, panel_id: Option<&str>) -> HostResult<()> {
        self.record(HostCall::OpenDevtools(panel_id.map(Into::into)))
    }

    async fn window_chrome(&self, panel_id: &str) -> HostResult<WindowChrome> {
        self.record(HostCall::WindowChrome(panel_id.into()))?;
        Ok(self.chrome.lock().unwrap().unwrap_or(WindowChrome {
            decorated: true,
            maximized: false,
        }))
    }

    async fn window_minimize(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::WindowMinimize(panel_id.into()))
    }

    async fn window_toggle_maximize(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::WindowToggleMaximize(panel_id.into()))
    }

    async fn window_close(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::WindowClose(panel_id.into()))
    }

    async fn window_start_dragging(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::WindowStartDragging(panel_id.into()))
    }

    async fn window_ready(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::WindowReady(panel_id.into()))
    }

    async fn set_window_theme(&self, panel_id: &str, theme: WindowTheme) -> HostResult<()> {
        self.record(HostCall::SetWindowTheme(panel_id.into(), theme))
    }

    async fn set_taskbar_state(&self, panel_id: &str, state: TaskbarState) -> HostResult<()> {
        self.record(HostCall::SetTaskbarState(panel_id.into(), state))
    }

    async fn reveal_path(&self, path: &str) -> HostResult<()> {
        self.record(HostCall::RevealPath(path.into()))
    }

    async fn open_url(&self, url: &str) -> HostResult<()> {
        self.record(HostCall::OpenUrl(url.into()))
    }

    async fn open_page(&self, path: &str) -> HostResult<()> {
        self.record(HostCall::OpenPage(path.into()))
    }

    async fn pick_files(&self, mode: PickMode, multiple: bool) -> HostResult<Vec<String>> {
        self.record(HostCall::PickFiles(mode, multiple))?;
        Ok(self.picked.lock().unwrap().clone())
    }

    /// Answers the first of `set_picked`, as a dialog that picks one path does.
    async fn pick_save_path(&self, file_name: &str) -> HostResult<Option<String>> {
        self.record(HostCall::PickSavePath(file_name.into()))?;
        Ok(self.picked.lock().unwrap().first().cloned())
    }

    async fn show_notification(
        &self,
        title: &str,
        body: &str,
        session_id: Option<&str>,
    ) -> HostResult<()> {
        self.record(HostCall::ShowNotification(
            title.into(),
            body.into(),
            session_id.map(Into::into),
        ))
    }

    async fn start_remote_listener(
        &self,
        address: std::net::SocketAddr,
    ) -> HostResult<std::net::SocketAddr> {
        self.record(HostCall::StartRemoteListener(address))?;
        Ok(address)
    }

    async fn stop_remote_listener(&self) -> HostResult<()> {
        // Stopping has nothing to fail at; `fail_with` is about the listener that starts.
        let _ = self.record(HostCall::StopRemoteListener);
        Ok(())
    }

    async fn save_window_state(&self) -> HostResult<()> {
        let recorded = self.record(HostCall::SaveWindowState);
        self.notify(&HostCall::SaveWindowState);
        recorded
    }

    async fn open_preview(
        &self,
        panel_id: &str,
        url: &str,
        on_event: PreviewEvents,
    ) -> HostResult<()> {
        self.record(HostCall::OpenPreview(panel_id.into(), url.into()))?;
        self.preview_events
            .lock()
            .unwrap()
            .entry(panel_id.into())
            .or_insert(on_event);
        Ok(())
    }

    async fn set_preview_picking(&self, panel_id: &str, on: bool) -> HostResult<()> {
        self.record(HostCall::SetPreviewPicking(panel_id.into(), on))
    }

    async fn close_preview(&self, panel_id: &str) -> HostResult<()> {
        self.record(HostCall::ClosePreview(panel_id.into()))
    }

    async fn set_preview_bounds(
        &self,
        panel_id: &str,
        bounds: Option<crate::host::PreviewBounds>,
    ) -> HostResult<()> {
        self.record(HostCall::SetPreviewBounds(
            panel_id.into(),
            bounds.map(|b| [b.x, b.y, b.width, b.height].map(|n| n.round() as i64)),
        ))
    }

    fn updates_configured(&self) -> bool {
        self.updater_script().is_some()
    }

    async fn check_update(&self, channel: UpdateChannel) -> HostResult<UpdateCheck> {
        self.calls.lock().unwrap().push(match channel {
            UpdateChannel::Stable => HostCall::CheckUpdate,
            UpdateChannel::Beta => HostCall::CheckBetaUpdate,
        });
        match self.updater_script() {
            Some(script) => script.check,
            None => Ok(UpdateCheck::NotConfigured),
        }
    }

    async fn download_update(&self, progress: UpdateProgress) -> HostResult<()> {
        self.calls.lock().unwrap().push(HostCall::DownloadUpdate);
        self.notify(&HostCall::DownloadUpdate);
        let script = self
            .updater_script()
            .ok_or_else(|| HostError::Rejected(crate::host::UPDATES_NOT_CONFIGURED.into()))?;
        for chunk in script.chunks {
            progress(chunk);
        }
        script.download
    }

    async fn install_update(&self) -> HostResult<()> {
        self.calls.lock().unwrap().push(HostCall::InstallUpdate);
        self.notify(&HostCall::InstallUpdate);
        self.updater_script()
            .ok_or_else(|| HostError::Rejected(crate::host::UPDATES_NOT_CONFIGURED.into()))?
            .install
    }

    fn set_keep_awake(&self, awake: Awake) {
        self.calls
            .lock()
            .unwrap()
            .push(HostCall::SetKeepAwake(awake));
    }

    fn show_badge(&self, count: u64) {
        self.calls.lock().unwrap().push(HostCall::ShowBadge(count));
    }

    fn credential_store(&self) -> Arc<dyn crate::credential_store::CredentialStore> {
        self.credentials.clone()
    }

    async fn aib_command(&self) -> HostResult<AibCommand> {
        Ok(self.aib_command.lock().unwrap().clone().unwrap_or_default())
    }

    async fn starts_with_system(&self) -> HostResult<Option<bool>> {
        Ok(Some(self.starts_with_system.load(Ordering::Relaxed)))
    }

    async fn set_starts_with_system(&self, on: bool) -> HostResult<()> {
        self.starts_with_system.store(on, Ordering::Relaxed);
        Ok(())
    }

    async fn install_aib_command(&self) -> HostResult<AibCommand> {
        self.change_aib_command(HostCall::InstallAibCommand, true)
    }

    async fn uninstall_aib_command(&self) -> HostResult<AibCommand> {
        self.change_aib_command(HostCall::UninstallAibCommand, false)
    }
}

/// A bug report mailer that keeps every mail it was given and sends none.
#[derive(Default)]
pub(crate) struct RecordingMailer {
    mails: Mutex<Vec<crate::bug_report::Mail>>,
    failure: Mutex<Option<crate::bug_report::Failure>>,
}

impl RecordingMailer {
    /// The mails it was given, oldest first.
    pub(crate) fn mails(&self) -> Vec<crate::bug_report::Mail> {
        self.mails.lock().unwrap().clone()
    }

    /// Answer the next sends with `failure`, as Outlook would when it does not send.
    pub(crate) fn fail_with(&self, failure: crate::bug_report::Failure) {
        *self.failure.lock().unwrap() = Some(failure);
    }
}

#[async_trait]
impl crate::bug_report::Mailer for RecordingMailer {
    async fn send(
        &self,
        mail: crate::bug_report::Mail,
    ) -> Result<crate::bug_report::Sent, crate::bug_report::Failure> {
        self.mails.lock().unwrap().push(mail);
        match self.failure.lock().unwrap().clone() {
            Some(failure) => Err(failure),
            None => Ok(crate::bug_report::Sent::default()),
        }
    }
}

/// Services over a temporary home directory, with a recording sink, host and bug report mailer.
pub(crate) struct TestRig {
    _dir: Option<tempfile::TempDir>,
    root: PathBuf,
    pub(crate) paths: Paths,
    pub(crate) sink: Arc<RecordingSink>,
    pub(crate) host: Arc<RecordingHost>,
    pub(crate) mailer: Arc<RecordingMailer>,
    pub(crate) services: Arc<Services>,
}

impl TestRig {
    /// Must be called inside a Tokio runtime (the services spawn their watcher onto it).
    pub(crate) fn new() -> Self {
        Self::new_with(|_| {})
    }

    /// The same, with `edit` changing the services first (a probe or the user environment swapped
    /// for a fake). Once a rig exists the idle compactor holds a weak reference to its services, so
    /// `Arc::get_mut` on them fails: this is the one place a test can still change them.
    pub(crate) fn new_with(edit: impl FnOnce(&mut Services)) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().to_path_buf();
        Self {
            _dir: Some(dir),
            ..Self::at_with(root, edit)
        }
    }

    /// The same over a folder the caller keeps, so that one process can go on where another stopped.
    pub(crate) fn at(root: PathBuf) -> Self {
        Self::at_with(root, |_| {})
    }

    fn at_with(root: PathBuf, edit: impl FnOnce(&mut Services)) -> Self {
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths::new(&home);
        let sink = Arc::new(RecordingSink::default());
        let host = Arc::new(RecordingHost::default());
        // No Windows registry in a test: a restart of the core reads the user environment again.
        let mut services = Services::with_user_env(
            paths.clone(),
            host.clone(),
            sink.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
            crate::chat::ChatConfig::default(),
            Arc::new(crate::user_env::UserEnv::unsupported()),
        );
        // Never a real mail from a test: Outlook is replaced before anything can hold the services.
        let mailer = Arc::new(RecordingMailer::default());
        let unshared = Arc::get_mut(&mut services).expect("services are not shared yet");
        unshared.bug_report_mailer = mailer.clone();
        // Nor a read of the inbox of whoever runs the tests.
        unshared.mail = Arc::new(crate::mail::Mail::new(
            &paths,
            Arc::new(crate::mail::tests::NoInbox),
        ));
        edit(unshared);
        // What `Services::start` sets, which a test does not run. Last: from here on the services
        // are shared.
        services.set_idle_compactor();
        Self {
            _dir: None,
            root,
            paths,
            sink,
            host,
            mailer,
            services,
        }
    }

    /// A router with every handler this build registers.
    pub(crate) fn router(&self) -> Arc<Router> {
        let mut router = Router::new(self.services.clone());
        crate::handlers::register_all(&mut router);
        Arc::new(router)
    }

    /// The `cliPath` of the global settings. A project's own `cliPath` is ignored (a project cannot
    /// name a program for the app to run), so this is the only way a test chooses the CLI.
    pub(crate) fn set_cli_path(&self, cli: &str) {
        std::fs::create_dir_all(self.paths.data_dir()).unwrap();
        // Computer use is on by default and the sandbox off; a test that is not about them keeps
        // the screen out of its requests and its commands in the sandbox, as they were.
        std::fs::write(
            self.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, computerUse: false, commandSandbox: true }};\n",
                serde_json::to_string(cli).unwrap()
            ),
        )
        .unwrap();
    }

    /// A project folder (with `.ai-bridge` and `.claude` inside) under the rig's temp directory.
    pub(crate) fn project_dir(&self, name: &str) -> String {
        let dir = self.root.join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        dir.display().to_string()
    }
}

/// An inbound message as the webview sends it.
pub(crate) fn envelope(kind: &str, request_id: Option<&str>, payload: Value) -> Envelope {
    let mut message = serde_json::json!({ "type": kind, "payload": payload });
    if let Some(id) = request_id {
        message["requestId"] = id.into();
    }
    Envelope::from_value(message).expect("a valid envelope")
}
