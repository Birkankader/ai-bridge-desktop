//! Updating AI Bridge itself: asking the update feed, telling the windows, and installing.
//!
//! The environment-specific half lives behind the [`Host`]: what the feed is, how a download is
//! verified, how the installer is started. The core keeps what is the same everywhere:
//!
//! * [`AppUpdates::check`]: one place that asks the host, remembers what it found and announces it
//!   to every window (`UPDATE_AVAILABLE`);
//! * the start-up check ([`AppUpdates::spawn_startup_check`]): once, about
//!   [`STARTUP_CHECK_DELAY`] after the start, when the global setting `checkForUpdatesOnStart` is on
//!   and the host has an updater. A check that fails is logged and goes no further;
//! * the automatic install ([`auto`]): with the global setting `autoInstallUpdates` on (the default)
//!   the app installs the update itself once nobody has used it and nothing has run for a quarter of
//!   an hour, and asks the feed again every few hours while it runs;
//! * [`start_install`]: nothing downloads until a window asks, or the automatic install finds the app
//!   idle. The install then runs in this order, and the order is the point of it:
//!     1. refuse while work is running that the installer would cut off (`busy`, see
//!        [`busy_reason`]): a reply is streaming or a turn is queued, a CLI update, a harness install,
//!        an MCP sign-in, a file rewind or a write to the CLI's MCP configuration is running. Running
//!        background tasks (of a CLI, or of the built-in agent's `run_command`) refuse too, **unless**
//!        the window said `allowBackgroundTasks` (its "Install anyway"): a dev server can run for ever,
//!        so they are for the user to give up, and the six others never are. The automatic install
//!        never gives them up;
//!     2. download and verify, with `UPDATE_PROGRESS` to every window. The app is untouched, so a
//!        failure here costs nothing;
//!     3. raise the installing gate ([`InstallGate`]), **then** look again for work that started
//!        meanwhile (`busy` again, the gate is lowered, the download is kept; an automatic install
//!        also stops here when the person came back while it downloaded or work only it waits for
//!        started, and says `postponed` instead of `busy`). The gate goes first:
//!        from then on `SEND_MESSAGE`, `PREWARM_SESSION`, `CREATE_SESSION`, `UPDATE_CLI`,
//!        `INSTALL_HARNESS`, `REWIND_CODE`, an MCP sign-in, an MCP `add-json`, `remove` or `logout` and
//!        the delivery of a scheduled message are refused, and so is a `SEND_CONTROL_REQUEST` that would
//!        start a CLI or is not a change of state (the side question), so nothing the installer
//!        would cut off can start between this look
//!        and the installer (see the `gate` module for why there is no gap, and for the one start it
//!        cannot close: an idle CLI of a prewarm);
//!     4. end every `claude` the app started, cleanly ([`Services::restart_core`]), and with them
//!        the background tasks they were running;
//!     5. have the host write down which windows are open (`Host::save_window_state`), because the
//!        installer ends the process without the exit path, and the windows come back when the new
//!        version starts;
//!     6. hand over to the installer, which restarts the app. An installer that cannot start lowers
//!        the gate again.
//!
//!   Steps 2 to 6 are one task, and it is covered by an [`InstallGuard`]: a panic in any of them
//!   (`restart_core`, the host's `save_window_state`, a broadcast) lowers the gate, clears the
//!   install and tells the windows it `failed`, instead of leaving every send refused until the app is
//!   restarted. The guard is built in [`start_install`], at the moment `installing` is set and before
//!   the task is spawned, and moved into the task, so a task that is dropped before its first poll
//!   (the runtime shutting down) does not leave `installing` set either.
//!
//!   Step 4 is [`Services::restart_core`] and not [`Services::shutdown_all`]: the installer ends the
//!   process without the exit path running, so the CLIs have to be gone first, but `shutdown_all`
//!   closes the queue for the rest of the run. If the installer then cannot start (a virus scanner
//!   held the file, say), the app has to be able to carry on; a session simply resumes with
//!   `--resume` at its next message.
//!
//! The global setting `updateChannel` says which feed a check reads: `stable` (the default, the
//! public feed and nothing else) or `beta` ([`newest_of_channels`]). A save of it withdraws what the
//! other channel had on offer and asks again ([`AppUpdates::channel_changed`]).
//!
//! Pushes (payload fields are the webview's contract, `webview/src/shared/app-update.ts`):
//!
//! * `UPDATE_AVAILABLE` `{ version, currentVersion, notes?, date? }`;
//! * `UPDATE_CHECKED` `{ checkedAt, checkError? }`: a check ended, whoever asked for it;
//! * `UPDATE_WITHDRAWN` `{}`: the channel changed, so what was on offer no longer is;
//! * `UPDATE_PROGRESS` `{ downloaded, total? }` while downloading, then `{ phase: 'installing' }`;
//!   a stop on the way is `{ phase: 'busy', reason, count? }` (work started meanwhile: the reason is
//!   the one of the `INSTALL_UPDATE` answer), `{ phase: 'postponed' }` (an automatic install that
//!   gave way: the update is on offer again, nothing failed) or `{ phase: 'failed', error }`.

pub mod auto;
mod gate;

pub use auto::{AutoStep, Work, AUTO_INSTALL_KEY};
pub use gate::{
    refusal_fields, GateSlot, GatedRun, GatedRuns, InstallGate, OwnedGatedRun, INSTALLING,
    UPDATE_INSTALLING_REASON,
};

use crate::host::{DownloadProgress, Host, UpdateChannel, UpdateCheck, UpdateInfo, UpdateProgress};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use crate::services::Services;
use crate::settings::AppSettings;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

#[cfg(test)]
mod tests;

/// The global setting that switches the start-up check off. On unless the user turned it off.
pub const CHECK_ON_START_KEY: &str = "checkForUpdatesOnStart";

/// The global setting that picks the feed: `stable` unless it says `beta`.
pub const UPDATE_CHANNEL_KEY: &str = "updateChannel";

/// How long after the start the one automatic check waits, so it never competes with the window
/// opening and the first chat.
pub const STARTUP_CHECK_DELAY: Duration = Duration::from_secs(15);

/// A download reports every chunk; a window gets at most one `UPDATE_PROGRESS` per this long
/// (and always the last one).
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Why an install waits: the work that it would cut off. This is the `reason` of the `busy`
/// answer of `INSTALL_UPDATE` and of the `busy` phase of `UPDATE_PROGRESS`; the webview names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyReason {
    /// A reply is streaming, or a turn is waiting or running.
    Reply,
    /// The CLI is being updated (`npm install -g`).
    CliUpdate,
    /// A harness is being installed (`npm install` into the app's own folder).
    HarnessInstall,
    /// An MCP server sign-in is waiting for the person.
    McpSignIn,
    /// Files are being restored (`REWIND_CODE`): the CLI that is writing them back would be cut
    /// off half way. Like the others above, never given up.
    Rewind,
    /// An MCP server setting is being saved (`claude mcp add-json`, `remove` or `logout` writes
    /// the CLI's configuration): the CLI would be cut off in the middle of the write. Like the
    /// others above, never given up.
    McpConfig,
    /// This many background tasks are running: those of the CLIs and the built-in agent's
    /// background commands. The only reason that can be given up: `allowBackgroundTasks` on the
    /// request.
    BackgroundTasks(usize),
}

impl BusyReason {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::CliUpdate => "cliUpdate",
            Self::HarnessInstall => "harnessInstall",
            Self::McpSignIn => "mcpSignIn",
            Self::Rewind => "rewind",
            Self::McpConfig => "mcpConfig",
            Self::BackgroundTasks(_) => "backgroundTasks",
        }
    }

    /// Put `reason` (and `count` for background tasks) into an answer or a push.
    pub fn put_into(self, fields: &mut Map<String, Value>) {
        fields.insert("reason".into(), self.as_str().into());
        if let Self::BackgroundTasks(count) = self {
            fields.insert("count".into(), count.into());
        }
    }
}

/// What [`start_install`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStart {
    /// The install runs now; its progress follows as `UPDATE_PROGRESS`.
    Started,
    /// An install is already running. There is nothing more to start.
    AlreadyRunning,
    /// Work is running that the installer would cut off. Nothing was done.
    Busy(BusyReason),
    /// No check has found an update, so there is nothing to install.
    NothingToInstall,
    /// This build has no update feed.
    NotConfigured,
}

/// Who started an install, and what that changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A window's click. `allow_background_tasks` is its "Install anyway".
    Manual { allow_background_tasks: bool },
    /// The automatic install, which found the app idle at `since`. It never gives background
    /// tasks up, and at its last look it also gives way to the person and to the work only it waits
    /// for ([`auto::work_in_the_way`]).
    Automatic { since: Instant },
}

impl Mode {
    fn allow_background_tasks(self) -> bool {
        matches!(
            self,
            Self::Manual {
                allow_background_tasks: true
            }
        )
    }
}

/// How the last check of this run ended, whoever asked for it: a window, the start or the automatic
/// install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCheck {
    /// When, in milliseconds since 1970.
    pub at: i64,
    /// Why the feed could not be read; `None` when it answered.
    pub error: Option<String>,
}

#[derive(Default)]
struct State {
    /// What the last check found, until a later check finds nothing newer.
    announced: Option<UpdateInfo>,
    /// `None` until the feed was asked in this run.
    last_check: Option<LastCheck>,
    /// An install has begun and has not failed.
    installing: bool,
}

pub struct AppUpdates {
    host: Arc<dyn Host>,
    sink: Arc<dyn Sink>,
    settings: Arc<AppSettings>,
    state: Mutex<State>,
    /// The clocks of the automatic install: the person's last use, the last work, the last check.
    clocks: Mutex<auto::Clocks>,
    /// One question to the feeds at a time, so that the answer of the channel the user just left
    /// cannot land after the answer of the one they chose.
    checking: tokio::sync::Mutex<()>,
    /// Whether the installing gate was up each time the last look for work was made (tests pin that
    /// the gate goes up before the look).
    #[cfg(test)]
    gate_at_final_check: Mutex<Vec<bool>>,
}

impl AppUpdates {
    pub fn new(host: Arc<dyn Host>, sink: Arc<dyn Sink>, settings: Arc<AppSettings>) -> Self {
        Self {
            host,
            sink,
            settings,
            state: Mutex::new(State::default()),
            clocks: Mutex::new(auto::Clocks::new(Instant::now())),
            checking: tokio::sync::Mutex::new(()),
            #[cfg(test)]
            gate_at_final_check: Mutex::new(Vec::new()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn clocks(&self) -> MutexGuard<'_, auto::Clocks> {
        self.clocks.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A window reported that the person used it (`REPORT_USER_ACTIVITY`): an automatic install
    /// waits a full quiet period from now, and one that is downloading gives way at its last look.
    pub fn note_use(&self) {
        self.note_use_at(Instant::now());
    }

    pub(crate) fn note_use_at(&self, at: Instant) {
        let mut clocks = self.clocks();
        clocks.used = clocks.used.max(at);
    }

    /// An install has begun and has not stopped.
    pub fn is_installing(&self) -> bool {
        self.state().installing
    }

    /// Whether the host has an updater at all (offline; About shows it).
    pub fn configured(&self) -> bool {
        self.host.updates_configured()
    }

    /// The update the last check found, if it found one.
    pub fn announced(&self) -> Option<UpdateInfo> {
        self.state().announced.clone()
    }

    /// What a window that asks without asking the feed (`CHECK_FOR_UPDATE { cached }`) is told:
    /// the update the last check found, else that there is none to offer.
    pub fn remembered(&self) -> UpdateCheck {
        if !self.configured() {
            return UpdateCheck::NotConfigured;
        }
        match self.announced() {
            Some(info) => UpdateCheck::Available(info),
            None => UpdateCheck::UpToDate,
        }
    }

    /// How the last check ended. [`remembered`](Self::remembered) alone cannot say: it is "nothing
    /// to offer" after a check that found nothing, after one that failed and before the first one.
    pub fn last_check(&self) -> Option<LastCheck> {
        self.state().last_check.clone()
    }

    /// Ask the feed. An update that exists is remembered and announced to every window, whoever
    /// asked, so a manual check from Settings also raises the banner in the other windows. Every
    /// window is also told that a check ended (`UPDATE_CHECKED`), because most are made by none.
    /// `Err` carries the text for the window; it is also the failure of a check that cannot be made.
    pub async fn check(&self) -> Result<UpdateCheck, String> {
        if self.state().installing {
            return Err(INSTALLING.to_owned());
        }
        let _one_at_a_time = self.checking.lock().await;
        // Any question counts, a failed one too: the automatic install's next is RECHECK_EVERY on.
        {
            let mut clocks = self.clocks();
            clocks.checked = clocks.checked.max(Instant::now());
        }
        let channel = self.channel().await;
        let found = self
            .host
            .check_update(channel)
            .await
            .map_err(|error| error.to_string());
        let error = match &found {
            Ok(UpdateCheck::Available(info)) => {
                self.state().announced = Some(info.clone());
                self.broadcast(MessageType::UPDATE_AVAILABLE, info_fields(info));
                None
            }
            Ok(UpdateCheck::UpToDate) => {
                self.state().announced = None;
                None
            }
            // Nobody was asked, so no check ended.
            Ok(UpdateCheck::NotConfigured) => {
                self.state().announced = None;
                return found;
            }
            // What an earlier check found stays on offer.
            Err(error) => Some(error.clone()),
        };
        // After the offer, so that no window calls the app up to date in between.
        let last = LastCheck {
            at: crate::time::now_millis(),
            error,
        };
        let fields = last_check_fields(&last);
        self.state().last_check = Some(last);
        self.broadcast(MessageType::UPDATE_CHECKED, fields);
        found
    }

    /// `updateChannel` from the global settings.
    async fn channel(&self) -> UpdateChannel {
        let settings = self.settings.read_file().await;
        UpdateChannel::parse(settings.get(UPDATE_CHANNEL_KEY).and_then(Value::as_str))
    }

    /// The user saved another channel: what the old one had on offer is no longer on offer, in any
    /// window, and the new one is asked now. A check that fails costs nothing: Settings shows the
    /// reason. An install that has begun goes on with what it has.
    pub fn channel_changed(self: &Arc<Self>) -> JoinHandle<()> {
        let updates = Arc::clone(self);
        tokio::spawn(async move {
            {
                let _one_at_a_time = updates.checking.lock().await;
                let withdrawn = {
                    let mut state = updates.state();
                    !state.installing && state.announced.take().is_some()
                };
                if withdrawn {
                    updates.broadcast(MessageType::UPDATE_WITHDRAWN, Map::new());
                }
            }
            if !updates.configured() {
                return;
            }
            if let Err(error) = updates.check().await {
                tracing::warn!(%error, "the update check after a change of channel failed");
            }
        })
    }

    /// The one automatic check of a run, after `delay`. Start it from [`Services::start`]; the
    /// returned handle is for tests, which wait for it.
    pub fn spawn_startup_check(self: &Arc<Self>, delay: Duration) -> JoinHandle<()> {
        let updates = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            updates.check_on_start().await;
        })
    }

    async fn check_on_start(&self) {
        if !self.configured() {
            tracing::debug!("no update feed in this build, so no start-up check");
            return;
        }
        if !self.check_on_start_enabled().await {
            tracing::debug!("the start-up update check is switched off");
            return;
        }
        match self.check().await {
            Ok(UpdateCheck::Available(info)) => {
                tracing::info!(version = %info.version, "an update is available");
            }
            Ok(_) => tracing::debug!("AI Bridge is up to date"),
            // Interrupts nobody: the next start tries again, and Settings shows the reason.
            Err(error) => tracing::warn!(%error, "the start-up update check failed"),
        }
    }

    /// `checkForUpdatesOnStart` from the global settings; anything but `false` means on.
    async fn check_on_start_enabled(&self) -> bool {
        let settings = self.settings.read_file().await;
        settings.get(CHECK_ON_START_KEY) != Some(&Value::Bool(false))
    }

    fn broadcast(&self, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self.sink.broadcast(Envelope::broadcast(kind, payload)) {
            tracing::warn!(%error, "could not broadcast an update message");
        }
    }

    /// An `UPDATE_PROGRESS` that is not a download figure.
    fn broadcast_phase(&self, phase: &str, error: Option<&str>) {
        let mut payload = Map::new();
        payload.insert("phase".into(), phase.into());
        if let Some(error) = error {
            payload.insert("error".into(), error.into());
        }
        self.broadcast(MessageType::UPDATE_PROGRESS, payload);
    }

    /// The `busy` phase of `UPDATE_PROGRESS`: an install that was under way stopped for `reason`.
    fn broadcast_busy(&self, reason: BusyReason) {
        let mut payload = Map::new();
        payload.insert("phase".into(), "busy".into());
        reason.put_into(&mut payload);
        self.broadcast(MessageType::UPDATE_PROGRESS, payload);
    }

    /// The `progress` callback of a download: one `UPDATE_PROGRESS` per [`PROGRESS_INTERVAL`].
    fn progress_callback(self: &Arc<Self>) -> UpdateProgress {
        let updates = Arc::clone(self);
        let throttle = Mutex::new(Throttle::default());
        Arc::new(move |progress| {
            let admitted = throttle
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .admit(Instant::now(), progress);
            if admitted {
                updates.broadcast(MessageType::UPDATE_PROGRESS, progress_fields(progress));
            }
        })
    }

    /// Steps 2 to 6 of the install (see the module docs). `Ok` is reached only by a host whose
    /// installer returns; the real one ends the process.
    async fn download_and_install(
        self: &Arc<Self>,
        services: &Services,
        mode: Mode,
    ) -> Result<(), Stop> {
        self.host
            .download_update(self.progress_callback())
            .await
            .map_err(|error| Stop::Failed(error.to_string()))?;
        // Work may have started while the download ran. The gate goes up first and the look comes
        // after it, so nothing can start between the two (see the `gate` module). The bytes stay
        // with the host, so the next try does not download again.
        services.install_gate.raise();
        #[cfg(test)]
        self.gate_at_final_check
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(services.install_gate.is_up());
        if let Some(stop) = self.last_look(services, mode).await {
            services.install_gate.lower();
            return Err(stop);
        }
        self.broadcast_phase("installing", None);
        services.restart_core().await;
        // The installer ends the process without the exit path, so this is the last chance to
        // write the windows down. A host that cannot costs the save, not the update.
        if let Err(error) = self.host.save_window_state().await {
            tracing::warn!(%error, "the windows could not be saved before the install");
        }
        let installed = self.host.install_update().await;
        if installed.is_err() {
            // The install does not go ahead: the app carries on, and so must its work, the goals
            // the restart above left working included.
            services.install_gate.lower();
            services.resume_goals().await;
        }
        installed.map_err(|error| Stop::Failed(error.to_string()))
    }

    /// The look of step 3, with the gate up: why the install must not go on, if anything says so.
    /// A click waits for [`busy_reason`]; the automatic install gives way, quietly, to that, to the
    /// work only it waits for, and to the person, if they used a window since it began.
    async fn last_look(&self, services: &Services, mode: Mode) -> Option<Stop> {
        match mode {
            Mode::Manual { .. } => {
                busy_reason(services, mode.allow_background_tasks()).map(Stop::Busy)
            }
            Mode::Automatic { since } => {
                if let Some(work) = auto::work_in_the_way(services).await {
                    self.clocks().worked = Instant::now();
                    return Some(Stop::Postponed(format!("{work:?}")));
                }
                if self.clocks().used > since {
                    return Some(Stop::Postponed("the person came back".into()));
                }
                None
            }
        }
    }
}

/// Why an install stopped before the installer took over.
enum Stop {
    Busy(BusyReason),
    /// An automatic install gave way (to the person, or to work); the text is for the log.
    Postponed(String),
    Failed(String),
}

/// What the windows are told when a panic ended the install (see [`InstallGuard`]).
const INSTALL_PANICKED: &str = "An internal error stopped the install.";

/// Puts the app back to where it was if the task of an install ends without an answer.
///
/// [`AppUpdates::download_and_install`] has three ways to end that [`start_install`] answers: the
/// hand-over to the installer (`Ok`), work that turned up (`Busy`) and a failure (`Failed`). A panic
/// (in `restart_core`, in the host's `save_window_state`, in a broadcast) is a fourth way that
/// nothing answers: tokio catches it in the task, and without this guard the gate that was raised
/// stays up and `installing` stays set, so every send, prewarm, CLI update, harness install and MCP
/// sign-in is turned away with "An update is being installed." until the app is restarted, and the
/// banner stays at "installing".
///
/// So the guard is made in [`start_install`], where `installing` is set and before the task is
/// spawned, and moved into the task; it is [`InstallGuard::disarm`]ed as soon as
/// `download_and_install` returns, whatever it returns: the hand-over keeps the gate up on purpose,
/// and the other two have their own push, which the guard must not repeat. What is left is a panic
/// (or the task being dropped) in the middle of the steps: then it lowers the gate, clears
/// `installing` and tells every window the install `failed`, as an install that stopped for any
/// other reason does. A guard made inside the task would not cover a task that is dropped before its
/// first poll (a runtime that shuts down with the task still queued): the future would go away with
/// no guard ever built, and `installing` would stay set. Built before the spawn, it is a part of the
/// future, and goes with it.
struct InstallGuard {
    services: Arc<Services>,
    armed: bool,
}

impl InstallGuard {
    fn new(services: &Arc<Services>) -> Self {
        Self {
            services: Arc::clone(services),
            armed: true,
        }
    }

    /// The steps came back with an answer: the guard has nothing to do.
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for InstallGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        tracing::error!("the install was cut short by a panic; the gate is lowered again");
        let services = &self.services;
        services.install_gate.lower();
        services.app_updates.state().installing = false;
        // This runs while the panic unwinds: a second panic in here (a sink that panics, which may
        // be what started this) would abort the process. The gate is down and `installing` is
        // clear by now, so the push is the only thing that can be lost.
        let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            services
                .app_updates
                .broadcast_phase("failed", Some(INSTALL_PANICKED));
        }));
        if told.is_err() {
            tracing::error!("the windows could not be told that the install failed");
        }
    }
}

/// Begin the install of the update the last check found. The decision is made here and now;
/// everything slow follows on a task of its own (see the module docs for its steps).
/// `allow_background_tasks` is the window's "Install anyway": running background tasks of the CLIs
/// are then given up (the other reasons to wait never are).
pub fn start_install(services: &Arc<Services>, allow_background_tasks: bool) -> InstallStart {
    start(
        services,
        Mode::Manual {
            allow_background_tasks,
        },
    )
}

/// [`start_install`] for either kind of install (the automatic one calls it with
/// [`Mode::Automatic`]).
pub(crate) fn start(services: &Arc<Services>, mode: Mode) -> InstallStart {
    let updates = &services.app_updates;
    if !updates.configured() {
        return InstallStart::NotConfigured;
    }
    {
        let mut state = updates.state();
        if state.installing {
            return InstallStart::AlreadyRunning;
        }
        if state.announced.is_none() {
            return InstallStart::NothingToInstall;
        }
        if let Some(reason) = busy_reason(services, mode.allow_background_tasks()) {
            return InstallStart::Busy(reason);
        }
        state.installing = true;
    }
    // Before the spawn, and moved into the task: it must go with the future even if the future is
    // never polled (see [`InstallGuard`]).
    let mut guard = InstallGuard::new(services);
    let services = Arc::clone(services);
    tokio::spawn(async move {
        let updates = Arc::clone(&services.app_updates);
        let outcome = updates.download_and_install(&services, mode).await;
        // Back with an answer, so no panic ended the steps: what follows is the answer's own.
        guard.disarm();
        match outcome {
            // Only a host whose installer returns gets here. The process is going away; the
            // flag stays up so nothing else starts meanwhile.
            Ok(()) => {}
            Err(stop) => {
                updates.state().installing = false;
                match stop {
                    Stop::Busy(reason) => updates.broadcast_busy(reason),
                    Stop::Postponed(why) => {
                        tracing::info!(%why, "the automatic update install gave way");
                        updates.broadcast_phase("postponed", None);
                    }
                    Stop::Failed(error) => {
                        tracing::warn!(%error, ?mode, "installing the update failed");
                        if matches!(mode, Mode::Automatic { .. }) {
                            updates.clocks().failed = Some(Instant::now());
                        }
                        updates.broadcast_phase("failed", Some(&error));
                    }
                }
            }
        }
    });
    InstallStart::Started
}

/// The work that installing the app now would cut off, if any is running. Work that can never be
/// given up comes first:
///
/// * a reply is streaming, or a turn is waiting or running ([`BusyReason::Reply`]);
/// * the CLI is being updated (`npm install -g`, up to minutes): the installer ends the process, and
///   the package manager with it, which can leave a half-written global `claude`;
/// * a harness is being installed (`npm install` into the app's own folder);
/// * an MCP server sign-in is waiting for the person (its terminal would be cut off);
/// * a rewind is restoring files (`claude --rewind-files`, up to a minute): the installer would
///   leave the project half rewound;
/// * an MCP server setting is being saved (`claude mcp add-json`, `remove` or `logout`, up to 15 s):
///   the installer would cut the CLI off in the middle of writing its configuration;
/// * then, unless `allow_background_tasks`, background tasks that are still running: those of the
///   CLIs (`run_in_background` commands, backgrounded agents, workflows) and the built-in agent's
///   background commands (`run_command` with `background`). The install ends them. They do not make
///   an install wait by themselves, since a dev server never finishes; the person is told how many
///   and decides.
pub fn busy_reason(services: &Services, allow_background_tasks: bool) -> Option<BusyReason> {
    if let Some(reason) = unforceable_busy_reason(services) {
        return Some(reason);
    }
    if allow_background_tasks {
        return None;
    }
    match services.workflows.running_count() + services.native.processes.running_total() {
        0 => None,
        count => Some(BusyReason::BackgroundTasks(count)),
    }
}

/// Whether work is running that no "Install anyway" overrides: [`busy_reason`] without the
/// background tasks.
pub fn is_busy(services: &Services) -> bool {
    unforceable_busy_reason(services).is_some()
}

fn unforceable_busy_reason(services: &Services) -> Option<BusyReason> {
    if services.sessions.get_streaming_session_count() > 0
        || !services.tasks.limiter().snapshot().tasks.is_empty()
    {
        Some(BusyReason::Reply)
    } else if services.cli_update.is_updating() {
        Some(BusyReason::CliUpdate)
    } else if services.harness_installer.any_installing() {
        Some(BusyReason::HarnessInstall)
    } else if services.mcp.login.in_flight() > 0 {
        Some(BusyReason::McpSignIn)
    } else if services.native.mcp.operations.in_flight() > 0 {
        Some(BusyReason::McpConfig)
    } else if services.rewinds.in_flight() > 0 {
        Some(BusyReason::Rewind)
    } else if services.mcp.config_writes.in_flight() > 0 {
        Some(BusyReason::McpConfig)
    } else {
        None
    }
}

/// What a check of the beta channel offers, given what each feed answered: the newer of the two, so
/// that a stable release past the last beta still reaches the person. A feed that fails is logged and
/// the other one answers, so a beta feed that is missing or broken costs nothing; only both failing
/// is a failed check. A stable-channel check never comes here: it reads the public feed alone.
pub fn newest_of_channels<T, E: std::fmt::Display>(
    beta: Result<Option<T>, E>,
    stable: Result<Option<T>, E>,
    version: impl Fn(&T) -> &str,
) -> Result<Option<T>, E> {
    match (beta, stable) {
        (Err(error), stable) => {
            tracing::warn!(%error, "the beta update feed could not be read; answering from stable");
            stable
        }
        (Ok(beta), Err(error)) => {
            tracing::warn!(%error, "the stable update feed could not be read; answering from beta");
            Ok(beta)
        }
        (Ok(Some(beta)), Ok(Some(stable))) => {
            let beta_is_newer =
                crate::cli_update::plan::is_newer_version(version(&beta), version(&stable));
            Ok(Some(if beta_is_newer { beta } else { stable }))
        }
        (Ok(beta), Ok(stable)) => Ok(beta.or(stable)),
    }
}

/// The fields of `UPDATE_AVAILABLE`, and of the `CHECK_FOR_UPDATE` answer that found an update
/// (which adds `status` and `available`).
pub fn info_fields(info: &UpdateInfo) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("version".into(), info.version.clone().into());
    fields.insert("currentVersion".into(), info.current_version.clone().into());
    if let Some(notes) = &info.notes {
        fields.insert("notes".into(), notes.clone().into());
    }
    if let Some(date) = &info.date {
        fields.insert("date".into(), date.clone().into());
    }
    fields
}

/// The fields of `UPDATE_CHECKED`, which the answer of `CHECK_FOR_UPDATE { cached }` carries too.
pub fn last_check_fields(last: &LastCheck) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("checkedAt".into(), last.at.into());
    if let Some(error) = &last.error {
        fields.insert("checkError".into(), error.clone().into());
    }
    fields
}

/// The fields of an `UPDATE_PROGRESS` download figure.
fn progress_fields(progress: DownloadProgress) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("downloaded".into(), progress.downloaded.into());
    if let Some(total) = progress.total {
        fields.insert("total".into(), total.into());
    }
    fields
}

/// Lets a download figure through at most once per [`PROGRESS_INTERVAL`], and always the last.
#[derive(Default)]
struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    fn admit(&mut self, now: Instant, progress: DownloadProgress) -> bool {
        let finished = progress
            .total
            .is_some_and(|total| progress.downloaded >= total);
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= PROGRESS_INTERVAL);
        if due || finished {
            self.last = Some(now);
            true
        } else {
            false
        }
    }
}
