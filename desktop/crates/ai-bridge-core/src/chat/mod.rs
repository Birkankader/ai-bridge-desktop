//! The session driver: one `claude` CLI per session, stream-json in and out. This is R1a2 of ADR
//! section 6.1 and the heart of the chat.
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`argv`] | `claude-process.ts`: `buildClaudeArgs`, `buildCheckpointingEnv`, `isKnownInputMode`, `readReportedMode`, `needsRestartForMode` |
//! | [`ChatDriver`] (this file, `ensure`, `send`, `stream`, `process`) | `claude-process.ts`: `ensureClaudeProcess`, `restartClaudeSessionProcess`, `prewarmClaudeProcess`, the `send*ToProcess` family, the stream handler and the CLI's `close` handler; `claude.ts` (the part R1a1 did not move into `cli/context.rs`) |
//! | [`tool_uses`] | `trackToolUses` / `hasOpenToolUse` |
//! | [`after_turn`] | `features/afterTurn.ts` |
//! | [`last_recorded_send`] | `features/lastRecordedSend.ts` |
//! | [`context_budget`] | `features/context-budget.ts` (`CONTEXT_BUDGET`) |
//! | [`auth_diagnosis`] | `features/auth-diagnosis.ts` (`AUTH_ERROR_DIAGNOSIS`) |
//! | [`text_only`] | `features/text-only-models.ts` |
//! | [`win_bash_env`] | `win-job.ts` `utf8BashEnv` + `win-bash-env.sh` |
//! | [`wsl_cwd`] | `wsl-path.ts` `parseUncPath` / `toWslPath` / `resolveWslCwd` |
//! | [`tool_decision`] | `shared/tool-decision.ts` `buildUserDeclinedContent` |
//! | [`crate::recovery`] | `features/api-recovery.ts`, `features/auto-resume.ts`: the retry/compaction state machine the driver keeps in [`SessionState`] and runs through `recovery::driver` (R3d) |
//!
//! The message handlers are in `handlers/chat.rs`. The review side (the diff preview of a permission
//! request, the approval gate, the edited-file tracker) is [`crate::review`] (R2b); the driver owns
//! one [`Reviews`] and calls into it from the stream handler and from `TOOL_RESPONSE`, and
//! implements [`crate::review::ReviewLink`] (`review_link`) for what a review needs of it.
//!
//! # How a turn flows
//!
//! ```text
//! SEND_MESSAGE -> limiter.enqueue_user(work) -> work: ensure_claude_process -> send_message_to_process
//!                                                       |                           |
//!                                  spawns / reuses / restarts the CLI      writes the prompt to stdin
//!
//! the CLI's stdout -> pump -> handle_stream_event -> CLI_EVENT (the event as it came, unedited)
//!                                  `result` -> release the turn's slot, SESSIONS_UPDATED, SEND_RECORDED
//! the CLI exits -> finish_close -> SERVICE_ERROR if it died on a turn, STREAM_END, release the slot
//! ```
//!
//! The CLI's process is kept in [`LiveSessions`] (the [`LiveProcess`] slot) so that the registry
//! can end it when the last window leaves; the driver keeps the same process, typed, in a map of
//! its own to read what it needs from it.
//!
//! # Where the Node module-level state went
//!
//! `claude-process.ts` kept a dozen module-level `Map`s and `WeakMap`s keyed by session or by
//! `ChildProcess`. Here the per-process ones are fields of [`process::SessionProcess`] (launch
//! fingerprints, the prewarm timer, the drain signal) and the per-session ones are in the driver
//! (`sessionsWithResult`, `sessionsRestarting`, the context budget).
//!
//! # Runtimes, agent tools and images
//!
//! A session runs on Claude Code or, behind the ACP bridge, on a third-party harness
//! ([`crate::harness`]); `ensure` picks the runtime, the MCP servers of the agent tools and the
//! image proxy's gateway for the launch, and `send` describes images in text for a model that does
//! not read them ([`crate::images`]). No call into a later milestone is left in this module.

pub mod after_turn;
pub mod argv;
pub mod auth_diagnosis;
pub mod context_budget;
mod ensure;
pub mod last_recorded_send;
pub mod process;
mod review_link;
mod send;
mod stream;
pub mod text_only;
pub mod tool_decision;
pub mod tool_uses;
pub mod win_bash_env;
pub mod wsl_cwd;

pub use after_turn::HeldMessages;
pub use ensure::{EnsureOptions, EnsureParams};
pub use process::SessionProcess;

use crate::cli::idle_budget::{self, IdleProcessBudget};
use crate::cli::CliRuntime;
use crate::host::Host;
use crate::paths::Paths;
use crate::protocol::{Envelope, MessageType};
use crate::recovery::api_recovery::ApiRecovery;
use crate::recovery::driver::{EffectQueue, RecoveryTarget, RecoveryTimer};
use crate::review::{EditedFileTracker, Reviews};
use crate::router::{HandlerError, Sink};
use crate::scheduled::Scheduler;
use crate::sessions::{LiveSessions, ProcessSlot};
use crate::settings::AppSettings;
use crate::tasks::{RuntimeTasks, WorkflowProgressTracker};
use crate::workspaces::WorkspaceService;
use context_budget::ContextBudget;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tokio::sync::watch;
use tool_uses::ToolUseTracker;

/// How long a prewarmed CLI may wait for its first message before it is closed
/// (`PREWARM_IDLE_TIMEOUT_MS`).
pub const PREWARM_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long a prompt may take to be accepted by the CLI's stdin before the send fails.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a CLI gets to exit on a polite kill during a deliberate restart before escalating
/// (`SESSION_RESTART_KILL_TIMEOUT_MS`). The user is waiting on their message, so this stays short.
pub const RESTART_KILL_TIMEOUT: Duration = Duration::from_secs(3);

/// The runtime a session without a third-party harness runs (`'claude'`).
pub const HARNESS_CLAUDE: &str = "claude";

/// A failure the UI is told about as the `error` of a `SERVICE_ERROR` or an `ACK`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ChatError(pub String);

impl From<ChatError> for HandlerError {
    fn from(error: ChatError) -> Self {
        Self(error.0)
    }
}

impl From<String> for ChatError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for ChatError {
    fn from(message: &str) -> Self {
        Self(message.to_owned())
    }
}

/// A send whose CLI start was declined (a WSL project opened from Windows, a session another live
/// app is writing). The reason was already given to the session; the turn fails without a second
/// message over it (`StartDeclined`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Claude was not started for this session.")]
pub struct StartDeclined;

/// Timings the tests shorten. The defaults are Node's.
#[derive(Debug, Clone, Copy)]
pub struct ChatConfig {
    pub prewarm_idle_timeout: Duration,
    pub send_timeout: Duration,
    pub restart_kill_timeout: Duration,
    /// How many idle CLIs stay warm (`idle-process-budget.ts`: 2).
    pub idle_warm_count: usize,
    /// How long an eligible idle CLI keeps its place before it may be retired (5 minutes).
    pub idle_after: Duration,
    /// How long an eligible idle CLI may stay however few there are (15 minutes).
    pub idle_max: Duration,
    /// The longest API recovery waits before a retry. Node waits as long as the failure's backoff
    /// says (2 s to 5 minutes); a test shortens the wait, not the state machine that decides it.
    pub recovery_delay_cap: Duration,
}

impl Default for ChatConfig {
    fn default() -> Self {
        Self {
            prewarm_idle_timeout: PREWARM_IDLE_TIMEOUT,
            send_timeout: SEND_TIMEOUT,
            restart_kill_timeout: RESTART_KILL_TIMEOUT,
            idle_warm_count: idle_budget::DEFAULT_WARM_COUNT,
            idle_after: idle_budget::DEFAULT_IDLE,
            idle_max: idle_budget::DEFAULT_MAX_IDLE,
            recovery_delay_cap: Duration::MAX,
        }
    }
}

/// What the driver reaches: the services it is built from. (Not [`crate::Services`] itself, which
/// holds the driver.)
#[derive(Clone)]
pub struct ChatDeps {
    pub paths: Paths,
    pub settings: Arc<AppSettings>,
    pub cli: Arc<CliRuntime>,
    pub sessions: Arc<LiveSessions>,
    pub sink: Arc<dyn Sink>,
    pub host: Arc<dyn Host>,
    pub tasks: Arc<RuntimeTasks>,
    pub workflows: Arc<WorkflowProgressTracker>,
    /// The "send later" reservations; a session's are re-armed whenever its CLI starts.
    pub scheduled: Arc<Scheduler>,
    /// The workspaces: a session that belongs to one is started with its linked projects.
    pub workspaces: Arc<WorkspaceService>,
}

/// What the driver keeps per session while its record lives (`sessionRecovery`'s entry).
pub(crate) struct SessionState {
    pub budget: ContextBudget,
    /// The turn the last send was part of; API recovery (R3) checks it before it resends.
    pub task_id: Option<String>,
    pub requested_model: Option<String>,
    /// The `textOnlyModels` setting as of the last launch check; sends read it.
    pub text_only_models: Value,
    /// `apiRecovery.ApiRecovery`: the retry/compaction state machine that wraps `budget`. It is
    /// lent the budget by the methods that read it ([`crate::recovery::api_recovery`]).
    pub recovery: ApiRecovery,
    /// Who the first start of the session was for; a recovery's resends go out for the same.
    pub(crate) recovery_target: Option<RecoveryTarget>,
    /// The sleeping timer of the recovery, if it is waiting.
    pub(crate) recovery_timer: Option<RecoveryTimer>,
    /// What the recovery asked for and has not been run yet, in the order it was asked.
    pub(crate) recovery_effects: EffectQueue<crate::recovery::api_recovery::Effect>,
}

#[derive(Default)]
pub(crate) struct DriverState {
    /// Sessions whose current turn has produced a `result` (decides error propagation on an
    /// abnormal exit).
    pub sessions_with_result: HashSet<String>,
    /// Sessions whose CLI is being ended on purpose so the next message respawns it. The exit is
    /// ours, not a failure.
    pub sessions_restarting: HashSet<String>,
    pub session_states: HashMap<String, SessionState>,
}

type StartOutcome = Option<Result<bool, ChatError>>;

/// The session driver (`claude-process.ts`).
pub struct ChatDriver {
    pub(crate) deps: ChatDeps,
    pub(crate) config: ChatConfig,
    me: Weak<ChatDriver>,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) state: Mutex<DriverState>,
    /// The typed CLI of each session; the same process as the [`LiveSessions`] slot's while the
    /// two agree.
    processes: Mutex<HashMap<String, Arc<SessionProcess>>>,
    /// Starts (and retirements) in flight, per session. A second caller waits for the first, then
    /// checks its own preferences against the process that came out of it
    /// (`pendingProcessStarts`).
    pending_starts: Mutex<HashMap<String, watch::Receiver<StartOutcome>>>,
    pub(crate) held: HeldMessages,
    pub(crate) tool_uses: ToolUseTracker,
    pub(crate) idle: IdleProcessBudget<u64>,
    pub(crate) next_serial: AtomicU64,
    /// Counts the restarts of the core (`RESTART_BACKEND`): a start of a CLI that began before one
    /// does not go on to spawn after it.
    restart_epoch: AtomicU64,
    /// Runs in the gap between a spawned CLI passing the restart check and its registration (see
    /// [`ChatDriver::set_spawn_gap_hook`]). Empty outside tests.
    spawn_gap_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Runs in the CLI's close handler between its first look at the recovery and what follows (see
    /// [`ChatDriver::set_exit_gap_hook`]). Empty outside tests.
    exit_gap_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// The proposals awaiting an answer, the watches on their files and the gate in front of the
    /// answer (`diffPreview`, `reviewBase`, `reviewBaseWatch`).
    reviews: Arc<Reviews>,
    /// Which files Claude's edits touched, to tell the host once an edit is on disk
    /// (`editedFileTracker`).
    pub(crate) edited_files: EditedFileTracker,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// A JSON object from `(key, value)` pairs, in order.
pub(crate) fn object<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// Both pointers name the same allocation.
pub(crate) fn same_process(slot: &ProcessSlot, process: &Arc<SessionProcess>) -> bool {
    std::ptr::eq(
        Arc::as_ptr(slot) as *const (),
        Arc::as_ptr(process) as *const (),
    )
}

impl ChatDriver {
    /// Must be called inside a Tokio runtime. Registers the cleanup hook that forgets a session's
    /// state when its record is disposed.
    pub fn new(deps: ChatDeps) -> Arc<Self> {
        Self::with_config(deps, ChatConfig::default())
    }

    pub fn with_config(deps: ChatDeps, config: ChatConfig) -> Arc<Self> {
        let reviews = Reviews::new(
            Arc::clone(&deps.host),
            Arc::clone(&deps.sink),
            Arc::clone(&deps.sessions),
        );
        let driver = Arc::new_cyclic(|me| Self {
            deps,
            config,
            me: me.clone(),
            runtime: tokio::runtime::Handle::current(),
            state: Mutex::new(DriverState::default()),
            processes: Mutex::new(HashMap::new()),
            pending_starts: Mutex::new(HashMap::new()),
            held: HeldMessages::new(),
            tool_uses: ToolUseTracker::new(),
            idle: IdleProcessBudget::new(
                config.idle_warm_count,
                config.idle_after,
                config.idle_max,
            ),
            next_serial: AtomicU64::new(1),
            restart_epoch: AtomicU64::new(0),
            spawn_gap_hook: Mutex::new(None),
            exit_gap_hook: Mutex::new(None),
            reviews,
            edited_files: EditedFileTracker::new(),
        });
        let weak = Arc::downgrade(&driver);
        driver.deps.sessions.on_cleanup(move |session_id| {
            if let Some(driver) = weak.upgrade() {
                driver.forget_session(session_id);
            }
        });
        driver
    }

    /// The driver as an `Arc` (it is always inside one).
    pub(crate) fn this(&self) -> Arc<ChatDriver> {
        self.me
            .upgrade()
            .expect("the driver outlives the tasks it runs")
    }

    /// How many CLIs this driver has started since the app began (a restart counts as another
    /// one). Tests count launches with it: a CLI that is killed at once may never get to write
    /// anything of its own.
    pub fn processes_started(&self) -> u64 {
        self.next_serial.load(std::sync::atomic::Ordering::SeqCst) - 1
    }

    pub fn deps(&self) -> &ChatDeps {
        &self.deps
    }

    /// The reviews of this app: the pending previews and the approval gate (R2b).
    pub fn reviews(&self) -> &Arc<Reviews> {
        &self.reviews
    }

    pub fn config(&self) -> &ChatConfig {
        &self.config
    }

    /// Messages that must reach Claude, but only once the turn they belong to is over
    /// (`sendAfterTurn`; R2's review answers use it).
    pub fn held_messages(&self) -> &HeldMessages {
        &self.held
    }

    /// Whether a main-chain tool call of the session is running right now (`hasOpenToolUse`).
    pub fn has_open_tool_use(&self, session_id: &str) -> bool {
        self.tool_uses.has_open(session_id)
    }

    // --- the process of a session ---------------------------------------------------------------

    /// The typed CLI in the session's slot. `None` when the slot is empty or holds something the
    /// driver did not put there.
    pub fn session_process(&self, session_id: &str) -> Option<Arc<SessionProcess>> {
        let slot = self.deps.sessions.get_process(session_id)?;
        let process = lock(&self.processes).get(session_id).cloned()?;
        same_process(&slot, &process).then_some(process)
    }

    /// The process is in the session's slot and the driver tracks it.
    pub(crate) fn register_process(&self, process: &Arc<SessionProcess>) {
        lock(&self.processes).insert(process.session_id().to_owned(), Arc::clone(process));
        self.deps.sessions.set_process(
            process.session_id(),
            Some(Arc::clone(process) as ProcessSlot),
        );
    }

    /// Forget the typed process, if it is the one tracked for its session.
    pub(crate) fn forget_process(&self, process: &Arc<SessionProcess>) {
        let mut processes = lock(&self.processes);
        if processes
            .get(process.session_id())
            .is_some_and(|tracked| Arc::ptr_eq(tracked, process))
        {
            processes.remove(process.session_id());
        }
    }

    /// Whether the session's slot still holds this very process.
    pub(crate) fn is_current(&self, process: &Arc<SessionProcess>) -> bool {
        self.deps
            .sessions
            .get_process(process.session_id())
            .is_some_and(|slot| same_process(&slot, process))
    }

    /// Whether a start (or a retirement) of the session's CLI is under way
    /// (`pendingProcessStarts.has`).
    pub fn is_start_pending(&self, session_id: &str) -> bool {
        lock(&self.pending_starts).contains_key(session_id)
    }

    // --- per-session state ------------------------------------------------------------------------

    pub(crate) fn with_state<R>(
        &self,
        session_id: &str,
        read: impl FnOnce(&mut SessionState) -> R,
    ) -> Option<R> {
        lock(&self.state)
            .session_states
            .get_mut(session_id)
            .map(read)
    }

    pub(crate) fn has_state(&self, session_id: &str) -> bool {
        lock(&self.state).session_states.contains_key(session_id)
    }

    /// A session record was disposed (its last window left): its state dies with it, as the
    /// `WeakMap` entry did.
    fn forget_session(&self, session_id: &str) {
        lock(&self.state).session_states.remove(session_id);
    }

    /// The core is restarting: every start of a CLI that is under way (waiting for the launch
    /// gate, reading settings, queued behind another start) stops before it spawns, and answers
    /// with an error. Node's restart ended the whole process, which ended these too.
    pub fn cancel_pending_starts(&self) {
        self.restart_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// The restart count a start took note of when it began; see [`ChatDriver::restarted_since`].
    pub(crate) fn restart_epoch(&self) -> u64 {
        self.restart_epoch.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the core was restarted since `epoch` was read.
    pub(crate) fn restarted_since(&self, epoch: u64) -> bool {
        self.restart_epoch() != epoch
    }

    /// For tests: run `hook` in the gap between a newly spawned CLI passing the restart check and
    /// being registered in its session's slot, where a real restart can land only by chance (the
    /// code between them does not wait). A hook that calls [`ChatDriver::cancel_pending_starts`]
    /// is that restart, made to happen every time.
    #[doc(hidden)]
    pub fn set_spawn_gap_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.spawn_gap_hook) = Some(Arc::new(hook));
    }

    pub(crate) fn run_spawn_gap_hook(&self) {
        let hook = lock(&self.spawn_gap_hook).clone();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// For tests: run `hook` in the close handler of a CLI (`finish_close`) right after its first
    /// look at the recovery (is a retry waiting, or was a retry's prompt lost with this CLI?) and
    /// before the rest of the exit is handled. A retry's 0 ms timer can fire in that gap only by
    /// chance; a hook that waits for the timer to fire (on a multi-thread runtime, inside
    /// `tokio::task::block_in_place`) makes it happen every time. The exit must not look at the
    /// recovery a second time after that.
    #[doc(hidden)]
    pub fn set_exit_gap_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.exit_gap_hook) = Some(Arc::new(hook));
    }

    pub(crate) fn run_exit_gap_hook(&self) {
        let hook = lock(&self.exit_gap_hook).clone();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// Everything bound to the turn a session was in: the messages held until it ends, the tools
    /// it had open, the verdict that it produced a result, and the background workflows it was
    /// tracking (each is told it stopped). For a CLI that is gone while the session keeps its
    /// record - the close handler clears these itself only for a session whose record is gone.
    pub fn forget_turn_state(&self, session_id: &str) {
        self.held.clear_messages_for_session(session_id);
        lock(&self.state).sessions_with_result.remove(session_id);
        self.tool_uses.clear(session_id);
        self.deps.workflows.stop_session(session_id);
    }

    /// Wait for a CLI that was told to end to be gone. It gets the grace period of a restart to
    /// take the polite kill, then the hard one (`SIGKILL` to its group on POSIX, where the first is
    /// only `SIGTERM`); the same bounded waits as [`ChatDriver::restart_claude_session_process`].
    /// Whether it is gone.
    pub async fn wait_for_ended(&self, process: &Arc<SessionProcess>) -> bool {
        let limit = self.config.restart_kill_timeout;
        if process.wait_closed(limit).await.is_some() {
            return true;
        }
        tracing::error!(
            session_id = process.session_id(),
            "CLI did not exit on a polite kill; escalating to a hard kill"
        );
        process.kill_tree_force();
        process.wait_closed(limit).await.is_some()
    }

    /// `cancelApiRecovery`: a stop during API-recovery backoff must release the retained queue
    /// slot at once.
    pub fn cancel_api_recovery(&self, session_id: &str) {
        self.cancel_recovery(session_id);
    }

    // --- pushes -----------------------------------------------------------------------------------

    /// `connections.broadcastToSession(sessionId, type, payload)`
    pub(crate) fn broadcast(
        &self,
        session_id: &str,
        kind: MessageType,
        payload: Map<String, Value>,
    ) {
        self.deps
            .sessions
            .broadcast_to_session(session_id, kind, payload, None);
    }

    /// `connections.broadcastToAll(type, payload)`
    pub(crate) fn broadcast_all(&self, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self.deps.sink.broadcast(Envelope::broadcast(kind, payload)) {
            tracing::warn!(%error, "could not broadcast a message");
        }
    }

    /// `SERVICE_ERROR { error }` and then `STREAM_END`: the turn is over and the user is told why.
    pub(crate) fn fail_stream(&self, session_id: &str, payload: Map<String, Value>) {
        self.broadcast(session_id, MessageType::SERVICE_ERROR, payload);
        self.broadcast(session_id, MessageType::STREAM_END, Map::new());
    }

    /// End the session's CLI tree and leave the rest to the close handler (`Claude.killTree(process)`):
    /// a Stop whose interrupt could not be written. The handler then reports the exit and ends the
    /// stream like any other death of the CLI. Returns whether there was a CLI.
    pub fn kill_session_tree(&self, session_id: &str) -> bool {
        match self.session_process(session_id) {
            Some(process) => {
                process.kill_tree();
                true
            }
            None => false,
        }
    }

    /// End the session's CLI now and empty its slot (`Claude.killTree(process)` +
    /// `setProcess(sessionId, null)`): a reclaim, or a Stop whose interrupt could not be written.
    /// Returns whether there was a CLI. The close handler then finds the process no longer in the
    /// slot and only cleans up after it.
    pub fn kill_session_process(&self, session_id: &str) -> bool {
        let typed = self.session_process(session_id);
        let slot = self.deps.sessions.take_process(session_id);
        match (&typed, slot) {
            (Some(process), _) => {
                process.kill_tree();
                self.forget_process(process);
                true
            }
            (None, Some(slot)) => {
                self.runtime.spawn(async move { slot.terminate().await });
                true
            }
            (None, None) => false,
        }
    }

    // --- the exit ---------------------------------------------------------------------------------

    /// App exit: end every session's CLI and wait for the kills to be issued. Run it after
    /// [`crate::Services::shutdown`] (which closes the queue and ends whatever CLI is still
    /// running), so nothing starts again meanwhile.
    pub async fn shutdown(&self) {
        self.deps.sessions.shutdown().await;
        lock(&self.processes).clear();
    }

    // --- starts in flight -----------------------------------------------------------------------

    /// Begin a start of the session's CLI, or find the one under way.
    pub(crate) fn begin_start(self: &Arc<Self>, session_id: &str) -> StartSlot {
        let mut pending = lock(&self.pending_starts);
        if let Some(receiver) = pending.get(session_id) {
            return StartSlot::Wait(receiver.clone());
        }
        let (sender, receiver) = watch::channel(None);
        pending.insert(session_id.to_owned(), receiver);
        StartSlot::Mine(StartToken {
            driver: Arc::clone(self),
            session_id: session_id.to_owned(),
            sender: Some(sender),
        })
    }
}

/// What [`ChatDriver::begin_start`] found.
pub(crate) enum StartSlot {
    /// Someone else is starting: wait for it, then look again.
    Wait(watch::Receiver<StartOutcome>),
    /// This caller starts.
    Mine(StartToken),
}

/// The right to start a session's CLI. Finishing it (or dropping it, for a caller that was
/// cancelled) lets the waiters go on.
pub(crate) struct StartToken {
    driver: Arc<ChatDriver>,
    session_id: String,
    sender: Option<watch::Sender<StartOutcome>>,
}

impl StartToken {
    pub(crate) fn finish(mut self, outcome: Result<bool, ChatError>) {
        self.release(outcome);
    }

    fn release(&mut self, outcome: Result<bool, ChatError>) {
        lock(&self.driver.pending_starts).remove(&self.session_id);
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Some(outcome));
        }
    }
}

impl Drop for StartToken {
    fn drop(&mut self) {
        if self.sender.is_some() {
            self.release(Err(ChatError("The start was cancelled.".into())));
        }
    }
}

/// Wait for the start under way. `Err` is that start's failure, which its waiters share
/// (`await pending` rejects for all of them).
pub(crate) async fn wait_for_start(
    mut receiver: watch::Receiver<StartOutcome>,
) -> Result<(), ChatError> {
    let outcome = receiver
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|outcome| outcome.clone());
    match outcome {
        Some(Err(error)) => Err(error),
        _ => Ok(()),
    }
}

impl std::fmt::Debug for ChatDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatDriver").finish_non_exhaustive()
    }
}

/// `JSON.stringify(x)` of a list of values.
pub(crate) fn json_array(values: Vec<Value>) -> String {
    Value::Array(values).to_string()
}
