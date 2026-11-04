//! The live-session registry: which sessions the app is running, who is watching them, and what
//! each is waiting on.
//!
//! Ports the session half of `backend/src/ws/connection-manager.ts` (`subscribe`, `unsubscribe`,
//! `broadcastToSession`, `getSession`/`getOrCreateSession`, `setProcess`, `setStreaming`,
//! `setInputMode`, `findLiveSessionForWorkingDir`, `getRuntimeSessions`,
//! `getStreamingSessionCount`, `cleanupSession`, the session part of `shutdownAll`) and the
//! "spawned" set of `backend/src/core/claude-process.ts` (`markSessionAsSpawned`), with the session
//! and subscription tests of `connection-manager.test.ts`, `connection-manager.shutdown.test.ts`
//! and `connection-manager.backpressure.test.ts` that are about sessions.
//!
//! * A **session record** exists from the first time anything touches the session id and holds the
//!   window(s) subscribed to it, the permission requests the CLI is waiting on, whether a turn is
//!   in flight, the permission mode the live CLI was spawned with, and the CLI itself (a
//!   [`LiveProcess`], implemented by the session driver).
//! * A window is subscribed to **at most one** session, as in Node: subscribing to another leaves
//!   the first. Session-scoped pushes ([`LiveSessions::broadcast_to_session`]) reach exactly the
//!   subscribers of that session.
//! * When the **last subscriber leaves**, the session's CLI is kept alive for
//!   [`SESSION_CLEANUP_GRACE`] (a window that reloads, or a user flipping between sessions, comes
//!   back to a running CLI), then the record is dropped and the CLI terminated. A subscriber that
//!   returns within the grace period cancels the cleanup. A window that disconnects unsubscribes
//!   through [`Connections::on_disconnect`]. Work that [runs unwatched](LiveProcess::runs_unwatched)
//!   (the built-in agent's turn and its children) is never stopped for want of a watcher: the
//!   countdown starts again while it runs, and the record goes once it has ended.
//!
//! What stays in Node-only land: idle shutdown, keep-alive, the send-pressure bookkeeping and the
//! editor-context buffers belong to the WebSocket server and the IDE and have no counterpart in a
//! one-process app; the focus stack and the user agent are already in [`Connections`]; picking a tab
//! to deliver a scheduled message (`pickScheduledDeliveryTarget`) is the scheduler's (R3) and is
//! built on [`LiveSessions::subscribers`] and [`Connections::last_focused`].

use crate::connections::{ConnectionId, Connections};
use crate::projects::working_dir::is_same_working_dir;
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use async_trait::async_trait;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

/// How long a session's CLI is kept alive after its last subscriber left (`SESSION_CLEANUP_GRACE_MS`).
pub const SESSION_CLEANUP_GRACE: Duration = Duration::from_secs(30);

/// The CLI of a session, as the registry sees it. Implemented by the session driver (R1a2) on its
/// `CliChild` wrapper; the registry never spawns or talks to a CLI itself.
///
/// The Node registry read four things off the `ChildProcess` it held, which are the four methods:
/// `pid` (`getRuntimeSessions`), `stdin.writable` (`findLiveSessionForWorkingDir`),
/// `Claude.killTree` (`cleanupSession`, `shutdownAll`, and now `DELETE_SESSION`) and
/// `workflowTracker.isRunning` (see [`LiveProcess::is_workflow_running`]).
#[async_trait]
pub trait LiveProcess: Send + Sync {
    /// The operating-system process id, or `None` once it is gone (or while it is starting).
    fn pid(&self) -> Option<u32>;

    /// Whether the CLI's stdin can still be written to - the test `findLiveSessionForWorkingDir`
    /// applies before it asks a running CLI something instead of spawning another. (Not in the
    /// first draft of this trait; `child.stdin?.writable` in `connection-manager.ts` needs it.)
    fn is_writable(&self) -> bool;

    /// Kill the CLI's whole process tree and return once that has been done. Called from the
    /// cleanup timer, from shutdown and from `DELETE_SESSION`; it must be safe to call more than
    /// once and while the process is already exiting.
    async fn terminate(&self);

    /// Whether the background workflow started by this `tool_use` is still running in this CLI.
    /// `LOAD_SESSION` no longer asks it: as in Node (`isWorkflowRunning(sessionId, toolUseId)`), the
    /// workflow reconstruction asks `Services::workflows` directly, so the answer does not depend on
    /// a process object being attached to the session at that moment.
    fn is_workflow_running(&self, tool_use_id: &str) -> bool;

    /// Ask the CLI to stop its current turn: `sendInterruptToProcess`. `STOP_RUNTIME_TASK` (the
    /// Stop button of a task row) calls it, and the session driver's own Stop path is the same
    /// function.
    ///
    /// The implementation cancels the session's API-recovery wait first (a Stop during backoff
    /// must release the retained queue slot at once), then writes the `interrupt` control request
    /// to stdin - or, when messages were steered into the turn that the CLI has not acknowledged
    /// yet (`TaskLimiter::has_pending_steering`), kills the process tree instead, because an
    /// interrupt cannot withdraw input the CLI already buffered and an explicit Stop must also
    /// prevent that input from starting another turn. Returns `false` only when nothing could be
    /// written (no writable stdin); the caller then kills the tree itself.
    fn interrupt(&self) -> bool;

    /// Whether this work goes on while nobody watches its session. A window is only a watcher: the
    /// built-in agent's turn (with its children) and its compaction say yes until they end, so a
    /// window that moves to another chat leaves them running. A CLI says no and is killed after
    /// [`SESSION_CLEANUP_GRACE`], as before.
    fn runs_unwatched(&self) -> bool {
        false
    }
}

/// The CLI slot of a session record.
pub type ProcessSlot = Arc<dyn LiveProcess>;

/// What the session driver registers to cancel its backend-owned recovery timers when the session
/// is disposed (`SessionRecord.cancelRecovery`).
pub type CancelRecovery = Arc<dyn Fn() + Send + Sync>;

type CleanupHook = Arc<dyn Fn(&str) + Send + Sync>;
type KeepHook = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// The permission requests the CLI is waiting on, in the order they arrived (a JavaScript `Map`
/// keeps insertion order; setting a key again keeps its place).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingControlRequests(Vec<(String, Map<String, Value>)>);

impl PendingControlRequests {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, request_id: &str) -> Option<&Map<String, Value>> {
        self.0
            .iter()
            .find(|(id, _)| id == request_id)
            .map(|(_, payload)| payload)
    }

    /// The raw `CLI_EVENT` payloads, oldest first - what `SESSION_LOADED` hands a reloaded window.
    pub fn values(&self) -> impl Iterator<Item = &Map<String, Value>> {
        self.0.iter().map(|(_, payload)| payload)
    }

    fn insert(&mut self, request_id: &str, payload: Map<String, Value>) {
        match self.0.iter_mut().find(|(id, _)| id == request_id) {
            Some(existing) => existing.1 = payload,
            None => self.0.push((request_id.to_owned(), payload)),
        }
    }

    fn remove(&mut self, request_id: &str) {
        self.0.retain(|(id, _)| id != request_id);
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

/// One session the app knows about. [`LiveSessions::get_session`] hands out copies; every change
/// goes through the registry.
#[derive(Clone)]
pub struct SessionRecord {
    pub session_id: String,
    /// Where this session's CLI runs, when anything that touched the session knew it. Recorded on
    /// every subscribe, not only on the first: the record is created by whichever call reaches it
    /// first, and most of those have no working directory to give. Only ever set, never cleared.
    pub working_dir: String,
    /// The windows subscribed to this session, in the order they subscribed.
    pub subscribers: Vec<ConnectionId>,
    pub pending_control_requests: PendingControlRequests,
    /// True while a turn is in flight: set when a prompt is written to the CLI's stdin, cleared on
    /// the CLI `result` event (turn end) and on `STREAM_END` (process death safety net). NOT the
    /// stream-start..stream-end window - the CLI process is long-lived across turns, so that window
    /// only means "process alive".
    pub streaming: bool,
    /// The permission mode the LIVE process was actually spawned with. `--permission-mode` only
    /// applies at spawn, so a mode the user picks afterwards cannot reach a running CLI - without
    /// remembering what the process is really running as, a later mode change would be silently
    /// dropped and the CLI's `system/init` would push the stale mode back onto the webview (#172).
    /// `None` when no process has been spawned yet.
    pub input_mode: Option<String>,
    pub process: Option<ProcessSlot>,
    cancel_recovery: Option<CancelRecovery>,
    /// Set once work that [runs unwatched](LiveProcess::runs_unwatched) was in the slot. Such a
    /// session is also kept between its turns while a keep check says so (a message still waits
    /// in its queue), so the next turn is not cancelled for want of a watcher either.
    held_unwatched_work: bool,
}

impl SessionRecord {
    /// What cancels this session's backend-owned recovery timers, if the session driver
    /// registered one (`SessionRecord.cancelRecovery`).
    pub fn cancel_recovery(&self) -> Option<&CancelRecovery> {
        self.cancel_recovery.as_ref()
    }

    fn new(session_id: &str, working_dir: &str) -> Self {
        Self {
            session_id: session_id.to_owned(),
            working_dir: working_dir.to_owned(),
            subscribers: Vec::new(),
            pending_control_requests: PendingControlRequests::default(),
            streaming: false,
            input_mode: None,
            process: None,
            cancel_recovery: None,
            held_unwatched_work: false,
        }
    }
}

/// A session with a CLI process, as `getRuntimeSessions` lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSession {
    pub session_id: String,
    pub working_dir: String,
    pub pid: u32,
}

struct CleanupTimer {
    /// Tells a timer that was replaced (and aborted) from the one that is current, in case the old
    /// one had already woken and was waiting for the lock.
    generation: u64,
    handle: JoinHandle<()>,
}

#[derive(Default)]
struct State {
    /// In creation order.
    sessions: Vec<SessionRecord>,
    /// window -> the one session it is subscribed to (`ClientRecord.subscribedSessionId`).
    subscriptions: std::collections::HashMap<ConnectionId, String>,
    timers: std::collections::HashMap<String, CleanupTimer>,
    shutting_down: bool,
}

impl State {
    fn find(&self, session_id: &str) -> Option<&SessionRecord> {
        self.sessions.iter().find(|s| s.session_id == session_id)
    }

    fn find_mut(&mut self, session_id: &str) -> Option<&mut SessionRecord> {
        self.sessions
            .iter_mut()
            .find(|s| s.session_id == session_id)
    }

    fn get_or_create(&mut self, session_id: &str, working_dir: Option<&str>) -> &mut SessionRecord {
        if let Some(index) = self
            .sessions
            .iter()
            .position(|s| s.session_id == session_id)
        {
            return &mut self.sessions[index];
        }
        self.sessions
            .push(SessionRecord::new(session_id, working_dir.unwrap_or("")));
        self.sessions.last_mut().expect("just pushed")
    }
}

/// `typeof payload.<key> === 'string'` and then the text.
fn text_field<'a>(payload: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
}

/// The bookkeeping `broadcastToSession` does on the way: which permission requests are still
/// waiting, and whether the turn is over.
fn track_session_event(
    session: &mut SessionRecord,
    kind: MessageType,
    payload: &Map<String, Value>,
) {
    use super::js::is_truthy;
    match kind {
        // STREAM_END fires on every CLI process death path (close, spawn error, WSL mismatch),
        // where no `result` event will ever arrive to clear the turn-in-flight flag.
        MessageType::STREAM_END => {
            session.streaming = false;
            session.pending_control_requests.clear();
        }
        MessageType::CLI_EVENT => {
            let subtype = payload
                .get("request")
                .and_then(Value::as_object)
                .and_then(|request| text_field(request, "subtype"));
            let event = text_field(payload, "type");
            let request_id = text_field(payload, "request_id");
            if let (Some("control_request"), Some("can_use_tool"), Some(request_id)) =
                (event, subtype, request_id)
            {
                session
                    .pending_control_requests
                    .insert(request_id, payload.clone());
            } else if event == Some("result")
                && !is_truthy(payload.get("parent_tool_use_id"))
                && !is_truthy(payload.get("parentToolUseID"))
            {
                session.pending_control_requests.clear();
            } else if let (Some("control_cancel_request"), Some(request_id)) = (event, request_id) {
                session.pending_control_requests.remove(request_id);
            }
        }
        MessageType::PERMISSION_RESOLVED => {
            if let Some(request_id) = text_field(payload, "controlRequestId") {
                session.pending_control_requests.remove(request_id);
            }
        }
        _ => {}
    }
}

pub struct LiveSessions {
    sink: Arc<dyn Sink>,
    connections: Arc<Connections>,
    /// Timers and terminations run on the runtime the registry was made on, whichever thread the
    /// caller is on (a window's destroy event does not arrive on a runtime thread).
    runtime: Handle,
    state: Mutex<State>,
    /// Sessions spawned at least once (decides whether a restart uses `--resume`).
    spawned: Mutex<HashSet<String>>,
    cleanup_hooks: Mutex<Vec<CleanupHook>>,
    keep_hooks: Mutex<Vec<KeepHook>>,
    next_timer: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl LiveSessions {
    /// Must be called inside a Tokio runtime. Registers the unsubscribe-on-disconnect hook on
    /// `connections`.
    pub fn new(sink: Arc<dyn Sink>, connections: Arc<Connections>) -> Arc<Self> {
        let sessions = Arc::new(Self {
            sink,
            connections: Arc::clone(&connections),
            runtime: Handle::current(),
            state: Mutex::new(State::default()),
            spawned: Mutex::new(HashSet::new()),
            cleanup_hooks: Mutex::new(Vec::new()),
            keep_hooks: Mutex::new(Vec::new()),
            next_timer: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&sessions);
        connections.on_disconnect(move |connection| {
            if let Some(sessions) = weak.upgrade() {
                sessions.unsubscribe(connection);
            }
        });
        sessions
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    // --- subscription -------------------------------------------------------------------------

    /// Subscribe a window to a session, leaving the one it was on. Subscribing to the session it is
    /// already on does nothing at all.
    ///
    /// `working_dir` is recorded on the session when it knows none yet. A window that is not
    /// connected cannot subscribe: nothing would ever unsubscribe it.
    ///
    /// Whether the window is connected is decided **under the registry lock**. Checked before it, a
    /// window could disconnect in between: its disconnect hook (`unsubscribe`) would find nothing to
    /// remove, and the subscribe that followed would leave a subscription nobody ever cleans up,
    /// keeping the session's CLI alive until the app quits. [`Connections::remove`] forgets the window
    /// *before* it runs the hooks, so a window seen as connected under the lock is unsubscribed by a
    /// hook that can only run after the lock is released.
    pub fn subscribe(
        self: &Arc<Self>,
        connection: &str,
        session_id: &str,
        working_dir: Option<&str>,
    ) {
        self.subscribe_after(connection, session_id, working_dir, || {});
    }

    /// [`Self::subscribe`] with a seam: `before_lock` runs right before the registry lock is taken,
    /// which is where a window used to be able to disconnect unnoticed. Production passes nothing;
    /// the race test passes the disconnect.
    fn subscribe_after(
        self: &Arc<Self>,
        connection: &str,
        session_id: &str,
        working_dir: Option<&str>,
        before_lock: impl FnOnce(),
    ) {
        before_lock();
        let mut state = self.state();
        if !self.connections.contains(connection) {
            tracing::warn!(
                connection,
                session_id,
                "a window that is not connected cannot subscribe"
            );
            return;
        }
        if state.subscriptions.get(connection).map(String::as_str) == Some(session_id) {
            return;
        }
        // Leave any DIFFERENT session first.
        self.detach(&mut state, connection);

        let session = state.get_or_create(session_id, working_dir);
        if !session.subscribers.iter().any(|c| c == connection) {
            session.subscribers.push(connection.to_owned());
        }
        // Recorded on every subscribe, not only on the first. Only ever set, never cleared: a
        // later subscribe without one must not erase what an earlier one knew.
        if let Some(dir) = working_dir.filter(|dir| !dir.is_empty()) {
            if session.working_dir.is_empty() {
                session.working_dir = dir.to_owned();
            }
        }
        let subscribers = session.subscribers.len();

        // A subscriber back within the grace period cancels the cleanup.
        if let Some(pending) = state.timers.remove(session_id) {
            pending.handle.abort();
            tracing::info!(
                session_id,
                "cancelled cleanup timer (subscriber reconnected)"
            );
        }
        state
            .subscriptions
            .insert(connection.to_owned(), session_id.to_owned());
        tracing::info!(connection, session_id, subscribers, "subscribed to session");
    }

    /// A window leaves the session it is on, if any. The session's last subscriber leaving starts
    /// the [`SESSION_CLEANUP_GRACE`] countdown.
    pub fn unsubscribe(self: &Arc<Self>, connection: &str) {
        let mut state = self.state();
        self.detach(&mut state, connection);
    }

    fn detach(self: &Arc<Self>, state: &mut State, connection: &str) {
        let Some(session_id) = state.subscriptions.remove(connection) else {
            return;
        };
        let Some(session) = state.find_mut(&session_id) else {
            return;
        };
        session.subscribers.retain(|c| c != connection);
        let remaining = session.subscribers.len();
        tracing::info!(
            connection,
            session_id,
            subscribers = remaining,
            "unsubscribed from session"
        );
        if remaining == 0 {
            tracing::info!(session_id, grace = ?SESSION_CLEANUP_GRACE, "session has no subscribers, scheduling cleanup");
            self.schedule_cleanup(state, &session_id);
        }
    }

    fn schedule_cleanup(self: &Arc<Self>, state: &mut State, session_id: &str) {
        let generation = self.next_timer.fetch_add(1, Ordering::Relaxed);
        let (this, id) = (Arc::clone(self), session_id.to_owned());
        let handle = self.runtime.spawn(async move {
            tokio::time::sleep(SESSION_CLEANUP_GRACE).await;
            this.cleanup_after_grace(&id, generation).await;
        });
        if let Some(replaced) = state
            .timers
            .insert(session_id.to_owned(), CleanupTimer { generation, handle })
        {
            replaced.handle.abort();
        }
    }

    async fn cleanup_after_grace(self: &Arc<Self>, session_id: &str, generation: u64) {
        // Asked outside the registry lock: the process and the keep checks take locks of their own.
        let Some((process, held_unwatched_work)) = self.unwatched(session_id, generation) else {
            return;
        };
        let goes_on = process.is_some_and(|process| process.runs_unwatched())
            || (held_unwatched_work && self.kept(session_id));
        let record = {
            let mut state = self.state();
            if self
                .unwatched_locked(&state, session_id, generation)
                .is_none()
            {
                return;
            }
            // This countdown's own timer: removed, not aborted, since it is the task running this.
            state.timers.remove(session_id);
            if goes_on {
                // Not a cleanup: look again after another grace period, and clean the session up
                // once its work has ended with nobody back.
                tracing::info!(session_id, "session has no subscribers, its work goes on");
                self.schedule_cleanup(&mut state, session_id);
                return;
            }
            let index = state
                .sessions
                .iter()
                .position(|s| s.session_id == session_id)
                .expect("checked under this lock");
            state.sessions.remove(index)
        };
        self.dispose(record).await;
        tracing::info!(session_id, "session cleaned up");
    }

    /// The process and the unwatched-work mark of a session whose countdown `generation` is the
    /// current one and that still has no subscribers.
    fn unwatched(&self, session_id: &str, generation: u64) -> Option<(Option<ProcessSlot>, bool)> {
        self.unwatched_locked(&self.state(), session_id, generation)
    }

    fn unwatched_locked(
        &self,
        state: &State,
        session_id: &str,
        generation: u64,
    ) -> Option<(Option<ProcessSlot>, bool)> {
        // Cancelled or replaced while this one was waking.
        state
            .timers
            .get(session_id)
            .filter(|timer| timer.generation == generation)?;
        let session = state
            .find(session_id)
            .filter(|s| s.subscribers.is_empty())?;
        Some((session.process.clone(), session.held_unwatched_work))
    }

    fn kept(&self, session_id: &str) -> bool {
        let hooks: Vec<KeepHook> = lock(&self.keep_hooks).clone();
        hooks.iter().any(|keep| keep(session_id))
    }

    /// What `cleanupSession` does to a record that has already left the registry: tell the
    /// listeners (the task limiter cancels the session's queued turns), cancel the recovery timers,
    /// kill the CLI.
    async fn dispose(&self, mut record: SessionRecord) {
        let hooks: Vec<CleanupHook> = lock(&self.cleanup_hooks).clone();
        for hook in hooks {
            hook(&record.session_id);
        }
        if let Some(cancel) = record.cancel_recovery.take() {
            cancel();
        }
        if let Some(process) = record.process.take() {
            tracing::info!(session_id = %record.session_id, pid = ?process.pid(), "killing process for session");
            process.terminate().await;
        }
    }

    /// Run `hook(session_id)` whenever a session is cleaned up after its last subscriber left,
    /// just before its CLI is killed. The session driver cancels the session's queued work here
    /// (`runtimeTasks().limiter.cancelSession`). The record is already gone from the registry.
    pub fn on_cleanup(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        lock(&self.cleanup_hooks).push(Arc::new(hook));
    }

    /// Keep a session nobody watches while `hook(session_id)` says so, once work that
    /// [runs unwatched](LiveProcess::runs_unwatched) has been in its slot. A CLI session is never
    /// asked. The task limiter answers whether a message still waits in the session's queue.
    pub fn keep_while(&self, hook: impl Fn(&str) -> bool + Send + Sync + 'static) {
        lock(&self.keep_hooks).push(Arc::new(hook));
    }

    // --- session-scoped sends -----------------------------------------------------------------

    /// Send a message to every window subscribed to `session_id`, except `exclude`. A no-op for a
    /// session the registry does not know.
    ///
    /// The envelope carries the session id and never a request id (`Envelope::to_session`). On the
    /// way it keeps the record's bookkeeping: `STREAM_END` ends the turn and forgets the permission
    /// requests, a `can_use_tool` request is remembered until it is answered, cancelled or the
    /// turn's `result` arrives.
    pub fn broadcast_to_session(
        &self,
        session_id: &str,
        kind: MessageType,
        payload: Map<String, Value>,
        exclude: Option<&str>,
    ) {
        let recipients: Vec<ConnectionId> = {
            let mut state = self.state();
            let Some(session) = state.find_mut(session_id) else {
                return;
            };
            track_session_event(session, kind, &payload);
            session
                .subscribers
                .iter()
                .filter(|connection| Some(connection.as_str()) != exclude)
                .cloned()
                .collect()
        };
        if recipients.is_empty() {
            return;
        }
        let envelope = Envelope::to_session(session_id, kind, payload);
        for connection in recipients {
            if let Err(error) = self.sink.send_to(&connection, envelope.clone()) {
                tracing::warn!(%connection, %error, "could not deliver a session message");
            }
        }
    }

    /// Send a message to every window, whichever session it shows.
    pub fn broadcast_to_all(&self, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self.sink.broadcast(Envelope::broadcast(kind, payload)) {
            tracing::warn!(%error, "could not broadcast a message");
        }
    }

    // --- records ------------------------------------------------------------------------------

    /// A copy of the session's record, if there is one.
    pub fn get_session(&self, session_id: &str) -> Option<SessionRecord> {
        self.state().find(session_id).cloned()
    }

    /// The session's record, created empty if nothing has touched the session yet.
    pub fn get_or_create_session(
        &self,
        session_id: &str,
        working_dir: Option<&str>,
    ) -> SessionRecord {
        self.state().get_or_create(session_id, working_dir).clone()
    }

    pub fn get_session_count(&self) -> usize {
        self.state().sessions.len()
    }

    /// The session a window is subscribed to.
    pub fn subscribed_session(&self, connection: &str) -> Option<String> {
        self.state().subscriptions.get(connection).cloned()
    }

    /// The windows subscribed to a session.
    pub fn subscribers(&self, session_id: &str) -> Vec<ConnectionId> {
        self.state()
            .find(session_id)
            .map(|s| s.subscribers.clone())
            .unwrap_or_default()
    }

    /// A session whose CLI is alive and writable for the given working directory, if any.
    ///
    /// Used to ask a running CLI something instead of spawning a new one for the answer. The
    /// working directory has to match because MCP configuration is per-project: a `.mcp.json`
    /// belongs to one workspace, so another workspace's CLI would report a different set of
    /// servers. (Compared as directories, not strings: `C:\Repo` and `c:/repo` are one project.)
    ///
    /// `None` when no CLI has been spawned yet, which is the ordinary state of a chat before its
    /// first message. Callers treat that as "ask the CLI the official way instead", not an error.
    pub fn find_live_session_for_working_dir(&self, working_dir: &str) -> Option<SessionRecord> {
        self.state()
            .sessions
            .iter()
            .find(|session| {
                is_same_working_dir(&session.working_dir, working_dir)
                    && session.process.as_ref().is_some_and(|p| p.is_writable())
            })
            .cloned()
    }

    // --- the CLI slot, the turn and the mode ----------------------------------------------------

    /// Put a CLI in the session's slot (creating the record if need be), or empty the slot. The
    /// recorded permission mode describes the LIVE process, so it dies with it: leaving a stale mode
    /// behind would make the next spawn look like a no-op change.
    ///
    /// During shutdown nothing is registered: a CLI that arrives late is terminated instead of
    /// resurrecting a session.
    pub fn set_process(&self, session_id: &str, process: Option<ProcessSlot>) {
        let mut state = self.state();
        if state.shutting_down {
            drop(state);
            if let Some(process) = process {
                self.terminate_detached(process);
            }
            return;
        }
        let session = state.get_or_create(session_id, None);
        if process.is_none() {
            session.input_mode = None;
        }
        if process.as_ref().is_some_and(|p| p.runs_unwatched()) {
            session.held_unwatched_work = true;
        }
        session.process = process;
    }

    /// Empty the session's slot and hand back the CLI that was in it, for the caller to terminate.
    pub fn take_process(&self, session_id: &str) -> Option<ProcessSlot> {
        let mut state = self.state();
        let session = state.find_mut(session_id)?;
        let process = session.process.take()?;
        session.input_mode = None;
        Some(process)
    }

    pub fn get_process(&self, session_id: &str) -> Option<ProcessSlot> {
        self.state()
            .find(session_id)
            .and_then(|s| s.process.clone())
    }

    /// Flip the per-session turn-in-flight flag. The session driver sets it true after writing a
    /// prompt to the CLI's stdin and false on the `result` event; `STREAM_END` clears it as the
    /// process-death safety net. Ignored for a session the registry does not know.
    pub fn set_streaming(&self, session_id: &str, streaming: bool) {
        if let Some(session) = self.state().find_mut(session_id) {
            session.streaming = streaming;
        }
    }

    /// Number of sessions with a turn in flight.
    pub fn get_streaming_session_count(&self) -> usize {
        self.state().sessions.iter().filter(|s| s.streaming).count()
    }

    /// Record the permission mode the session's live CLI process was spawned with.
    pub fn set_input_mode(&self, session_id: &str, input_mode: Option<&str>) {
        self.state().get_or_create(session_id, None).input_mode = input_mode.map(str::to_owned);
    }

    /// The permission mode the session's live CLI is actually running under, if any.
    pub fn get_input_mode(&self, session_id: &str) -> Option<String> {
        self.state()
            .find(session_id)
            .and_then(|s| s.input_mode.clone())
    }

    /// Register what cancels the session's recovery timers when it is disposed.
    pub fn set_cancel_recovery(&self, session_id: &str, cancel: Option<CancelRecovery>) {
        self.state().get_or_create(session_id, None).cancel_recovery = cancel;
    }

    /// Every session that has a record, with a CLI or without one.
    pub fn get_session_ids(&self) -> Vec<String> {
        self.state()
            .sessions
            .iter()
            .map(|session| session.session_id.clone())
            .collect()
    }

    /// Every session that has a CLI process with a pid.
    pub fn get_runtime_sessions(&self) -> Vec<RuntimeSession> {
        self.state()
            .sessions
            .iter()
            .filter_map(|session| {
                let pid = session.process.as_ref()?.pid().filter(|pid| *pid != 0)?;
                Some(RuntimeSession {
                    session_id: session.session_id.clone(),
                    working_dir: session.working_dir.clone(),
                    pid,
                })
            })
            .collect()
    }

    // --- the spawned set ----------------------------------------------------------------------

    /// Marks a session as spawned (the next spawn uses `--resume`). Used by `LOAD_SESSION`,
    /// reclaim and the like: loading an existing session means its transcript exists.
    ///
    /// `--session-id` is for new sessions only (an existing JSONL fails with "already in use");
    /// `--resume` continues an existing session and needs its JSONL.
    pub fn mark_session_as_spawned(&self, session_id: &str) {
        lock(&self.spawned).insert(session_id.to_owned());
    }

    pub fn was_spawned(&self, session_id: &str) -> bool {
        lock(&self.spawned).contains(session_id)
    }

    // --- shutdown -----------------------------------------------------------------------------

    pub fn is_shutting_down(&self) -> bool {
        self.state().shutting_down
    }

    /// Stop everything the registry started: cancel the recovery timers and the cleanup
    /// countdowns, empty the registry and terminate every CLI, returning once they have been asked
    /// to die and `terminate` has returned. A second call does nothing.
    pub async fn shutdown(&self) {
        let records = {
            let mut state = self.state();
            if state.shutting_down {
                return;
            }
            state.shutting_down = true;
            for (_, timer) in state.timers.drain() {
                timer.handle.abort();
            }
            state.subscriptions.clear();
            std::mem::take(&mut state.sessions)
        };
        let killed = records.iter().filter(|r| r.process.is_some()).count();
        let mut terminations = Vec::new();
        for mut record in records {
            if let Some(cancel) = record.cancel_recovery.take() {
                cancel();
            }
            if let Some(process) = record.process.take() {
                terminations.push(self.terminate_detached(process));
            }
        }
        for termination in terminations {
            let _ = termination.await;
        }
        tracing::info!(killed, "session registry shut down");
    }

    fn terminate_detached(&self, process: ProcessSlot) -> JoinHandle<()> {
        self.runtime.spawn(async move { process.terminate().await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::RecordingSink;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    struct FakeProcess {
        pid: Option<u32>,
        writable: AtomicBool,
        terminations: AtomicUsize,
        workflows: Mutex<HashSet<String>>,
        unwatched: AtomicBool,
    }

    impl FakeProcess {
        fn new(pid: u32) -> Arc<Self> {
            Arc::new(Self {
                pid: Some(pid),
                writable: AtomicBool::new(true),
                terminations: AtomicUsize::new(0),
                workflows: Mutex::new(HashSet::new()),
                unwatched: AtomicBool::new(false),
            })
        }

        /// A built-in agent's turn: it goes on without a watcher until `unwatched` is cleared.
        fn agent_turn() -> Arc<Self> {
            let process = Self::new(1);
            process.unwatched.store(true, Ordering::SeqCst);
            process
        }

        fn terminated(&self) -> usize {
            self.terminations.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl LiveProcess for FakeProcess {
        fn pid(&self) -> Option<u32> {
            self.pid
        }

        fn is_writable(&self) -> bool {
            self.writable.load(Ordering::SeqCst)
        }

        async fn terminate(&self) {
            self.terminations.fetch_add(1, Ordering::SeqCst);
        }

        fn is_workflow_running(&self, tool_use_id: &str) -> bool {
            lock(&self.workflows).contains(tool_use_id)
        }

        fn interrupt(&self) -> bool {
            self.is_writable()
        }

        fn runs_unwatched(&self) -> bool {
            self.unwatched.load(Ordering::SeqCst)
        }
    }

    struct Rig {
        sink: Arc<RecordingSink>,
        connections: Arc<Connections>,
        sessions: Arc<LiveSessions>,
    }

    impl Rig {
        fn new() -> Self {
            let sink = Arc::new(RecordingSink::default());
            let connections = Arc::new(Connections::new());
            let sessions = LiveSessions::new(sink.clone(), connections.clone());
            Self {
                sink,
                connections,
                sessions,
            }
        }

        fn window(&self, id: &str) -> String {
            self.connections.add(id);
            id.to_owned()
        }

        fn object(value: Value) -> Map<String, Value> {
            value.as_object().cloned().unwrap_or_default()
        }

        fn session_event(&self, session: &str, kind: MessageType, payload: Value) {
            self.sessions
                .broadcast_to_session(session, kind, Self::object(payload), None);
        }

        fn pending(&self, session: &str) -> usize {
            self.sessions
                .get_session(session)
                .map_or(0, |s| s.pending_control_requests.len())
        }
    }

    /// Let spawned tasks run to their next await.
    async fn settle() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    /// Let a freshly spawned timer register its sleep, move the paused clock, let what woke run.
    async fn pass(duration: Duration) {
        settle().await;
        tokio::time::advance(duration).await;
        settle().await;
    }

    // --- subscribe / unsubscribe ---------------------------------------------------------------

    #[tokio::test]
    async fn subscribes_a_connection_to_a_session() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        assert_eq!(
            rig.sessions.subscribed_session("w1").as_deref(),
            Some("sess-1")
        );
        assert_eq!(rig.sessions.subscribers("sess-1"), vec!["w1"]);
    }

    #[tokio::test]
    async fn leaves_the_previous_session_when_subscribing_to_a_new_one() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions.subscribe(&w, "sess-2", None);
        assert_eq!(
            rig.sessions.subscribed_session("w1").as_deref(),
            Some("sess-2")
        );
        assert!(rig.sessions.subscribers("sess-1").is_empty());
        assert_eq!(rig.sessions.subscribers("sess-2"), vec!["w1"]);
    }

    #[tokio::test]
    async fn subscribing_to_the_same_session_again_is_a_no_op() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions
            .subscribe(&w, "sess-1", Some("/ignored-by-the-no-op"));
        assert_eq!(rig.sessions.subscribers("sess-1"), vec!["w1"]);
        // Node returns before recording the directory when the window is already there.
        assert_eq!(rig.sessions.get_session("sess-1").unwrap().working_dir, "");
    }

    #[tokio::test]
    async fn unsubscribe_leaves_the_session_and_forgets_the_window() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions.unsubscribe(&w);
        assert_eq!(rig.sessions.subscribed_session("w1"), None);
        assert!(rig.sessions.subscribers("sess-1").is_empty());
        rig.sessions.unsubscribe(&w); // and again: nothing to do
    }

    #[tokio::test]
    async fn a_window_that_is_not_connected_cannot_subscribe() {
        let rig = Rig::new();
        rig.sessions.subscribe("ghost", "sess-1", Some("/p"));
        assert_eq!(rig.sessions.subscribed_session("ghost"), None);
        assert!(rig.sessions.get_session("sess-1").is_none());
    }

    #[tokio::test]
    async fn a_window_that_disconnects_just_before_it_subscribes_stays_unsubscribed() {
        let rig = Rig::new();
        let w = rig.window("w1");
        // The window goes away after the caller decided to subscribe it and before the registry
        // looks at it: the disconnect hook runs with nothing to remove.
        let connections = rig.connections.clone();
        rig.sessions
            .subscribe_after(&w, "sess-1", Some("/p"), move || {
                assert!(connections.remove("w1"));
            });
        assert_eq!(rig.sessions.subscribed_session("w1"), None);
        assert!(rig.sessions.subscribers("sess-1").is_empty());
        assert!(
            rig.sessions.get_session("sess-1").is_none(),
            "no record, and so no cleanup timer and no CLI waiting for the grace period"
        );
    }

    #[tokio::test]
    async fn a_window_that_disconnects_right_after_it_subscribes_is_unsubscribed_by_the_hook() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.connections.remove("w1");
        assert_eq!(rig.sessions.subscribed_session("w1"), None);
        assert!(rig.sessions.subscribers("sess-1").is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn racing_subscribes_and_disconnects_never_leave_a_subscription_behind() {
        for round in 0..200 {
            let rig = Rig::new();
            let id = format!("w{round}");
            rig.window(&id);
            let (sessions, connections) = (rig.sessions.clone(), rig.connections.clone());
            let (subscriber, remover) = (id.clone(), id.clone());
            let a = std::thread::spawn(move || sessions.subscribe(&subscriber, "s", None));
            let b = std::thread::spawn(move || {
                connections.remove(&remover);
            });
            a.join().unwrap();
            b.join().unwrap();
            assert!(!rig.connections.contains(&id));
            assert_eq!(
                rig.sessions.subscribed_session(&id),
                None,
                "round {round}: a closed window is still subscribed"
            );
            assert!(rig.sessions.subscribers("s").is_empty());
        }
    }

    #[tokio::test]
    async fn several_windows_can_watch_one_session() {
        let rig = Rig::new();
        let (a, b) = (rig.window("a"), rig.window("b"));
        rig.sessions.subscribe(&a, "s", None);
        rig.sessions.subscribe(&b, "s", None);
        assert_eq!(rig.sessions.subscribers("s"), vec!["a", "b"]);
        rig.sessions.unsubscribe(&a);
        assert_eq!(rig.sessions.subscribers("s"), vec!["b"]);
    }

    // --- the working directory ----------------------------------------------------------------

    #[tokio::test]
    async fn records_the_directory_a_subscribe_supplies() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", Some("/tmp/project"));
        assert_eq!(
            rig.sessions.get_session("sess-1").unwrap().working_dir,
            "/tmp/project"
        );
    }

    #[tokio::test]
    async fn fills_in_a_directory_on_a_session_that_was_created_without_one() {
        // The case that actually broke: something touches the session first with nothing to offer,
        // and every later subscribe used to leave it empty.
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.get_or_create_session("sess-early", None);
        assert_eq!(
            rig.sessions.get_session("sess-early").unwrap().working_dir,
            ""
        );
        rig.sessions
            .subscribe(&w, "sess-early", Some("/tmp/project"));
        assert_eq!(
            rig.sessions.get_session("sess-early").unwrap().working_dir,
            "/tmp/project"
        );
    }

    #[tokio::test]
    async fn leaves_it_empty_when_no_subscribe_has_supplied_one() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-2", None);
        assert_eq!(rig.sessions.get_session("sess-2").unwrap().working_dir, "");
    }

    #[tokio::test]
    async fn does_not_let_a_later_subscribe_erase_a_directory_already_known() {
        let rig = Rig::new();
        let (first, second) = (rig.window("first"), rig.window("second"));
        rig.sessions
            .subscribe(&first, "sess-3", Some("/tmp/project"));
        rig.sessions.subscribe(&second, "sess-3", None);
        assert_eq!(
            rig.sessions.get_session("sess-3").unwrap().working_dir,
            "/tmp/project"
        );
    }

    // --- session-scoped sends -----------------------------------------------------------------

    #[tokio::test]
    async fn sends_to_all_subscribers_of_a_session_with_the_session_envelope() {
        let rig = Rig::new();
        let (a, b, c) = (rig.window("a"), rig.window("b"), rig.window("c"));
        rig.sessions.subscribe(&a, "sess-1", None);
        rig.sessions.subscribe(&b, "sess-1", None);
        rig.sessions.subscribe(&c, "sess-2", None);

        rig.session_event("sess-1", MessageType::CLI_EVENT, json!({ "data": "hello" }));

        for window in ["a", "b"] {
            let sent = rig.sink.sent_to(window);
            assert_eq!(sent.len(), 1, "{window}");
            assert_eq!(sent[0].kind, "CLI_EVENT");
            assert_eq!(sent[0].session_id.as_deref(), Some("sess-1"));
            assert_eq!(sent[0].request_id, None);
            assert_eq!(sent[0].payload, Some(json!({ "data": "hello" })));
        }
        assert!(rig.sink.sent_to("c").is_empty());
    }

    #[tokio::test]
    async fn excludes_the_specified_connection() {
        let rig = Rig::new();
        let (a, b) = (rig.window("a"), rig.window("b"));
        rig.sessions.subscribe(&a, "sess-1", None);
        rig.sessions.subscribe(&b, "sess-1", None);
        rig.sessions
            .broadcast_to_session("sess-1", MessageType::CLI_EVENT, Map::new(), Some("a"));
        assert!(rig.sink.sent_to("a").is_empty());
        assert_eq!(rig.sink.sent_to("b").len(), 1);
    }

    #[tokio::test]
    async fn a_broadcast_to_a_session_that_does_not_exist_is_a_no_op() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.session_event("nonexistent", MessageType::CLI_EVENT, json!({}));
        assert!(rig.sink.sent_to("w1").is_empty());
        assert!(rig.sessions.get_session("nonexistent").is_none());
    }

    #[tokio::test]
    async fn a_window_stops_hearing_a_session_it_left() {
        let rig = Rig::new();
        let w = rig.window("w1");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions.subscribe(&w, "sess-2", None);
        rig.session_event("sess-1", MessageType::CLI_EVENT, json!({}));
        assert!(rig.sink.sent_to("w1").is_empty());
    }

    // --- the CLI slot --------------------------------------------------------------------------

    #[tokio::test]
    async fn sets_and_gets_the_process_for_a_session() {
        let rig = Rig::new();
        let process = FakeProcess::new(4242);
        rig.sessions.get_or_create_session("sess-1", None);
        rig.sessions.set_process("sess-1", Some(process.clone()));
        let held = rig.sessions.get_process("sess-1").unwrap();
        assert_eq!(held.pid(), Some(4242));
    }

    #[tokio::test]
    async fn there_is_no_process_for_a_session_that_does_not_exist() {
        assert!(Rig::new().sessions.get_process("nonexistent").is_none());
    }

    #[tokio::test]
    async fn set_process_creates_the_record_like_get_or_create_session_does() {
        let rig = Rig::new();
        rig.sessions.set_process("fresh", Some(FakeProcess::new(1)));
        assert!(rig.sessions.get_session("fresh").is_some());
        assert_eq!(rig.sessions.get_session_count(), 1);
    }

    #[tokio::test]
    async fn take_process_empties_the_slot_and_the_mode_it_described() {
        let rig = Rig::new();
        rig.sessions.set_process("s", Some(FakeProcess::new(7)));
        rig.sessions.set_input_mode("s", Some("plan"));
        let taken = rig.sessions.take_process("s").unwrap();
        assert_eq!(taken.pid(), Some(7));
        assert!(rig.sessions.get_process("s").is_none());
        assert_eq!(rig.sessions.get_input_mode("s"), None);
        assert!(rig.sessions.take_process("s").is_none());
        assert!(rig.sessions.take_process("unknown").is_none());
        assert!(
            rig.sessions.get_session("unknown").is_none(),
            "taking creates nothing"
        );
    }

    // `--permission-mode` only applies when the CLI is spawned, so the mode a live process
    // actually runs under has to be remembered to notice a later change (#172).
    #[tokio::test]
    async fn remembers_the_mode_the_live_process_was_spawned_with() {
        let rig = Rig::new();
        rig.sessions
            .set_process("sess-1", Some(FakeProcess::new(1)));
        rig.sessions.set_input_mode("sess-1", Some("plan"));
        assert_eq!(
            rig.sessions.get_input_mode("sess-1").as_deref(),
            Some("plan")
        );
    }

    #[tokio::test]
    async fn a_session_that_never_spawned_a_process_has_no_mode() {
        assert_eq!(Rig::new().sessions.get_input_mode("nonexistent"), None);
    }

    #[tokio::test]
    async fn clears_the_recorded_mode_when_the_process_reference_is_cleared() {
        let rig = Rig::new();
        rig.sessions
            .set_process("sess-1", Some(FakeProcess::new(1)));
        rig.sessions.set_input_mode("sess-1", Some("plan"));
        // The CLI exited - the mode described THAT process, so it must not linger and make the
        // next spawn's mode look unchanged.
        rig.sessions.set_process("sess-1", None);
        assert_eq!(rig.sessions.get_input_mode("sess-1"), None);
    }

    #[tokio::test]
    async fn runtime_sessions_are_those_with_a_process_that_has_a_pid() {
        let rig = Rig::new();
        rig.sessions.set_process("a", Some(FakeProcess::new(11)));
        rig.sessions.get_or_create_session("none", None);
        rig.sessions.set_process(
            "starting",
            Some(Arc::new(FakeProcess {
                pid: None,
                writable: AtomicBool::new(false),
                terminations: AtomicUsize::new(0),
                workflows: Mutex::new(HashSet::new()),
                unwatched: AtomicBool::new(false),
            })),
        );
        rig.sessions.subscribe(&rig.window("w"), "b", Some("/work"));
        rig.sessions.set_process("b", Some(FakeProcess::new(22)));
        assert_eq!(
            rig.sessions.get_runtime_sessions(),
            vec![
                RuntimeSession {
                    session_id: "a".into(),
                    working_dir: "".into(),
                    pid: 11
                },
                RuntimeSession {
                    session_id: "b".into(),
                    working_dir: "/work".into(),
                    pid: 22
                },
            ]
        );
    }

    #[tokio::test]
    async fn the_process_can_say_whether_a_workflow_is_running() {
        let rig = Rig::new();
        let process = FakeProcess::new(1);
        lock(&process.workflows).insert("tool-1".into());
        rig.sessions.set_process("s", Some(process));
        let held = rig.sessions.get_process("s").unwrap();
        assert!(held.is_workflow_running("tool-1"));
        assert!(!held.is_workflow_running("tool-2"));
    }

    // --- findLiveSessionForWorkingDir ----------------------------------------------------------

    #[tokio::test]
    async fn finds_a_session_with_a_writable_cli_for_the_directory() {
        let rig = Rig::new();
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "idle", Some("/work/app"));
        rig.sessions.subscribe(&w, "live", Some("/work/app"));
        rig.sessions.set_process("live", Some(FakeProcess::new(5)));
        rig.sessions
            .get_or_create_session("elsewhere", Some("/work/other"));
        rig.sessions
            .set_process("elsewhere", Some(FakeProcess::new(6)));

        let found = rig
            .sessions
            .find_live_session_for_working_dir("/work/app")
            .unwrap();
        assert_eq!(found.session_id, "live");
        assert!(rig
            .sessions
            .find_live_session_for_working_dir("/work/nowhere")
            .is_none());
    }

    #[tokio::test]
    async fn a_cli_whose_stdin_is_closed_is_not_live() {
        let rig = Rig::new();
        let process = FakeProcess::new(5);
        process.writable.store(false, Ordering::SeqCst);
        rig.sessions.set_process("s", Some(process));
        rig.sessions.get_or_create_session("s", Some("/work"));
        assert!(rig
            .sessions
            .find_live_session_for_working_dir("/work")
            .is_none());
    }

    #[tokio::test]
    async fn the_directory_is_matched_as_a_directory_not_as_a_string() {
        let rig = Rig::new();
        rig.sessions
            .get_or_create_session("s", Some("C:\\Repo\\App"));
        rig.sessions.set_process("s", Some(FakeProcess::new(5)));
        assert!(rig
            .sessions
            .find_live_session_for_working_dir("c:/repo/app/")
            .is_some());
        assert!(rig
            .sessions
            .find_live_session_for_working_dir("c:/repo/other")
            .is_none());
    }

    // --- counters ------------------------------------------------------------------------------

    #[tokio::test]
    async fn counts_sessions_and_streaming_sessions() {
        let rig = Rig::new();
        rig.sessions.get_or_create_session("sess-1", None);
        rig.sessions.get_or_create_session("sess-2", None);
        assert_eq!(rig.sessions.get_session_count(), 2);
        assert_eq!(rig.sessions.get_streaming_session_count(), 0);

        rig.sessions.set_streaming("sess-1", true);
        assert_eq!(rig.sessions.get_streaming_session_count(), 1);
        rig.sessions.set_streaming("sess-1", false);
        assert_eq!(rig.sessions.get_streaming_session_count(), 0);
    }

    #[tokio::test]
    async fn ignores_set_streaming_for_an_unknown_session() {
        let rig = Rig::new();
        rig.sessions.set_streaming("nonexistent", true);
        assert_eq!(rig.sessions.get_streaming_session_count(), 0);
        assert!(rig.sessions.get_session("nonexistent").is_none());
    }

    #[tokio::test]
    async fn clears_the_flag_on_a_stream_end_broadcast_the_process_death_safety_net() {
        let rig = Rig::new();
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions.set_streaming("sess-1", true);
        assert_eq!(rig.sessions.get_streaming_session_count(), 1);
        rig.session_event("sess-1", MessageType::STREAM_END, json!({}));
        assert_eq!(rig.sessions.get_streaming_session_count(), 0);
    }

    #[tokio::test]
    async fn does_not_clear_the_flag_on_other_broadcasts() {
        let rig = Rig::new();
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "sess-1", None);
        rig.sessions.set_streaming("sess-1", true);
        rig.session_event(
            "sess-1",
            MessageType::CLI_EVENT,
            json!({ "type": "assistant" }),
        );
        assert_eq!(rig.sessions.get_streaming_session_count(), 1);
    }

    // --- pending permission requests -----------------------------------------------------------

    #[tokio::test]
    async fn retains_unanswered_raw_cli_requests_by_session_and_clears_them_only_on_resolution_or_turn_end(
    ) {
        let rig = Rig::new();
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "session-a", None);
        let event = json!({
            "type": "control_request", "request_id": "ctrl-a",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash" },
        });
        rig.session_event("session-a", MessageType::CLI_EVENT, event.clone());
        assert_eq!(
            rig.sessions
                .get_session("session-a")
                .unwrap()
                .pending_control_requests
                .get("ctrl-a"),
            event.as_object()
        );
        let pushed = rig.sink.sent_to("w").pop().unwrap();
        assert_eq!(pushed.session_id.as_deref(), Some("session-a"));
        assert_eq!(pushed.payload, Some(event.clone()));

        rig.sessions.subscribe(&w, "session-b", None);
        assert_eq!(rig.pending("session-b"), 0);
        assert_eq!(rig.pending("session-a"), 1);

        rig.session_event(
            "session-a",
            MessageType::PERMISSION_RESOLVED,
            json!({ "controlRequestId": "ctrl-a" }),
        );
        assert_eq!(rig.pending("session-a"), 0);

        rig.session_event("session-a", MessageType::CLI_EVENT, event);
        rig.session_event("session-a", MessageType::STREAM_END, json!({}));
        assert_eq!(rig.pending("session-a"), 0);
    }

    #[tokio::test]
    async fn pending_requests_are_kept_in_the_order_they_arrived_and_a_repeat_keeps_its_place() {
        let rig = Rig::new();
        let ask = |id: &str, tool: &str| {
            json!({ "type": "control_request", "request_id": id,
                     "request": { "subtype": "can_use_tool", "tool_name": tool } })
        };
        rig.sessions.get_or_create_session("s", None);
        rig.session_event("s", MessageType::CLI_EVENT, ask("one", "Bash"));
        rig.session_event("s", MessageType::CLI_EVENT, ask("two", "Edit"));
        rig.session_event("s", MessageType::CLI_EVENT, ask("one", "Write"));
        let record = rig.sessions.get_session("s").unwrap();
        let tools: Vec<_> = record
            .pending_control_requests
            .values()
            .map(|p| p["request"]["tool_name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(tools, vec!["Write", "Edit"]);
    }

    #[tokio::test]
    async fn a_cancel_request_forgets_its_permission_request() {
        let rig = Rig::new();
        rig.sessions.get_or_create_session("s", None);
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "control_request", "request_id": "a", "request": { "subtype": "can_use_tool" } }),
        );
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "control_cancel_request", "request_id": "a" }),
        );
        assert_eq!(rig.pending("s"), 0);
    }

    #[tokio::test]
    async fn only_the_turns_own_result_clears_the_pending_requests_not_a_subagents() {
        let rig = Rig::new();
        rig.sessions.get_or_create_session("s", None);
        let ask = json!({ "type": "control_request", "request_id": "a",
                           "request": { "subtype": "can_use_tool" } });
        rig.session_event("s", MessageType::CLI_EVENT, ask);
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "result", "parent_tool_use_id": "t1" }),
        );
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "result", "parentToolUseID": "t2" }),
        );
        assert_eq!(
            rig.pending("s"),
            1,
            "a subagent's result is not the end of the turn"
        );
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "result", "parent_tool_use_id": null }),
        );
        assert_eq!(rig.pending("s"), 0);
    }

    #[tokio::test]
    async fn other_control_requests_are_not_remembered() {
        let rig = Rig::new();
        rig.sessions.get_or_create_session("s", None);
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "control_request", "request_id": "a", "request": { "subtype": "initialize" } }),
        );
        rig.session_event(
            "s",
            MessageType::CLI_EVENT,
            json!({ "type": "control_request", "request": { "subtype": "can_use_tool" } }),
        );
        assert_eq!(rig.pending("s"), 0);
    }

    // --- the cleanup countdown -----------------------------------------------------------------

    #[tokio::test(start_paused = true)]
    async fn cleans_a_session_up_30_seconds_after_its_last_subscriber_left() {
        let rig = Rig::new();
        let w = rig.window("w");
        let process = FakeProcess::new(91002);
        rig.sessions.subscribe(&w, "closed-tab", None);
        rig.sessions
            .set_process("closed-tab", Some(process.clone()));
        let cleaned = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&cleaned);
        rig.sessions
            .on_cleanup(move |id| lock(&seen).push(id.to_owned()));
        let recovered = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&recovered);
        rig.sessions.set_cancel_recovery(
            "closed-tab",
            Some(Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            })),
        );

        rig.connections.remove("w"); // the window closes: the disconnect hook unsubscribes it
        pass(Duration::from_millis(29_999)).await;
        assert!(rig.sessions.get_session("closed-tab").is_some());
        assert_eq!(process.terminated(), 0);

        pass(Duration::from_millis(2)).await;
        assert!(rig.sessions.get_session("closed-tab").is_none());
        assert_eq!(process.terminated(), 1);
        assert_eq!(*lock(&cleaned), vec!["closed-tab"]);
        assert_eq!(recovered.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_subscriber_back_within_the_grace_period_cancels_the_cleanup() {
        let rig = Rig::new();
        let process = FakeProcess::new(1);
        rig.sessions.subscribe(&rig.window("w1"), "s", None);
        rig.sessions.set_process("s", Some(process.clone()));
        rig.sessions.unsubscribe("w1");

        pass(Duration::from_secs(20)).await;
        rig.sessions.subscribe(&rig.window("w2"), "s", None);
        pass(Duration::from_secs(60)).await;

        assert!(rig.sessions.get_session("s").is_some());
        assert_eq!(process.terminated(), 0);
        assert_eq!(rig.sessions.subscribers("s"), vec!["w2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_countdown_that_was_cancelled_cannot_cut_a_later_one_short() {
        let rig = Rig::new();
        let process = FakeProcess::new(1);
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "s", None);
        rig.sessions.set_process("s", Some(process.clone()));
        rig.sessions.unsubscribe(&w); // countdown #1 starts at t=0
        pass(Duration::from_secs(29)).await;
        rig.sessions.subscribe(&w, "s", None); // cancelled
        rig.sessions.unsubscribe(&w); // countdown #2 starts at t=29
        pass(Duration::from_secs(2)).await; // t=31: #1 would have fired
        assert!(rig.sessions.get_session("s").is_some());
        pass(Duration::from_secs(27)).await; // t=58
        assert!(rig.sessions.get_session("s").is_some());
        pass(Duration::from_secs(2)).await; // t=60: #2 (due at 59) fires
        assert!(rig.sessions.get_session("s").is_none());
        assert_eq!(process.terminated(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_session_is_kept_while_another_window_still_watches_it() {
        let rig = Rig::new();
        let process = FakeProcess::new(1);
        let (a, b) = (rig.window("a"), rig.window("b"));
        rig.sessions.subscribe(&a, "s", None);
        rig.sessions.subscribe(&b, "s", None);
        rig.sessions.set_process("s", Some(process.clone()));
        rig.connections.remove("a");
        pass(Duration::from_secs(120)).await;
        assert!(rig.sessions.get_session("s").is_some());
        assert_eq!(process.terminated(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn switching_a_window_to_another_session_starts_the_countdown_for_the_one_it_left() {
        let rig = Rig::new();
        let process = FakeProcess::new(1);
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "old", None);
        rig.sessions.set_process("old", Some(process.clone()));
        rig.sessions.subscribe(&w, "new", None);
        pass(Duration::from_secs(31)).await;
        assert!(rig.sessions.get_session("old").is_none());
        assert_eq!(process.terminated(), 1);
        assert!(rig.sessions.get_session("new").is_some());
    }

    // H2: a window is only a watcher. Moving it to another chat used to stop the built-in agent's
    // turn and every child under it 30 seconds later.
    #[tokio::test(start_paused = true)]
    async fn work_that_runs_unwatched_goes_on_and_the_session_goes_once_it_has_ended() {
        let rig = Rig::new();
        let w = rig.window("w");
        let turn = FakeProcess::agent_turn();
        rig.sessions.subscribe(&w, "agent", None);
        rig.sessions.set_process("agent", Some(turn.clone()));
        let cleaned = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&cleaned);
        rig.sessions.on_cleanup(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        rig.sessions.subscribe(&w, "other", None);
        for _ in 0..10 {
            pass(SESSION_CLEANUP_GRACE).await;
        }
        assert!(rig.sessions.get_session("agent").is_some());
        assert_eq!(turn.terminated(), 0);
        assert_eq!(
            cleaned.load(Ordering::SeqCst),
            0,
            "its queue was not cancelled either"
        );

        // The turn ends: its runtime empties the slot, and the next countdown cleans up.
        turn.unwatched.store(false, Ordering::SeqCst);
        rig.sessions.set_process("agent", None);
        pass(SESSION_CLEANUP_GRACE + Duration::from_secs(1)).await;
        assert!(rig.sessions.get_session("agent").is_none());
        assert_eq!(cleaned.load(Ordering::SeqCst), 1);
        assert_eq!(turn.terminated(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_watcher_back_while_unwatched_work_runs_stops_the_countdown() {
        let rig = Rig::new();
        let w = rig.window("w");
        rig.sessions.subscribe(&w, "agent", None);
        rig.sessions
            .set_process("agent", Some(FakeProcess::agent_turn()));
        rig.sessions.unsubscribe(&w);
        pass(SESSION_CLEANUP_GRACE * 3).await;
        rig.sessions.subscribe(&w, "agent", None);
        rig.sessions.set_process("agent", None);
        pass(SESSION_CLEANUP_GRACE * 3).await;
        assert!(rig.sessions.get_session("agent").is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn between_two_unwatched_turns_a_waiting_message_keeps_the_session() {
        let rig = Rig::new();
        let w = rig.window("w");
        let waiting = Arc::new(AtomicBool::new(true));
        let queue = Arc::clone(&waiting);
        rig.sessions
            .keep_while(move |id| id == "agent" && queue.load(Ordering::SeqCst));
        rig.sessions.subscribe(&w, "agent", None);
        rig.sessions
            .set_process("agent", Some(FakeProcess::agent_turn()));
        rig.sessions.set_process("agent", None);
        rig.sessions.unsubscribe(&w);
        pass(SESSION_CLEANUP_GRACE * 4).await;
        assert!(rig.sessions.get_session("agent").is_some());
        waiting.store(false, Ordering::SeqCst);
        pass(SESSION_CLEANUP_GRACE + Duration::from_secs(1)).await;
        assert!(rig.sessions.get_session("agent").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_cli_session_is_cleaned_up_whatever_the_keep_checks_say() {
        let rig = Rig::new();
        let w = rig.window("w");
        let process = FakeProcess::new(1);
        rig.sessions.keep_while(|_| true);
        rig.sessions.subscribe(&w, "cli", None);
        rig.sessions.set_process("cli", Some(process.clone()));
        rig.sessions.unsubscribe(&w);
        pass(SESSION_CLEANUP_GRACE + Duration::from_secs(1)).await;
        assert!(rig.sessions.get_session("cli").is_none());
        assert_eq!(process.terminated(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_nobody_subscribed_to_is_not_on_a_countdown() {
        let rig = Rig::new();
        rig.sessions
            .set_process("orphan", Some(FakeProcess::new(1)));
        pass(Duration::from_secs(300)).await;
        assert!(rig.sessions.get_session("orphan").is_some());
    }

    // --- the spawned set ------------------------------------------------------------------------

    #[tokio::test]
    async fn remembers_which_sessions_were_spawned() {
        let rig = Rig::new();
        assert!(!rig.sessions.was_spawned("s"));
        rig.sessions.mark_session_as_spawned("s");
        assert!(rig.sessions.was_spawned("s"));
        assert!(!rig.sessions.was_spawned("other"));
    }

    // --- shutdown -------------------------------------------------------------------------------

    #[tokio::test(start_paused = true)]
    async fn shutdown_terminates_every_cli_and_empties_the_registry() {
        let rig = Rig::new();
        let (one, two) = (FakeProcess::new(1), FakeProcess::new(2));
        rig.sessions.subscribe(&rig.window("w"), "a", None);
        rig.sessions.set_process("a", Some(one.clone()));
        rig.sessions.set_process("b", Some(two.clone()));
        let recovered = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&recovered);
        rig.sessions.set_cancel_recovery(
            "b",
            Some(Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            })),
        );
        rig.sessions.unsubscribe("w"); // a countdown is running for "a"

        rig.sessions.shutdown().await;
        rig.sessions.shutdown().await; // a second call does not repeat anything

        assert_eq!((one.terminated(), two.terminated()), (1, 1));
        assert_eq!(recovered.load(Ordering::SeqCst), 1);
        assert_eq!(rig.sessions.get_session_count(), 0);
        assert!(rig.sessions.is_shutting_down());
        pass(Duration::from_secs(60)).await;
        assert_eq!(one.terminated(), 1, "the countdown died with the registry");
    }

    #[tokio::test]
    async fn terminates_a_late_process_registration_after_shutdown_instead_of_resurrecting_a_session(
    ) {
        let rig = Rig::new();
        rig.sessions.shutdown().await;
        let late = FakeProcess::new(91005);
        rig.sessions.set_process("late", Some(late.clone()));
        settle().await;
        assert_eq!(late.terminated(), 1);
        assert!(rig.sessions.get_process("late").is_none());
        assert!(rig.sessions.get_session("late").is_none());
    }
}
