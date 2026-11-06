//! The task limiter: how many turns run at once, and in what order the rest wait.
//!
//! Ports `backend/src/core/features/task-limiter.ts` and its three test files
//! (`task-limiter.test.ts`, `task-limiter.queue.test.ts`, `task-limiter.steering.test.ts`).
//!
//! It limits active **turns**, not retained idle CLI processes. A turn is a unit of work: an async
//! closure that starts (or reuses) the session's CLI and writes the prompt to it. At most one turn
//! per session is active, at most `limit` overall; the rest wait in FIFO order. A turn holds its
//! slot until the CLI says it is over (the `result` event or the process closing), never merely
//! until the write to stdin returned.
//!
//! # Threading, and what the Node code got for free
//!
//! Every mutation is synchronous and happens under one lock, exactly as every mutation ran to
//! completion in one JavaScript turn. The `changed` notification is raised inside that lock, in the
//! order the changes happened, so a listener sees the queue go through the same states in the same
//! order as it did in Node. The price is a rule: **the callbacks the limiter calls with its lock
//! held - `changed`, [`Steering::validate`], [`Steering::accepted`], [`PendingMessage::updated`] -
//! must not call back into the limiter** (they broadcast, they read the session). Work closures,
//! error callbacks and [`Steering::write`] run outside the lock and may call anything.
//!
//! Work runs on the Tokio runtime the limiter was made on, in its own task: a panicking turn fails
//! that turn (state `failed`, slot released, the error callback told) instead of leaving the slot
//! occupied for ever.

use super::types::{
    QueuedMessage, QueuedPrompt, RuntimeTask, RuntimeTaskSnapshot, RuntimeTaskState,
};
use crate::app_update::{GateSlot, InstallGate, INSTALLING};
use crate::sessions::js::js_trim_start;
use crate::time::now_millis;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::runtime::Handle;

/// How many tasks the queue holds, queued and running together.
const MAX_TASKS: usize = 128;
/// The limit new limiters start with (`runtimeTasks` created them with 2).
pub const DEFAULT_LIMIT: u32 = 2;
pub const MIN_LIMIT: u32 = 1;
pub const MAX_LIMIT: u32 = 16;

/// The children of one native root run: a key the run's entries share, and how many of them run
/// at once. Children follow this limit and not the global one, which is for the turns of chats;
/// the rest wait in the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeGroup {
    pub key: String,
    pub limit: u32,
}

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Why a turn failed to start. The text is what the task records as its `error`; the value itself
/// goes to the turn's [`OnError`] callback, where it can be told apart by type
/// (`error.downcast_ref::<StartDeclined>()`, Node's `instanceof StartDeclined`).
pub type WorkError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// What a limiter operation refuses with. The text is the message the UI shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TaskError(pub String);

impl From<TaskError> for crate::router::HandlerError {
    fn from(error: TaskError) -> Self {
        Self(error.0)
    }
}

fn out_of_range() -> TaskError {
    TaskError("Concurrent tasks must be between 1 and 16.".into())
}

/// `Number.isInteger(limit) && 1 <= limit <= 16` for a number that came out of JSON (a request
/// payload or the persisted settings file). `2` and `2.0` are the same number in JavaScript.
pub fn limit_from_json(value: Option<&Value>) -> Result<u32, TaskError> {
    let number = value.and_then(Value::as_f64).ok_or_else(out_of_range)?;
    let in_range =
        number.fract() == 0.0 && (f64::from(MIN_LIMIT)..=f64::from(MAX_LIMIT)).contains(&number);
    if in_range {
        Ok(number as u32)
    } else {
        Err(out_of_range())
    }
}

fn validate_limit(limit: u32) -> Result<(), TaskError> {
    if (MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
        Ok(())
    } else {
        Err(out_of_range())
    }
}

/// Asks, and claims: `true` means the turn was stopped and must not write anything. A user send
/// calls it as the very last thing before it writes; a `false` answer claims the turn for the CLI
/// (from then on a Stop waits for the CLI's result instead of ending the turn at once).
pub type IsCancelled = Arc<dyn Fn() -> bool + Send + Sync>;

type WorkFn = Box<dyn FnOnce(IsCancelled) -> BoxFuture<Result<bool, WorkError>> + Send + 'static>;

/// A turn's work. Resolve `Ok(true)` only once the prompt was actually written to the CLI;
/// `Ok(false)` means nothing was written (the turn was cancelled first), and `Err` is a failed
/// start.
pub struct Work(WorkFn);

impl Work {
    pub fn new<F, Fut>(work: F) -> Self
    where
        F: FnOnce(IsCancelled) -> Fut + Send + 'static,
        Fut: Future<Output = Result<bool, WorkError>> + Send + 'static,
    {
        Self(Box::new(move |is_cancelled| Box::pin(work(is_cancelled))))
    }
}

/// Called once, outside the lock, when the work failed to start. It is not called for a turn that
/// was cancelled or whose slot was released while it started.
pub type OnError = Box<dyn FnOnce(WorkError) + Send + 'static>;

/// `changed(snapshot)`: raised, in order, on every change of the queue.
pub type OnChanged = Arc<dyn Fn(&RuntimeTaskSnapshot) + Send + Sync>;

/// How a message waiting in the queue is delivered into a turn that is already running
/// (`Steering`). It only exists for user messages.
#[derive(Clone)]
pub struct Steering {
    /// Throws (here: returns the reason) when the message cannot be steered now - a slash command
    /// or API recovery. Nothing is changed when it refuses. Runs under the limiter's lock.
    pub validate: Arc<dyn Fn() -> Result<(), String> + Send + Sync>,
    /// Writes the message to the CLI, tagged with the given id (the task id), and resolves
    /// `Ok(true)` once the CLI has it. An `Err` or `Ok(false)` fails the message; it is never
    /// written again, because a pipe failure can be ambiguous.
    pub write: Arc<dyn Fn(String) -> BoxFuture<Result<bool, String>> + Send + Sync>,
    /// The CLI consumed the message at a safe boundary. Runs under the limiter's lock.
    pub accepted: Arc<dyn Fn() + Send + Sync>,
    /// The message is not written into the running turn: `write` asks that turn to end at its next
    /// boundary, and the message starts as the session's next turn, ahead of its other messages.
    /// Until it starts it is still a waiting message, so it can be cancelled and a failed `write`
    /// leaves it queued.
    pub next_turn: bool,
}

impl Steering {
    /// Steering for a runtime whose turn ends so that the message can start ([`Self::next_turn`]).
    pub fn for_next_turn<W, Fut>(
        validate: impl Fn() -> Result<(), String> + Send + Sync + 'static,
        write: W,
    ) -> Self
    where
        W: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<bool, String>> + Send + 'static,
    {
        Self {
            next_turn: true,
            ..Self::new(validate, write, || {})
        }
    }

    pub fn new<W, Fut>(
        validate: impl Fn() -> Result<(), String> + Send + Sync + 'static,
        write: W,
        accepted: impl Fn() + Send + Sync + 'static,
    ) -> Self
    where
        W: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<bool, String>> + Send + 'static,
    {
        Self {
            validate: Arc::new(validate),
            write: Arc::new(move |message_id| Box::pin(write(message_id))),
            accepted: Arc::new(accepted),
            next_turn: false,
        }
    }
}

/// The prompt behind a user send, shared with whoever delivers it: a merge rewrites this value, and
/// the delivery reads it at the moment it writes.
pub type SharedPrompt = Arc<Mutex<QueuedPrompt>>;

/// A user send that can be listed, reordered and merged while it waits.
#[derive(Clone)]
pub struct PendingMessage {
    pub prompt: SharedPrompt,
    /// The prompt was rewritten (a merge made it the target). Runs under the limiter's lock.
    pub updated: Arc<dyn Fn() + Send + Sync>,
}

impl PendingMessage {
    pub fn new(prompt: QueuedPrompt, updated: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            prompt: Arc::new(Mutex::new(prompt)),
            updated: Arc::new(updated),
        }
    }
}

/// What every turn has: where it runs, what it does, and what to do when it cannot start.
pub struct TurnRequest {
    pub session_id: String,
    pub working_dir: String,
    pub work: Work,
    pub on_error: OnError,
}

impl TurnRequest {
    pub fn new(
        session_id: impl Into<String>,
        working_dir: impl Into<String>,
        work: Work,
        on_error: impl FnOnce(WorkError) + Send + 'static,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            working_dir: working_dir.into(),
            work,
            on_error: Box::new(on_error),
        }
    }
}

/// What makes a turn a user send.
pub struct UserTurn {
    /// The id the window gave the message; empty means none.
    pub user_message_id: String,
    pub steering: Option<Steering>,
    pub message: Option<PendingMessage>,
}

/// How a turn that held a slot ended (`'completed' | 'failed' | 'cancelled'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed,
    Cancelled,
}

impl Outcome {
    fn state(self) -> RuntimeTaskState {
        match self {
            Self::Completed => RuntimeTaskState::Completed,
            Self::Failed => RuntimeTaskState::Failed,
            Self::Cancelled => RuntimeTaskState::Cancelled,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// `entry.cancelled` and `entry.claimed`. Kept apart from the queue state because the work
/// closure reads and sets them (through [`IsCancelled`]) after the entry may have left the queue,
/// and because "not cancelled, so claim it" must be one step.
#[derive(Default)]
struct Flags {
    cancelled: bool,
    claimed: bool,
}

type SharedFlags = Arc<Mutex<Flags>>;

struct Entry {
    task: RuntimeTask,
    /// Taken when the turn starts.
    work: Option<Work>,
    /// Taken when the turn starts.
    on_error: Option<OnError>,
    flags: SharedFlags,
    process_id: Option<u32>,
    message: Option<PendingMessage>,
    steering: Option<Steering>,
    /// Messages written to this turn's CLI that it has not acknowledged yet, oldest first.
    pending_steers: Vec<String>,
    result_pending: bool,
    native_group: Option<NativeGroup>,
    resume: Option<tokio::sync::oneshot::Sender<bool>>,
    /// A built-in turn's `turn_started` record, which holds this message, is on disk
    /// ([`TaskLimiter::message_journaled`]). Until then the message is still listed as waiting.
    journaled: bool,
}

impl Entry {
    fn cancelled(&self) -> bool {
        lock(&self.flags).cancelled
    }

    /// Marks the entry cancelled and says whether its turn had claimed the CLI by then.
    fn cancel(&self) -> bool {
        let mut flags = lock(&self.flags);
        flags.cancelled = true;
        flags.claimed
    }
}

struct State {
    limit: u32,
    /// In admission order. A `Map` in Node, where order is the delivery order.
    entries: Vec<Entry>,
    /// session id -> id of the entry holding that session's slot.
    active: HashMap<String, String>,
    closed: bool,
}

impl State {
    fn position(&self, task_id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.task.id == task_id)
    }

    fn get(&self, task_id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.task.id == task_id)
    }

    fn get_mut(&mut self, task_id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.task.id == task_id)
    }

    fn has(&self, task_id: &str) -> bool {
        self.position(task_id).is_some()
    }

    /// The entry holding `session_id`'s slot.
    fn owner(&self, session_id: &str) -> Option<&Entry> {
        self.active.get(session_id).and_then(|id| self.get(id))
    }

    fn owner_mut(&mut self, session_id: &str) -> Option<&mut Entry> {
        let id = self.active.get(session_id)?.clone();
        self.get_mut(&id)
    }

    fn is_active(&self, session_id: &str, task_id: &str) -> bool {
        self.active.get(session_id).is_some_and(|id| id == task_id)
    }

    /// Puts a waiting message ahead of its session's other waiting messages, so it starts next.
    fn move_to_front_of_session(&mut self, task_id: &str, session_id: &str) {
        let first = self.entries.iter().position(|e| {
            e.task.session_id == session_id && e.task.state == RuntimeTaskState::Queued
        });
        if let (Some(first), Some(from)) = (first, self.position(task_id)) {
            let entry = self.entries.remove(from);
            self.entries.insert(first, entry);
        }
    }

    /// Slots of the global limit in use: running turns that are not a native child.
    fn occupied(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.native_group.is_none() && self.holds_slot(e))
            .count()
    }

    /// Children of `key` that are running.
    fn group_running(&self, key: &str) -> usize {
        self.entries
            .iter()
            .filter(|e| e.native_group.as_ref().is_some_and(|g| g.key == key) && self.holds_slot(e))
            .count()
    }

    fn holds_slot(&self, entry: &Entry) -> bool {
        self.is_active(&entry.task.session_id, &entry.task.id)
            && entry.task.slot_held != Some(false)
    }

    fn snapshot(&self) -> RuntimeTaskSnapshot {
        RuntimeTaskSnapshot {
            limit: self.limit,
            tasks: self.entries.iter().map(|e| e.task.clone()).collect(),
            changed_task: None,
        }
    }

    /// `editableEntries`: this session's user slots that still wait and are not being steered.
    fn editable(&self, session_id: &str) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| is_editable(e, session_id))
            .collect()
    }
}

/// The message was written into the running turn, so the runtime holds it and it cannot start or be
/// cancelled here.
fn written_into_turn(entry: &Entry) -> bool {
    entry.task.steering && !entry.steering.as_ref().is_some_and(|s| s.next_turn)
}

fn is_editable(entry: &Entry, session_id: &str) -> bool {
    entry.task.session_id == session_id
        && entry.task.state == RuntimeTaskState::Queued
        && !entry.task.steering
        && entry.task.user_message_id.is_some()
}

struct Inner {
    state: Mutex<State>,
    runtime: Handle,
    changed: OnChanged,
    /// The installing gate: no turn is admitted while the app is being updated.
    gate: GateSlot,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// `emit(changedTask?)`: the whole queue as it is now, plus the task that changed.
    fn emit(&self, state: &State, changed_task: Option<&RuntimeTask>) {
        let mut snapshot = state.snapshot();
        snapshot.changed_task = changed_task.cloned();
        (self.changed)(&snapshot);
    }

    /// `finish(entry, state, error?)` for an entry that is in the queue: the end of a task. If it
    /// held its session's slot the slot is freed and every message steered into it that the CLI
    /// never consumed is finished first; then the entry leaves the queue and its end is announced.
    fn finish(
        &self,
        state: &mut State,
        task_id: &str,
        end: RuntimeTaskState,
        error: Option<String>,
    ) {
        let Some(index) = state.position(task_id) else {
            return;
        };
        let (session_id, was_active, cancelled, unconsumed) = {
            let entry = &state.entries[index];
            (
                entry.task.session_id.clone(),
                state.is_active(&entry.task.session_id, task_id),
                entry.cancelled(),
                entry.pending_steers.clone(),
            )
        };
        if was_active {
            state.active.remove(&session_id);
            for pending in unconsumed {
                if state.has(&pending) {
                    let outcome = if cancelled {
                        RuntimeTaskState::Cancelled
                    } else {
                        RuntimeTaskState::Failed
                    };
                    self.finish(
                        state,
                        &pending,
                        outcome,
                        Some("Claude stopped before consuming the message.".into()),
                    );
                }
            }
        }
        let Some(index) = state.position(task_id) else {
            return;
        };
        let mut entry = state.entries.remove(index);
        if let Some(resume) = entry.resume.take() {
            let _ = resume.send(false);
        }
        Self::end(&mut entry, end, error);
        self.emit(state, Some(&entry.task));
    }

    /// The tail of `finish` for an entry that already left the queue (a merged message).
    fn end(entry: &mut Entry, end: RuntimeTaskState, error: Option<String>) {
        entry.task.state = end;
        if let Some(error) = error {
            entry.task.error = Some(error);
        }
    }

    /// `pump()`: start, in queue order, every waiting task that a slot and its session allow.
    fn pump(self: &Arc<Self>, state: &mut State) {
        if state.closed {
            return;
        }
        for index in 0..state.entries.len() {
            let candidate = &state.entries[index];
            // A child waits for its group, any other turn for the global limit.
            let full = match &candidate.native_group {
                Some(group) => state.group_running(&group.key) >= group.limit as usize,
                None => state.occupied() >= state.limit as usize,
            };
            if full {
                continue;
            }
            if candidate.task.state == RuntimeTaskState::Resuming {
                let entry = &mut state.entries[index];
                entry.task.slot_held = Some(true);
                entry.task.state = RuntimeTaskState::Running;
                if let Some(resume) = entry.resume.take() {
                    let _ = resume.send(true);
                }
                let task = entry.task.clone();
                self.emit(state, Some(&task));
                continue;
            }
            let entry = &mut state.entries[index];
            if entry.task.state != RuntimeTaskState::Queued
                || written_into_turn(entry)
                || state.active.contains_key(&entry.task.session_id)
            {
                continue;
            }
            state
                .active
                .insert(entry.task.session_id.clone(), entry.task.id.clone());
            if entry.task.native.is_some() {
                entry.task.slot_held = Some(true);
            }
            entry.task.steering = false;
            entry.task.state = RuntimeTaskState::Starting;
            entry.task.started_at = Some(now_millis());
            let (task, work, on_error, flags) = (
                entry.task.clone(),
                entry.work.take(),
                entry.on_error.take(),
                Arc::clone(&entry.flags),
            );
            self.emit(state, Some(&task));
            let inner = Arc::clone(self);
            self.runtime.spawn(async move {
                inner
                    .run(task.id, task.session_id, work, on_error, flags)
                    .await;
            });
        }
    }

    /// The asynchronous half of a start (`Promise.resolve().then(async () => ...)`).
    async fn run(
        self: Arc<Self>,
        task_id: String,
        session_id: String,
        work: Option<Work>,
        on_error: Option<OnError>,
        flags: SharedFlags,
    ) {
        if !self.lock().is_active(&session_id, &task_id) {
            return;
        }
        let cancelled = lock(&flags).cancelled;
        let result = match work {
            Some(work) if !cancelled => Self::run_work(work, &flags).await,
            _ => Ok(false),
        };
        let mut state = self.lock();
        match result {
            Ok(started) => {
                if !state.is_active(&session_id, &task_id) {
                    return;
                }
                if !started {
                    self.finish(&mut state, &task_id, RuntimeTaskState::Cancelled, None);
                    self.pump(&mut state);
                } else if let Some(entry) = state.get_mut(&task_id) {
                    if matches!(
                        entry.task.state,
                        RuntimeTaskState::Waiting | RuntimeTaskState::Resuming
                    ) {
                        return;
                    }
                    let stopping = lock(&flags).cancelled;
                    entry.task.state = if stopping {
                        RuntimeTaskState::Stopping
                    } else {
                        RuntimeTaskState::Running
                    };
                    let task = entry.task.clone();
                    self.emit(&state, Some(&task));
                }
            }
            Err(error) => {
                if state.has(&task_id) {
                    self.finish(
                        &mut state,
                        &task_id,
                        RuntimeTaskState::Failed,
                        Some(error.to_string()),
                    );
                    self.pump(&mut state);
                }
                drop(state);
                if let Some(on_error) = on_error {
                    on_error(error);
                }
            }
        }
    }

    /// Runs the work in a task of its own, so a panic is an error of this turn and not the end of
    /// whatever was driving it.
    async fn run_work(work: Work, flags: &SharedFlags) -> Result<bool, WorkError> {
        let is_cancelled: IsCancelled = {
            let flags = Arc::clone(flags);
            Arc::new(move || {
                let mut flags = lock(&flags);
                if !flags.cancelled {
                    flags.claimed = true;
                }
                flags.cancelled
            })
        };
        match tokio::spawn(async move { (work.0)(is_cancelled).await }).await {
            Ok(result) => result,
            Err(join) => Err(describe_panic(join).into()),
        }
    }
}

fn describe_panic(join: tokio::task::JoinError) -> String {
    match join.try_into_panic() {
        Ok(payload) => {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned());
            match detail {
                Some(detail) => format!("The task panicked: {detail}"),
                None => "The task panicked.".into(),
            }
        }
        Err(_) => "The task was aborted.".into(),
    }
}

/// The queue. Cheap to clone; every clone is the same queue.
#[derive(Clone)]
pub struct TaskLimiter {
    inner: Arc<Inner>,
}

impl TaskLimiter {
    /// A limiter that runs its work on the Tokio runtime it is made on (it must be made inside
    /// one). `limit` is 1 to 16.
    pub fn new(limit: u32, changed: OnChanged) -> Result<Self, TaskError> {
        validate_limit(limit)?;
        Ok(Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    limit,
                    entries: Vec::new(),
                    active: HashMap::new(),
                    closed: false,
                }),
                runtime: Handle::current(),
                changed,
                gate: GateSlot::default(),
            }),
        })
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.inner.gate.set(gate);
    }

    /// A limiter nobody listens to (`changed` defaulted to a no-op in Node).
    pub fn quiet(limit: u32) -> Result<Self, TaskError> {
        Self::new(limit, Arc::new(|_| {}))
    }

    pub fn snapshot(&self) -> RuntimeTaskSnapshot {
        self.inner.lock().snapshot()
    }

    /// Lowering the limit never interrupts a running turn; raising it starts waiting ones now.
    pub fn set_limit(&self, limit: u32) -> Result<(), TaskError> {
        validate_limit(limit)?;
        let mut state = self.inner.lock();
        state.limit = limit;
        self.inner.emit(&state, None);
        self.inner.pump(&mut state);
        Ok(())
    }

    /// Internal work (a held message, a notification): FIFO with everything else, never a
    /// candidate for the editable queue.
    pub fn enqueue(&self, turn: TurnRequest) -> Result<RuntimeTask, TaskError> {
        self.admit(turn, None, None, None)
    }

    /// Every user send gets its own FIFO slot without interrupting active work. The returned task
    /// is as the queue left it after admission: already `starting` when a slot was free.
    pub fn enqueue_user(
        &self,
        turn: TurnRequest,
        user: UserTurn,
    ) -> Result<RuntimeTask, TaskError> {
        self.admit(turn, Some(user), None, None)
    }

    fn admit(
        &self,
        turn: TurnRequest,
        user: Option<UserTurn>,
        native: Option<super::types::NativeTaskRelationship>,
        native_group: Option<NativeGroup>,
    ) -> Result<RuntimeTask, TaskError> {
        let mut state = self.inner.lock();
        if state.closed {
            return Err(TaskError("The backend is shutting down.".into()));
        }
        // Looked at under the lock that `snapshot` (the busy check of an app update) reads the
        // queue through: a turn is either in the queue before the gate goes up, and the install
        // waits for it, or it is refused here.
        if self.inner.gate.is_up() {
            return Err(TaskError(INSTALLING.into()));
        }
        if state.entries.len() >= MAX_TASKS {
            return Err(TaskError(
                "The local task queue is full. Cancel a queued task before sending again.".into(),
            ));
        }
        let (user_message_id, steering, message) = match user {
            Some(user) => (
                Some(user.user_message_id).filter(|id| !id.is_empty()),
                user.steering,
                user.message,
            ),
            None => (None, None, None),
        };
        let task = RuntimeTask {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: turn.session_id,
            working_dir: turn.working_dir,
            state: RuntimeTaskState::Queued,
            created_at: now_millis(),
            user_message_id,
            started_at: None,
            steering: false,
            replaced_by: None,
            error: None,
            slot_held: native.as_ref().map(|_| false),
            native,
        };
        let id = task.id.clone();
        state.entries.push(Entry {
            task: task.clone(),
            work: Some(turn.work),
            on_error: Some(turn.on_error),
            flags: Arc::default(),
            process_id: None,
            message,
            steering,
            pending_steers: Vec::new(),
            result_pending: false,
            native_group,
            resume: None,
            journaled: false,
        });
        self.inner.emit(&state, Some(&task));
        self.inner.pump(&mut state);
        Ok(state.get(&id).map_or(task, |entry| entry.task.clone()))
    }

    /// Opt-in native identity. Internal child work must be annotated before admission.
    pub fn enqueue_native(
        &self,
        turn: TurnRequest,
        native: super::types::NativeTaskRelationship,
        group: Option<NativeGroup>,
    ) -> Result<RuntimeTask, TaskError> {
        self.admit_native(turn, native, group)
    }
    fn admit_native(
        &self,
        turn: TurnRequest,
        native: super::types::NativeTaskRelationship,
        group: Option<NativeGroup>,
    ) -> Result<RuntimeTask, TaskError> {
        self.admit(turn, None, Some(native), group)
    }
    pub fn set_native(
        &self,
        session: &str,
        expected: &str,
        native: super::types::NativeTaskRelationship,
        group: Option<NativeGroup>,
    ) -> Result<(), TaskError> {
        let mut state = self.inner.lock();
        let entry = state
            .get_mut(expected)
            .filter(|e| e.task.session_id == session)
            .ok_or_else(|| TaskError("Native task is stale".into()))?;
        entry.task.native = Some(native);
        if entry.task.state == RuntimeTaskState::Starting {
            entry.task.state = RuntimeTaskState::Running;
        }
        entry.task.slot_held = Some(!matches!(
            entry.task.state,
            RuntimeTaskState::Waiting | RuntimeTaskState::Resuming | RuntimeTaskState::Queued
        ));
        entry.native_group = group;
        let task = entry.task.clone();
        self.inner.emit(&state, Some(&task));
        Ok(())
    }
    /// The built-in turn of this task wrote its `turn_started` record, with the message's text and
    /// attachments, and the record is on disk: the message leaves [`Self::waiting_messages`], so the
    /// queue file lets go of its copy. Reported like any change. A stale task is left.
    pub fn message_journaled(&self, session: &str, expected: &str) {
        let mut state = self.inner.lock();
        let Some(entry) = state
            .get_mut(expected)
            .filter(|e| e.task.session_id == session && !e.journaled)
        else {
            return;
        };
        entry.journaled = true;
        self.inner.emit(&state, None);
    }
    /// How many cards a native turn waits on. The rail reads it to show a chat that waits for the
    /// user, also when no window is on that chat. A stale task or one that is not native is left.
    pub fn set_native_pending(&self, session: &str, expected: &str, count: u32) {
        let mut state = self.inner.lock();
        let Some(entry) = state
            .get_mut(expected)
            .filter(|e| e.task.session_id == session)
        else {
            return;
        };
        let Some(native) = entry.task.native.as_mut() else {
            return;
        };
        if native.pending_permission_count == Some(count) {
            return;
        }
        native.pending_permission_count = Some(count);
        let task = entry.task.clone();
        self.inner.emit(&state, Some(&task));
    }
    /// Release capacity while retaining the exact session owner and original future.
    pub fn park_native(&self, session: &str, expected: &str) -> Result<(), TaskError> {
        let mut state = self.inner.lock();
        if !state.is_active(session, expected) {
            return Err(TaskError("Native task is stale".into()));
        }
        let entry = state.get_mut(expected).unwrap();
        if entry.task.native.is_none() || entry.cancelled() {
            return Err(TaskError("Native task cannot wait".into()));
        }
        if entry.task.state == RuntimeTaskState::Waiting {
            return Ok(());
        }
        if entry.task.slot_held == Some(false) {
            return Err(TaskError("Native task already resuming".into()));
        }
        entry.task.slot_held = Some(false);
        entry.task.state = RuntimeTaskState::Waiting;
        let task = entry.task.clone();
        self.inner.emit(&state, Some(&task));
        self.inner.pump(&mut state);
        Ok(())
    }
    /// A FIFO ticket wakes the same future; the original Work is never replayed.
    pub async fn resume_native(&self, session: &str, expected: &str) -> Result<(), TaskError> {
        let receive = {
            let mut state = self.inner.lock();
            if !state.is_active(session, expected) {
                return Err(TaskError("Native task is stale".into()));
            }
            let entry = state.get_mut(expected).unwrap();
            if entry.cancelled() {
                return Err(TaskError("Native task cancelled".into()));
            }
            if entry.task.state != RuntimeTaskState::Waiting {
                return Err(TaskError("Native task is not waiting".into()));
            }
            let (send, receive) = tokio::sync::oneshot::channel();
            entry.resume = Some(send);
            entry.task.state = RuntimeTaskState::Resuming;
            let task = entry.task.clone();
            self.inner.emit(&state, Some(&task));
            // Move the resume ticket behind all work already queued, without changing ownership.
            let index = state.position(expected).unwrap();
            let entry = state.entries.remove(index);
            state.entries.push(entry);
            self.inner.pump(&mut state);
            receive
        };
        if receive.await.unwrap_or(false) {
            Ok(())
        } else {
            Err(TaskError("Native task cancelled".into()))
        }
    }

    /// The user messages of one session that wait or are starting, as `GET_RUNTIME_TASKS` lists
    /// them. The global snapshot never carries their content.
    pub fn queued_messages(&self, session_id: &str) -> Vec<QueuedMessage> {
        let state = self.inner.lock();
        state
            .entries
            .iter()
            .filter(|entry| {
                entry.task.session_id == session_id
                    && entry.task.user_message_id.is_some()
                    && entry.message.is_some()
                    && matches!(
                        entry.task.state,
                        RuntimeTaskState::Queued | RuntimeTaskState::Starting
                    )
            })
            .filter_map(|entry| {
                Some(QueuedMessage {
                    prompt: lock(&entry.message.as_ref()?.prompt).clone(),
                    session_id: session_id.to_owned(),
                    user_message_id: entry.task.user_message_id.clone()?,
                })
            })
            .collect()
    }

    /// The prompts of one session's messages that still wait, with their message ids, in queue
    /// order: what a built-in chat keeps on disk so a restart does not lose them. A message that is
    /// starting is kept too, and so is a built-in turn's message until the runtime reports that its
    /// `turn_started` record is on disk ([`Self::message_journaled`]): the queue's copy is the only
    /// one on disk before that, also while the journal waits for a refusing disk. A message written
    /// into the running turn is left out, and internal work has no prompt.
    pub fn waiting_messages(&self, session_id: &str) -> Vec<(String, QueuedPrompt)> {
        let state = self.inner.lock();
        state
            .entries
            .iter()
            .filter(|entry| {
                entry.task.session_id == session_id
                    && (matches!(
                        entry.task.state,
                        RuntimeTaskState::Queued | RuntimeTaskState::Starting
                    ) || (entry.task.native.is_some() && !entry.journaled))
                    && !written_into_turn(entry)
            })
            .filter_map(|entry| {
                Some((
                    entry.task.user_message_id.clone()?,
                    lock(&entry.message.as_ref()?.prompt).clone(),
                ))
            })
            .collect()
    }

    /// Replaces the text of one waiting message; its attachments, model and mode stay. Refused when
    /// the message started, is being delivered or is internal work, when the new text is empty and
    /// there is nothing attached, and when the edit would turn a message into a slash command or
    /// the other way round (a slash command runs differently and is never steered). Tells the
    /// views through [`PendingMessage::updated`], then announces the task.
    pub fn update_queued(&self, task_id: &str, content: String) -> Result<(), TaskError> {
        let state = self.inner.lock();
        let entry = state
            .get(task_id)
            .filter(|entry| {
                entry.task.state == RuntimeTaskState::Queued
                    && !entry.task.steering
                    && entry.task.user_message_id.is_some()
                    && entry.message.is_some()
            })
            .ok_or_else(|| TaskError("The message has already left the queue.".into()))?;
        let message = entry.message.as_ref().expect("filtered above");
        {
            let mut prompt = lock(&message.prompt);
            let attached = prompt
                .attachments
                .as_ref()
                .is_some_and(|all| !all.is_empty());
            if js_trim_start(&content).is_empty() && !attached {
                return Err(TaskError("A message needs text or an attachment.".into()));
            }
            let was_command = js_trim_start(&prompt.content).starts_with('/');
            if was_command != js_trim_start(&content).starts_with('/') {
                return Err(TaskError(
                    "A slash command cannot be turned into a message here; remove it and send again."
                        .into(),
                ));
            }
            prompt.content = content;
        }
        (message.updated)();
        let task = entry.task.clone();
        self.inner.emit(&state, Some(&task));
        Ok(())
    }

    /// Puts one waiting message ahead of its session's other waiting messages, so it starts next.
    /// Returns the session's running task, if there is one: the caller decides how to end it. A
    /// message already written into the running turn is refused.
    pub fn move_queued_to_front(&self, task_id: &str) -> Result<Option<RuntimeTask>, TaskError> {
        let mut state = self.inner.lock();
        let entry = state
            .get(task_id)
            .filter(|entry| {
                entry.task.state == RuntimeTaskState::Queued && entry.task.user_message_id.is_some()
            })
            .ok_or_else(|| TaskError("The message has already left the queue.".into()))?;
        if written_into_turn(entry) {
            return Err(TaskError("This message is already being delivered.".into()));
        }
        let session_id = entry.task.session_id.clone();
        state.move_to_front_of_session(task_id, &session_id);
        if let Some(entry) = state.get(task_id) {
            let task = entry.task.clone();
            self.inner.emit(&state, Some(&task));
        }
        Ok(state.owner(&session_id).map(|owner| owner.task.clone()))
    }

    /// Reuse only this session's user slots, preserving other sessions and internal work: the
    /// slots keep their places in the queue and the messages move between them.
    pub fn reorder_queued(&self, session_id: &str, task_ids: &[String]) -> Result<(), TaskError> {
        let mut state = self.inner.lock();
        let current: Vec<String> = state
            .editable(session_id)
            .iter()
            .map(|e| e.task.id.clone())
            .collect();
        let wanted: HashSet<&String> = task_ids.iter().collect();
        if task_ids.len() != current.len()
            || wanted.len() != current.len()
            || task_ids.iter().any(|id| !current.contains(id))
        {
            return Err(TaskError("The queue changed. Try reordering again.".into()));
        }
        let mut waiting: HashMap<String, Entry> = HashMap::new();
        let mut layout: Vec<Option<Entry>> = Vec::new();
        for entry in std::mem::take(&mut state.entries) {
            if is_editable(&entry, session_id) {
                waiting.insert(entry.task.id.clone(), entry);
                layout.push(None);
            } else {
                layout.push(Some(entry));
            }
        }
        let mut next = task_ids.iter();
        state.entries = layout
            .into_iter()
            .filter_map(|slot| slot.or_else(|| next.next().and_then(|id| waiting.remove(id))))
            .collect();
        self.inner.emit(&state, None);
        Ok(())
    }

    /// Validate everything before changing anything; merge in the visible queue order. The first
    /// selected message receives the others' text and attachments and keeps its place; the others
    /// end `cancelled` with `replacedBy` pointing at it.
    pub fn merge_queued(&self, session_id: &str, task_ids: &[String]) -> Result<(), TaskError> {
        let mut state = self.inner.lock();
        let selected: HashSet<&String> = task_ids.iter().collect();
        let chosen: Vec<String> = state
            .editable(session_id)
            .iter()
            .filter(|e| selected.contains(&e.task.id))
            .map(|e| e.task.id.clone())
            .collect();
        let prompts: Vec<SharedPrompt> = chosen
            .iter()
            .filter_map(|id| {
                state
                    .get(id)?
                    .message
                    .as_ref()
                    .map(|m| Arc::clone(&m.prompt))
            })
            .collect();
        if selected.len() < 2
            || selected.len() != task_ids.len()
            || chosen.len() != selected.len()
            || prompts.len() != chosen.len()
        {
            return Err(TaskError(
                "Select at least two messages that are still queued.".into(),
            ));
        }
        let snapshots: Vec<QueuedPrompt> = prompts.iter().map(|p| lock(p).clone()).collect();
        let first = &snapshots[0];
        if snapshots
            .iter()
            .any(|p| p.input_mode != first.input_mode || p.model != first.model)
        {
            return Err(TaskError(
                "Messages must use the same model and permission mode to merge.".into(),
            ));
        }
        if snapshots
            .iter()
            .any(|p| js_trim_start(&p.content).starts_with('/'))
        {
            return Err(TaskError("Slash commands must run separately.".into()));
        }
        let content = snapshots
            .iter()
            .map(|p| p.content.as_str())
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let attachments: Vec<Value> = snapshots
            .iter()
            .flat_map(|p| p.attachments.iter().flatten().cloned())
            .collect();
        {
            let mut target = lock(&prompts[0]);
            target.content = content;
            target.attachments = (!attachments.is_empty()).then_some(attachments);
        }

        // Remove every merged slot before publishing any event. No partial queue can be observed
        // or admitted, even by another view of this session.
        let target_id = chosen[0].clone();
        let mut merged = Vec::new();
        for id in &chosen[1..] {
            if let Some(index) = state.position(id) {
                merged.push(state.entries.remove(index));
            }
        }
        for mut entry in merged {
            lock(&entry.flags).cancelled = true;
            entry.task.replaced_by = Some(target_id.clone());
            Inner::end(&mut entry, RuntimeTaskState::Cancelled, None);
            self.inner.emit(&state, Some(&entry.task));
        }
        if let Some(target) = state.get(&target_id) {
            if let Some(message) = &target.message {
                (message.updated)();
            }
            let task = target.task.clone();
            self.inner.emit(&state, Some(&task));
        }
        Ok(())
    }

    /// Claim before writing so two views cannot deliver the same message twice. The message is
    /// written into the running turn of its session, which stays in its slot and waits for the CLI
    /// to acknowledge the message ([`Self::accept_steering`]). A message for the next turn
    /// ([`Steering::next_turn`]) moves to the front of its session's waiting messages instead, and
    /// the running turn is asked to end.
    pub async fn steer_queued(&self, task_id: &str) -> Result<(), TaskError> {
        let (session_id, owner_id, next_turn, write) = {
            let mut state = self.inner.lock();
            let entry = state
                .get(task_id)
                .filter(|e| e.task.state == RuntimeTaskState::Queued)
                .ok_or_else(|| TaskError("The message has already left the queue.".into()))?;
            let session_id = entry.task.session_id.clone();
            let owner_id = state.active.get(&session_id).cloned();
            if entry.task.steering {
                return Err(TaskError("This message is already being delivered.".into()));
            }
            let owner_running = owner_id
                .as_deref()
                .and_then(|id| state.get(id))
                .is_some_and(|owner| owner.task.state == RuntimeTaskState::Running);
            let steering = match &entry.steering {
                Some(steering) if !state.closed && owner_running => steering.clone(),
                _ => {
                    return Err(TaskError(
                        "Wait until the agent is running before steering.".into(),
                    ))
                }
            };
            (steering.validate)().map_err(TaskError)?;
            let owner_id = owner_id.unwrap_or_default();
            if let Some(entry) = state.get_mut(task_id) {
                entry.task.steering = true;
            }
            if steering.next_turn {
                state.move_to_front_of_session(task_id, &session_id);
            } else if let Some(owner) = state.get_mut(&owner_id) {
                if !owner.pending_steers.iter().any(|id| id == task_id) {
                    owner.pending_steers.push(task_id.to_owned());
                }
            }
            if let Some(entry) = state.get(task_id) {
                let task = entry.task.clone();
                self.inner.emit(&state, Some(&task));
            }
            (
                session_id,
                owner_id,
                steering.next_turn,
                (steering.write)(task_id.to_owned()),
            )
        };

        let failure = match write.await {
            Ok(true) => return Ok(()),
            Ok(false) => "Claude could not accept the message.".to_owned(),
            Err(message) => message,
        };
        let mut state = self.inner.lock();
        if next_turn {
            // Nothing was delivered, so the message simply goes on waiting; or the turn ended
            // meanwhile and it already started.
            let Some(entry) = state
                .get_mut(task_id)
                .filter(|e| e.task.state == RuntimeTaskState::Queued)
            else {
                return Ok(());
            };
            entry.task.steering = false;
            let task = entry.task.clone();
            self.inner.emit(&state, Some(&task));
            return Err(TaskError(failure));
        }
        if let Some(owner) = state.get_mut(&owner_id) {
            owner.pending_steers.retain(|id| id != task_id);
        }
        // A pipe failure can be ambiguous; never automatically send it again.
        if state.has(task_id) {
            self.inner.finish(
                &mut state,
                task_id,
                RuntimeTaskState::Failed,
                Some(failure.clone()),
            );
        }
        let strand = state.get(&owner_id).is_some_and(|owner| {
            owner.result_pending
                && owner.pending_steers.is_empty()
                && state.is_active(&session_id, &owner_id)
        });
        if strand {
            self.release_locked(&mut state, &session_id, Outcome::Failed, Some(&owner_id));
        }
        Err(TaskError(failure))
    }

    /// Whether a message was written into this session's turn and not acknowledged yet.
    pub fn has_pending_steering(&self, session_id: &str) -> bool {
        self.inner
            .lock()
            .owner(session_id)
            .is_some_and(|owner| !owner.pending_steers.is_empty())
    }

    /// A late steer can become a separate CLI turn. Retain the slot across the first `result`:
    /// call this when a `result` arrives, and keep the slot (do not [`Self::release`]) when it says
    /// `true`. `false` means nothing is pending, or the turn was stopped.
    pub fn hold_for_steering(&self, session_id: &str) -> bool {
        let mut state = self.inner.lock();
        let Some(owner) = state.owner_mut(session_id) else {
            return false;
        };
        if owner.pending_steers.is_empty() || owner.cancelled() {
            return false;
        }
        owner.result_pending = true;
        true
    }

    /// Replay acknowledges consumption at a safe assistant/tool boundary: call this for every
    /// replayed `user` event that carries a `uuid`. `true` when the uuid was a steered message of
    /// the turn running on that process.
    pub fn accept_steering(
        &self,
        session_id: &str,
        process_id: Option<u32>,
        message_id: &str,
    ) -> bool {
        let mut state = self.inner.lock();
        let Some(owner) = state.owner_mut(session_id) else {
            return false;
        };
        if owner.process_id != process_id {
            return false;
        }
        let Some(position) = owner.pending_steers.iter().position(|id| id == message_id) else {
            return false;
        };
        owner.pending_steers.remove(position);
        owner.result_pending = false;
        let owner_cancelled = owner.cancelled();
        if let Some(entry) = state.get(message_id) {
            if !owner_cancelled {
                if let Some(steering) = &entry.steering {
                    (steering.accepted)();
                }
            }
            let end = if owner_cancelled {
                RuntimeTaskState::Cancelled
            } else {
                RuntimeTaskState::Completed
            };
            self.inner.finish(&mut state, message_id, end, None);
        }
        true
    }

    /// Completion is signalled by the CLI result/close event, never by stdin.write. Frees the
    /// session's slot and starts what can start. With `expected_task_id`, only when the slot is
    /// still that task's (a late release must not end the next turn).
    pub fn release(&self, session_id: &str, outcome: Outcome, expected_task_id: Option<&str>) {
        let mut state = self.inner.lock();
        self.release_locked(&mut state, session_id, outcome, expected_task_id);
    }

    fn release_locked(
        &self,
        state: &mut State,
        session_id: &str,
        outcome: Outcome,
        expected_task_id: Option<&str>,
    ) {
        let Some(owner_id) = state.active.get(session_id).cloned() else {
            return;
        };
        if expected_task_id.is_some_and(|expected| expected != owner_id) {
            return;
        }
        self.inner.finish(state, &owner_id, outcome.state(), None);
        self.inner.pump(state);
    }

    /// Cancels a message that still waits. `false` when it is gone, already started, or being
    /// steered into the running turn (the CLI already holds it).
    pub fn cancel_queued(&self, task_id: &str) -> bool {
        let mut state = self.inner.lock();
        let Some(entry) = state.get(task_id) else {
            return false;
        };
        if entry.task.state != RuntimeTaskState::Queued || written_into_turn(entry) {
            return false;
        }
        entry.cancel();
        self.inner
            .finish(&mut state, task_id, RuntimeTaskState::Cancelled, None);
        self.inner.pump(&mut state);
        true
    }

    /// Stop of a whole session: its waiting messages are cancelled, its running turn is marked
    /// stopping. `true` when a waiting message was cancelled.
    pub fn cancel_session(&self, session_id: &str) -> bool {
        let mut state = self.inner.lock();
        let waiting: Vec<String> = state
            .entries
            .iter()
            .filter(|e| {
                e.task.session_id == session_id
                    && e.task.state == RuntimeTaskState::Queued
                    && !written_into_turn(e)
            })
            .map(|e| e.task.id.clone())
            .collect();
        let cancelled = !waiting.is_empty();
        for id in waiting {
            if let Some(entry) = state.get(&id) {
                entry.cancel();
            }
            self.inner
                .finish(&mut state, &id, RuntimeTaskState::Cancelled, None);
        }
        if let Some(active) = state.active.get(session_id).cloned() {
            self.mark_stopping_locked(&mut state, &active);
        }
        cancelled
    }

    /// [`RuntimeLimiter::cancel_session`] for every session that has a task, whether or not the
    /// session still has a record or a CLI (a restart of the core). The sessions whose waiting
    /// messages were cancelled.
    pub fn cancel_all_sessions(&self) -> Vec<String> {
        let mut ids: Vec<String> = {
            let state = self.inner.lock();
            state
                .entries
                .iter()
                .map(|e| e.task.session_id.clone())
                .collect()
        };
        ids.sort();
        ids.dedup();
        ids.retain(|id| self.cancel_session(id));
        ids
    }

    /// A task-row stop leaves other queued prompts in the same session intact.
    pub fn mark_stopping(&self, task_id: &str) -> bool {
        let mut state = self.inner.lock();
        self.mark_stopping_locked(&mut state, task_id)
    }

    fn mark_stopping_locked(&self, state: &mut State, task_id: &str) -> bool {
        let Some(entry) = state.get(task_id) else {
            return false;
        };
        if !state.is_active(&entry.task.session_id, task_id) {
            return false;
        }
        let claimed = entry.cancel();
        // A user send that has not claimed its turn wrote nothing, so it is over now rather than
        // once the CLI it waits for has started - that can take seconds, and Stop looked ignored
        // meanwhile. The startup still finishes and its CLI is kept; a resend shares it. Internal
        // work writes without asking, so it always waits for its result.
        if entry.task.state == RuntimeTaskState::Starting
            && entry.task.user_message_id.is_some()
            && !claimed
        {
            self.inner
                .finish(state, task_id, RuntimeTaskState::Cancelled, None);
            self.inner.pump(state);
            return true;
        }
        if let Some(entry) = state.get_mut(task_id) {
            if let Some(resume) = entry.resume.take() {
                let _ = resume.send(false);
            }
            entry.task.state = RuntimeTaskState::Stopping;
            let task = entry.task.clone();
            self.inner.emit(state, Some(&task));
        }
        true
    }

    pub fn get(&self, task_id: &str) -> Option<RuntimeTask> {
        self.inner.lock().get(task_id).map(|e| e.task.clone())
    }

    /// Whether a Stop or a cancel reached this task while it is still in the queue. Work that only
    /// becomes stoppable some time after it started (a built-in turn registers its run late) asks
    /// this once it can be stopped, because a Stop in between found nothing to interrupt.
    pub fn cancelled(&self, task_id: &str) -> bool {
        self.inner.lock().get(task_id).is_some_and(Entry::cancelled)
    }

    /// Whether anything of this session is in the queue - waiting, starting, running or stopping
    /// (`snapshot().tasks.some(task => task.sessionId === sessionId)`).
    pub fn has_task(&self, session_id: &str) -> bool {
        self.inner
            .lock()
            .entries
            .iter()
            .any(|e| e.task.session_id == session_id)
    }

    /// Records the CLI process the session's running turn is on, so a late event of a previous
    /// process cannot end this turn ([`Self::task_for_process`]).
    pub fn set_process(&self, session_id: &str, process_id: Option<u32>) {
        if let Some(owner) = self.inner.lock().owner_mut(session_id) {
            owner.process_id = process_id;
        }
    }

    /// The id of the turn running on exactly this process of the session.
    pub fn task_for_process(&self, session_id: &str, process_id: Option<u32>) -> Option<String> {
        let state = self.inner.lock();
        let owner = state.owner(session_id)?;
        (process_id.is_some() && owner.process_id == process_id).then(|| owner.task.id.clone())
    }

    /// The app is quitting: nothing starts any more and everything still waiting is cancelled.
    /// Running turns keep their slots until their CLIs close.
    pub fn shutdown(&self) {
        let mut state = self.inner.lock();
        state.closed = true;
        let ids: Vec<(String, bool)> = state
            .entries
            .iter()
            .map(|e| (e.task.id.clone(), e.task.state == RuntimeTaskState::Queued))
            .collect();
        for (id, queued) in ids {
            if let Some(entry) = state.get(&id) {
                entry.cancel();
            }
            if let Some(entry) = state.get_mut(&id) {
                if let Some(resume) = entry.resume.take() {
                    let _ = resume.send(false);
                }
            }
            if queued {
                self.inner
                    .finish(&mut state, &id, RuntimeTaskState::Cancelled, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::oneshot;

    /// `flush()`: let every spawned task run until it waits for something.
    async fn flush() {
        for _ in 0..24 {
            tokio::task::yield_now().await;
        }
    }

    type Log = Arc<Mutex<Vec<String>>>;

    /// Work that records `name` when it starts and writes.
    fn logging(log: &Log, name: &str) -> Work {
        let (log, name) = (Arc::clone(log), name.to_owned());
        Work::new(move |_| async move {
            lock(&log).push(name);
            Ok(true)
        })
    }

    fn counting(counter: &Arc<AtomicUsize>) -> Work {
        let counter = Arc::clone(counter);
        Work::new(move |_| async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        })
    }

    fn turn(session: &str, work: Work) -> TurnRequest {
        TurnRequest::new(session, "/project", work, |_| {})
    }

    fn user(id: &str) -> UserTurn {
        UserTurn {
            user_message_id: id.into(),
            steering: None,
            message: None,
        }
    }

    fn limiter(limit: u32) -> TaskLimiter {
        TaskLimiter::quiet(limit).unwrap()
    }

    fn states(limiter: &TaskLimiter) -> Vec<RuntimeTaskState> {
        limiter.snapshot().tasks.iter().map(|t| t.state).collect()
    }

    fn ids(limiter: &TaskLimiter) -> Vec<String> {
        limiter.snapshot().tasks.into_iter().map(|t| t.id).collect()
    }

    fn started(log: &Log) -> Vec<String> {
        lock(log).clone()
    }

    /// Notifications as they arrive: the changed task's state, or `-` for a queue-wide change.
    fn recording() -> (OnChanged, Arc<Mutex<Vec<RuntimeTaskSnapshot>>>) {
        let seen: Arc<Mutex<Vec<RuntimeTaskSnapshot>>> = Arc::default();
        let sink = Arc::clone(&seen);
        (Arc::new(move |s| lock(&sink).push(s.clone())), seen)
    }

    // --- task-limiter.test.ts ---------------------------------------------------------------

    #[tokio::test]
    async fn keeps_every_pending_user_message_active_startup_internal_fifo_tasks_and_other_sessions(
    ) {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        let log: Log = Arc::default();
        let active = limiter
            .enqueue_user(turn("a", logging(&log, "active")), user("msg-a"))
            .unwrap();
        let old = limiter
            .enqueue_user(turn("a", logging(&log, "old")), user("msg-old"))
            .unwrap();
        let internal = limiter
            .enqueue(turn("a", logging(&log, "internal")))
            .unwrap();
        let other = limiter
            .enqueue_user(turn("b", logging(&log, "other")), user("msg-b"))
            .unwrap();
        let latest = limiter
            .enqueue_user(turn("a", logging(&log, "latest")), user("msg-latest"))
            .unwrap();
        assert_eq!(
            limiter.get(&active.id).unwrap().state,
            RuntimeTaskState::Starting
        );
        assert_eq!(
            limiter.get(&old.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert!(limiter.get(&internal.id).is_some());
        assert!(limiter.get(&other.id).is_some());
        assert_eq!(
            limiter.get(&latest.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert!(!lock(&updates).iter().any(|s| s
            .changed_task
            .as_ref()
            .is_some_and(|t| t.state == RuntimeTaskState::Cancelled)));
        flush().await;
        assert_eq!(started(&log), ["active"]);
        for session in ["a", "a", "a", "b"] {
            limiter.release(session, Outcome::Completed, None);
            flush().await;
        }
        assert_eq!(
            started(&log),
            ["active", "old", "internal", "other", "latest"]
        );
    }

    #[tokio::test]
    async fn rejects_new_work_at_capacity_without_losing_existing_queued_messages() {
        let limiter = limiter(1);
        let counter = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue_user(turn("a", counting(&counter)), user("active"))
            .unwrap();
        let old = limiter
            .enqueue_user(turn("a", counting(&counter)), user("old"))
            .unwrap();
        for i in 0..126 {
            limiter
                .enqueue(turn(&format!("other-{i}"), counting(&counter)))
                .unwrap();
        }
        let work = Arc::new(AtomicUsize::new(0));
        let error = limiter
            .enqueue_user(turn("a", counting(&work)), user("latest"))
            .unwrap_err();
        assert!(error.0.contains("queue is full"), "{error}");
        assert_eq!(limiter.snapshot().tasks.len(), 128);
        assert!(limiter.cancel_queued(&old.id));
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 0);
        assert_eq!(limiter.snapshot().tasks[0].state, RuntimeTaskState::Running);
    }

    #[tokio::test]
    async fn reserves_slots_before_async_startup_and_starts_queued_tasks_in_order_on_real_completion(
    ) {
        let limiter = limiter(2);
        let log: Log = Arc::default();
        for id in ["a", "b", "c", "d"] {
            limiter.enqueue(turn(id, logging(&log, id))).unwrap();
        }
        flush().await;
        assert_eq!(started(&log), ["a", "b"]);
        assert_eq!(
            states(&limiter),
            [
                RuntimeTaskState::Running,
                RuntimeTaskState::Running,
                RuntimeTaskState::Queued,
                RuntimeTaskState::Queued
            ]
        );
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&log), ["a", "b", "c"]);
        limiter.release("b", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&log), ["a", "b", "c", "d"]);
    }

    #[tokio::test]
    async fn does_not_write_a_second_message_to_a_session_while_its_turn_is_running() {
        let limiter = limiter(2);
        let (first, second, other) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        );
        limiter.enqueue(turn("a", counting(&first))).unwrap();
        limiter.enqueue(turn("a", counting(&second))).unwrap();
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&other), |_| {}))
            .unwrap();
        flush().await;
        assert_eq!(first.load(Ordering::SeqCst), 1);
        assert_eq!(second.load(Ordering::SeqCst), 0);
        assert_eq!(other.load(Ordering::SeqCst), 1);
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(second.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cancels_queued_work_without_ever_invoking_it() {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        let first = Arc::new(AtomicUsize::new(0));
        limiter.enqueue(turn("a", counting(&first))).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        let queued = limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&work), |_| {}))
            .unwrap();
        assert!(limiter.cancel_queued(&queued.id));
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 0);
        assert!(lock(&updates).iter().any(|s| s
            .changed_task
            .as_ref()
            .is_some_and(|t| t.state == RuntimeTaskState::Cancelled)));
    }

    #[tokio::test]
    async fn releases_a_slot_on_startup_failure_and_reports_the_actual_error() {
        let limiter = limiter(1);
        let reported: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&reported);
        limiter
            .enqueue(TurnRequest::new(
                "a",
                "/project",
                Work::new(|_| async { Err("spawn failed".into()) }),
                move |error| lock(&sink).push(error.to_string()),
            ))
            .unwrap();
        let next = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&next), |_| {}))
            .unwrap();
        flush().await;
        assert_eq!(*lock(&reported), ["spawn failed"]);
        assert_eq!(next.load(Ordering::SeqCst), 1);
        assert_eq!(limiter.snapshot().tasks.len(), 1);
    }

    #[tokio::test]
    async fn a_failed_start_is_announced_failed_with_its_message() {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        limiter
            .enqueue(turn(
                "a",
                Work::new(|_| async { Err("spawn failed".into()) }),
            ))
            .unwrap();
        flush().await;
        let failed = lock(&updates)
            .iter()
            .filter_map(|s| s.changed_task.clone())
            .find(|t| t.state == RuntimeTaskState::Failed)
            .expect("a failed task was announced");
        assert_eq!(failed.error.as_deref(), Some("spawn failed"));
        assert!(limiter.snapshot().tasks.is_empty());
    }

    #[tokio::test]
    async fn a_panicking_turn_fails_and_frees_its_slot() {
        let limiter = limiter(1);
        let reported: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&reported);
        let panicked = limiter
            .enqueue(TurnRequest::new(
                "a",
                "/project",
                Work::new(|_| async { panic!("boom") }),
                move |error| lock(&sink).push(error.to_string()),
            ))
            .unwrap();
        let next = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&next), |_| {}))
            .unwrap();
        flush().await;
        assert!(limiter.get(&panicked.id).is_none());
        assert_eq!(*lock(&reported), ["The task panicked: boom"]);
        assert_eq!(next.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cancels_async_startup_before_stdin_is_written_and_then_releases_its_slot() {
        let limiter = limiter(1);
        let (finish, startup) = oneshot::channel::<()>();
        let write = Arc::new(AtomicUsize::new(0));
        let writes = Arc::clone(&write);
        limiter
            .enqueue(turn(
                "a",
                Work::new(move |cancelled| async move {
                    let _ = startup.await;
                    if cancelled() {
                        return Ok(false);
                    }
                    writes.fetch_add(1, Ordering::SeqCst);
                    Ok(true)
                }),
            ))
            .unwrap();
        flush().await;
        limiter.cancel_session("a");
        let _ = finish.send(());
        flush().await;
        assert_eq!(write.load(Ordering::SeqCst), 0);
        assert!(limiter.snapshot().tasks.is_empty());
    }

    #[tokio::test]
    async fn ends_a_user_send_stopped_before_it_claimed_its_turn_without_waiting_for_its_startup() {
        let limiter = limiter(1);
        let (finish, startup) = oneshot::channel::<()>();
        let write = Arc::new(AtomicUsize::new(0));
        let writes = Arc::clone(&write);
        limiter
            .enqueue_user(
                turn(
                    "a",
                    Work::new(move |cancelled| async move {
                        let _ = startup.await;
                        if cancelled() {
                            return Ok(false);
                        }
                        writes.fetch_add(1, Ordering::SeqCst);
                        Ok(true)
                    }),
                ),
                user("msg-a"),
            )
            .unwrap();
        let next = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&next), |_| {}))
            .unwrap();
        flush().await;
        limiter.cancel_session("a");
        flush().await;
        let sessions: Vec<String> = limiter
            .snapshot()
            .tasks
            .into_iter()
            .map(|t| t.session_id)
            .collect();
        assert_eq!(sessions, ["b"]);
        assert_eq!(next.load(Ordering::SeqCst), 1);
        let _ = finish.send(());
        flush().await;
        assert_eq!(write.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn keeps_a_user_send_that_claimed_its_turn_until_the_cli_confirms_completion() {
        let limiter = limiter(1);
        let (written, writing) = oneshot::channel::<()>();
        limiter
            .enqueue_user(
                turn(
                    "a",
                    Work::new(move |cancelled| async move {
                        if cancelled() {
                            return Ok(false);
                        }
                        let _ = writing.await;
                        Ok(true)
                    }),
                ),
                user("msg-a"),
            )
            .unwrap();
        flush().await;
        limiter.cancel_session("a");
        flush().await;
        assert_eq!(
            limiter.snapshot().tasks[0].state,
            RuntimeTaskState::Stopping
        );
        let _ = written.send(());
        flush().await;
        assert_eq!(
            limiter.snapshot().tasks[0].state,
            RuntimeTaskState::Stopping
        );
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert!(limiter.snapshot().tasks.is_empty());
    }

    #[tokio::test]
    async fn keeps_stopping_work_in_its_slot_until_the_cli_confirms_completion() {
        let limiter = limiter(1);
        let first = Arc::new(AtomicUsize::new(0));
        limiter.enqueue(turn("a", counting(&first))).unwrap();
        let next = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&next), |_| {}))
            .unwrap();
        flush().await;
        limiter.cancel_session("a");
        flush().await;
        assert_eq!(next.load(Ordering::SeqCst), 0);
        assert_eq!(
            limiter.snapshot().tasks[0].state,
            RuntimeTaskState::Stopping
        );
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(next.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn applies_increases_immediately_and_decreases_after_existing_turns_finish() {
        let limiter = limiter(1);
        let log: Log = Arc::default();
        for id in ["a", "b", "c", "d"] {
            limiter.enqueue(turn(id, logging(&log, id))).unwrap();
        }
        flush().await;
        limiter.set_limit(3).unwrap();
        flush().await;
        assert_eq!(started(&log), ["a", "b", "c"]);
        limiter.set_limit(1).unwrap();
        limiter.release("a", Outcome::Completed, None);
        limiter.release("b", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&log).len(), 3);
        limiter.release("c", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&log), ["a", "b", "c", "d"]);
    }

    #[tokio::test]
    async fn rejects_invalid_limits() {
        for limit in [0, 17, 100] {
            let error = TaskLimiter::quiet(limit).err().unwrap();
            assert!(error.0.contains("between 1 and 16"), "{limit}");
        }
        assert!(limiter(1).set_limit(0).is_err());
        assert!(limiter(1).set_limit(17).is_err());
        // `Number.isInteger`: 2 and 2.0 are the same number; 1.5, a string and nothing are not.
        assert_eq!(limit_from_json(Some(&json!(2))), Ok(2));
        assert_eq!(limit_from_json(Some(&json!(2.0))), Ok(2));
        for bad in [
            json!(1.5),
            json!("3"),
            json!(0),
            json!(17),
            json!(null),
            json!(-1),
        ] {
            assert!(limit_from_json(Some(&bad)).is_err(), "{bad}");
        }
        assert!(limit_from_json(None).is_err());
    }

    #[tokio::test]
    async fn never_starts_queued_work_when_running_processes_exit_during_backend_shutdown() {
        let limiter = limiter(1);
        let first = Arc::new(AtomicUsize::new(0));
        limiter.enqueue(turn("a", counting(&first))).unwrap();
        let next = Arc::new(AtomicUsize::new(0));
        limiter
            .enqueue(TurnRequest::new("b", "/other", counting(&next), |_| {}))
            .unwrap();
        flush().await;
        limiter.shutdown();
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(next.load(Ordering::SeqCst), 0);
        assert!(limiter.snapshot().tasks.is_empty());
        let error = limiter
            .enqueue(TurnRequest::new("c", "/other", counting(&next), |_| {}))
            .unwrap_err();
        assert!(error.0.contains("shutting down"));
    }

    // --- notification order (the `changed` contract) ------------------------------------------

    #[tokio::test]
    async fn announces_each_change_in_order_with_the_whole_queue() {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        let log: Log = Arc::default();
        let a = limiter.enqueue(turn("a", logging(&log, "a"))).unwrap();
        let b = limiter.enqueue(turn("b", logging(&log, "b"))).unwrap();
        flush().await;
        limiter.release("a", Outcome::Completed, None);
        flush().await;
        let trail: Vec<(String, RuntimeTaskState, usize)> = lock(&updates)
            .iter()
            .map(|s| {
                let task = s.changed_task.as_ref().unwrap();
                (
                    if task.id == a.id { "a" } else { "b" }.to_owned(),
                    task.state,
                    s.tasks.len(),
                )
            })
            .collect();
        use RuntimeTaskState::*;
        assert_eq!(
            trail,
            [
                ("a".to_owned(), Queued, 1),   // admitted
                ("a".to_owned(), Starting, 1), // pump took the slot
                ("b".to_owned(), Queued, 2),
                ("a".to_owned(), Running, 2),   // the write went through
                ("a".to_owned(), Completed, 1), // released: gone from the queue first
                ("b".to_owned(), Starting, 1),
                ("b".to_owned(), Running, 1),
            ]
        );
        assert!(limiter.get(&b.id).is_some());
    }

    #[tokio::test]
    async fn a_snapshot_never_carries_the_changed_task_but_an_announcement_does() {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(2, changed).unwrap();
        limiter.set_limit(3).unwrap();
        assert!(limiter.snapshot().changed_task.is_none());
        let last = lock(&updates).last().cloned().unwrap();
        assert_eq!(last.limit, 3);
        assert!(last.changed_task.is_none());
        let json = serde_json::to_value(limiter.snapshot()).unwrap();
        assert!(json.get("changedTask").is_none());
    }

    // --- task-limiter.queue.test.ts -----------------------------------------------------------

    struct Queue {
        limiter: TaskLimiter,
        log: Log,
        active: RuntimeTask,
    }

    struct Sent {
        task: RuntimeTask,
        prompt: SharedPrompt,
        updated: Arc<AtomicUsize>,
    }

    impl Queue {
        fn new() -> Self {
            let limiter = limiter(1);
            let log: Log = Arc::default();
            let mut queue = Self {
                limiter,
                log,
                active: placeholder(),
            };
            queue.active = queue.add("active", "s", QueuedPrompt::default()).task;
            queue
        }

        fn add(&self, content: &str, session: &str, extra: QueuedPrompt) -> Sent {
            let prompt = QueuedPrompt {
                content: content.into(),
                ..extra
            };
            let updated = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&updated);
            let message = PendingMessage::new(prompt, move || {
                counter.fetch_add(1, Ordering::SeqCst);
            });
            let shared = Arc::clone(&message.prompt);
            let (log, delivered) = (Arc::clone(&self.log), Arc::clone(&message.prompt));
            let work = Work::new(move |_| async move {
                lock(&log).push(lock(&delivered).content.clone());
                Ok(true)
            });
            let task = self
                .limiter
                .enqueue_user(
                    turn(session, work),
                    UserTurn {
                        user_message_id: content.into(),
                        steering: Some(steering_ok()),
                        message: Some(message),
                    },
                )
                .unwrap();
            Sent {
                task,
                prompt: shared,
                updated,
            }
        }
    }

    fn placeholder() -> RuntimeTask {
        RuntimeTask {
            id: String::new(),
            session_id: String::new(),
            working_dir: String::new(),
            state: RuntimeTaskState::Queued,
            created_at: 0,
            user_message_id: None,
            started_at: None,
            steering: false,
            replaced_by: None,
            error: None,
            slot_held: None,
            native: None,
        }
    }

    fn steering_ok() -> Steering {
        Steering::new(|| Ok(()), |_| async { Ok(true) }, || {})
    }

    #[tokio::test]
    async fn reorders_the_real_delivery_order_while_leaving_other_sessions_and_internal_slots_in_place(
    ) {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let other = q.add("other", "other", QueuedPrompt::default());
        let internal = q
            .limiter
            .enqueue(turn("s", logging(&q.log, "internal")))
            .unwrap();
        let c = q.add("C", "s", QueuedPrompt::default());
        let d = q.add("D", "s", QueuedPrompt::default());
        q.limiter
            .reorder_queued(
                "s",
                &[d.task.id.clone(), b.task.id.clone(), c.task.id.clone()],
            )
            .unwrap();
        assert_eq!(
            ids(&q.limiter)[1..],
            [
                d.task.id.clone(),
                other.task.id.clone(),
                internal.id.clone(),
                b.task.id.clone(),
                c.task.id.clone()
            ]
        );
        flush().await;
        for session in ["s", "s", "other", "s", "s"] {
            q.limiter.release(session, Outcome::Completed, None);
            flush().await;
        }
        assert_eq!(
            started(&q.log),
            ["active", "D", "other", "internal", "B", "C"]
        );
    }

    #[tokio::test]
    async fn merges_selected_prompts_in_current_queue_order_and_preserves_every_attachment_and_context(
    ) {
        let q = Queue::new();
        let file = json!({ "type": "file", "fileName": "B.ts", "absolutePath": "/B.ts" });
        let image = json!({ "type": "image", "fileName": "D.png", "mimeType": "image/png", "base64": "abc" });
        let b = q.add(
            "<ide_selection>code</ide_selection>\nB",
            "s",
            QueuedPrompt {
                attachments: Some(vec![file]),
                ..Default::default()
            },
        );
        let c = q.add("C", "s", QueuedPrompt::default());
        let d = q.add(
            "D",
            "s",
            QueuedPrompt {
                attachments: Some(vec![image]),
                ..Default::default()
            },
        );
        q.limiter
            .reorder_queued(
                "s",
                &[d.task.id.clone(), c.task.id.clone(), b.task.id.clone()],
            )
            .unwrap();
        q.limiter
            .merge_queued("s", &[b.task.id.clone(), d.task.id.clone()])
            .unwrap();
        let merged = lock(&d.prompt).clone();
        assert_eq!(
            merged.content,
            "D\n\n<ide_selection>code</ide_selection>\nB"
        );
        let kinds: Vec<&str> = merged
            .attachments
            .as_ref()
            .unwrap()
            .iter()
            .map(|a| a["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["image", "file"]);
        assert_eq!(d.updated.load(Ordering::SeqCst), 1);
        assert_eq!(b.updated.load(Ordering::SeqCst), 0);
        assert!(q.limiter.get(&b.task.id).is_none());
        assert_eq!(
            q.limiter.get(&q.active.id).unwrap().state,
            RuntimeTaskState::Starting
        );
        flush().await;
        q.limiter.release("s", Outcome::Completed, None);
        flush().await;
        q.limiter.release("s", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&q.log), ["active", &merged.content, "C"]);
    }

    #[tokio::test]
    async fn a_merge_announces_the_merged_slots_cancelled_and_replaced_after_removing_all_of_them()
    {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        let log: Log = Arc::default();
        let add = |content: &str| {
            let message = PendingMessage::new(
                QueuedPrompt {
                    content: content.into(),
                    ..Default::default()
                },
                || {},
            );
            limiter
                .enqueue_user(
                    turn("s", logging(&log, content)),
                    UserTurn {
                        user_message_id: content.into(),
                        steering: None,
                        message: Some(message),
                    },
                )
                .unwrap()
        };
        let _active = add("active");
        let b = add("B");
        let c = add("C");
        let d = add("D");
        lock(&updates).clear();
        limiter
            .merge_queued("s", &[b.id.clone(), c.id.clone(), d.id.clone()])
            .unwrap();
        let seen = lock(&updates).clone();
        // Both merged slots are gone before the first of them is announced.
        assert_eq!(seen.len(), 3);
        for update in &seen[..2] {
            assert_eq!(update.tasks.len(), 2, "active + the merge target");
            let gone = update.changed_task.as_ref().unwrap();
            assert_eq!(gone.state, RuntimeTaskState::Cancelled);
            assert_eq!(gone.replaced_by.as_deref(), Some(b.id.as_str()));
        }
        assert_eq!(seen[2].changed_task.as_ref().unwrap().id, b.id);
        assert_eq!(
            seen[2].changed_task.as_ref().unwrap().state,
            RuntimeTaskState::Queued
        );
    }

    async fn rejects_merge(kind: &str) {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let c = q.add(
            if kind == "command" { "/compact" } else { "C" },
            if kind == "other-session" {
                "other"
            } else {
                "s"
            },
            match kind {
                "mode" => QueuedPrompt {
                    input_mode: Some("plan".into()),
                    ..Default::default()
                },
                "model" => QueuedPrompt {
                    model: Some("other".into()),
                    ..Default::default()
                },
                _ => QueuedPrompt::default(),
            },
        );
        flush().await;
        if kind == "steering" {
            q.limiter.steer_queued(&c.task.id).await.unwrap();
        }
        let before = q.limiter.snapshot();
        let selection = match kind {
            "duplicate" => vec![b.task.id.clone(), b.task.id.clone()],
            "missing" => vec![b.task.id.clone(), "gone".into()],
            "active" => vec![b.task.id.clone(), q.active.id.clone()],
            _ => vec![b.task.id.clone(), c.task.id.clone()],
        };
        assert!(q.limiter.merge_queued("s", &selection).is_err(), "{kind}");
        assert_eq!(q.limiter.snapshot(), before, "{kind}");
        assert_eq!(lock(&b.prompt).content, "B", "{kind}");
    }

    #[tokio::test]
    async fn rejects_invalid_merges_without_changing_any_messages() {
        for kind in [
            "duplicate",
            "missing",
            "other-session",
            "active",
            "mode",
            "model",
            "command",
            "steering",
        ] {
            rejects_merge(kind).await;
        }
    }

    #[tokio::test]
    async fn rejects_a_stale_reorder_after_admission_or_a_new_send_preserving_the_latest_queue() {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let c = q.add("C", "s", QueuedPrompt::default());
        q.add("D", "s", QueuedPrompt::default());
        let before = q.limiter.snapshot();
        let error = q
            .limiter
            .reorder_queued("s", &[c.task.id.clone(), b.task.id.clone()])
            .unwrap_err();
        assert!(error.0.contains("queue changed"));
        assert_eq!(q.limiter.snapshot(), before);
        flush().await;
        q.limiter.release("s", Outcome::Completed, None);
        flush().await;
        let error = q
            .limiter
            .reorder_queued("s", &[c.task.id.clone(), b.task.id.clone()])
            .unwrap_err();
        assert!(error.0.contains("queue changed"));
    }

    #[tokio::test]
    async fn restores_only_the_requested_session_messages_never_publishing_their_content_in_global_snapshots(
    ) {
        let q = Queue::new();
        q.add("B", "s", QueuedPrompt::default());
        q.add("private", "other", QueuedPrompt::default());
        let contents: Vec<String> = q
            .limiter
            .queued_messages("s")
            .into_iter()
            .map(|m| m.prompt.content)
            .collect();
        assert_eq!(contents, ["active", "B"]);
        assert!(!serde_json::to_string(&q.limiter.snapshot())
            .unwrap()
            .contains("\"content\""));
        let listed = serde_json::to_value(q.limiter.queued_messages("s")).unwrap();
        assert_eq!(listed[1]["sessionId"], "s");
        assert_eq!(listed[1]["userMessageId"], "B");
        assert_eq!(listed[1]["content"], "B");
    }

    #[tokio::test]
    async fn reordering_keeps_a_steered_message_out_of_the_editable_set() {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let c = q.add("C", "s", QueuedPrompt::default());
        flush().await;
        q.limiter.set_process("s", Some(7));
        q.limiter.steer_queued(&b.task.id).await.unwrap();
        // Only C is editable now.
        assert!(q
            .limiter
            .reorder_queued("s", &[b.task.id.clone(), c.task.id.clone()])
            .is_err());
        q.limiter.reorder_queued("s", &[c.task.id.clone()]).unwrap();
    }

    // --- task-limiter.steering.test.ts --------------------------------------------------------

    /// A `write` that waits for the test to answer it.
    type Gate = Arc<Mutex<Option<oneshot::Receiver<Result<bool, String>>>>>;

    struct Steer {
        validate_error: Arc<Mutex<Option<String>>>,
        writes: Arc<Mutex<Vec<String>>>,
        accepted: Arc<AtomicUsize>,
        /// When set, `write` waits for this signal and then answers with it.
        gate: Gate,
    }

    impl Steer {
        fn new() -> Self {
            Self {
                validate_error: Arc::default(),
                writes: Arc::default(),
                accepted: Arc::default(),
                gate: Arc::default(),
            }
        }

        fn steering(&self) -> Steering {
            let (validate_error, writes, accepted, gate) = (
                Arc::clone(&self.validate_error),
                Arc::clone(&self.writes),
                Arc::clone(&self.accepted),
                Arc::clone(&self.gate),
            );
            Steering::new(
                move || match lock(&validate_error).clone() {
                    Some(reason) => Err(reason),
                    None => Ok(()),
                },
                move |message_id| {
                    lock(&writes).push(message_id);
                    let waiting = lock(&gate).take();
                    async move {
                        match waiting {
                            Some(receiver) => receiver.await.unwrap_or(Ok(false)),
                            None => Ok(true),
                        }
                    }
                },
                move || {
                    accepted.fetch_add(1, Ordering::SeqCst);
                },
            )
        }
    }

    struct Steered {
        limiter: TaskLimiter,
        owner: RuntimeTask,
        queued: RuntimeTask,
        action: Steer,
        normal: Arc<AtomicUsize>,
    }

    async fn steered() -> Steered {
        let limiter = limiter(1);
        let owner = limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("a"))
            .unwrap();
        flush().await;
        limiter.set_process("a", Some(42));
        let action = Steer::new();
        let normal = Arc::new(AtomicUsize::new(0));
        let queued = limiter
            .enqueue_user(
                TurnRequest::new("a", "/a", counting(&normal), |_| {}),
                UserTurn {
                    user_message_id: "b".into(),
                    steering: Some(action.steering()),
                    message: None,
                },
            )
            .unwrap();
        Steered {
            limiter,
            owner,
            queued,
            action,
            normal,
        }
    }

    #[tokio::test]
    async fn steering_claims_once_across_views_keeps_the_active_slot_and_waits_for_a_matching_cli_replay(
    ) {
        let s = steered().await;
        s.limiter.steer_queued(&s.queued.id).await.unwrap();
        let second = s.limiter.steer_queued(&s.queued.id).await.unwrap_err();
        assert!(second.0.contains("already"), "{second}");
        assert_eq!(*lock(&s.action.writes), [s.queued.id.clone()]);
        assert_eq!(s.action.accepted.load(Ordering::SeqCst), 0);
        assert_eq!(s.normal.load(Ordering::SeqCst), 0);
        assert!(!s.limiter.cancel_queued(&s.queued.id));
        assert!(!s.limiter.accept_steering("a", Some(99), &s.queued.id));
        assert!(!s.limiter.accept_steering("b", Some(42), &s.queued.id));
        assert!(s.limiter.accept_steering("a", Some(42), &s.queued.id));
        assert_eq!(s.action.accepted.load(Ordering::SeqCst), 1);
        assert!(s.limiter.get(&s.queued.id).is_none());
        assert_eq!(
            s.limiter.get(&s.owner.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert!(!s.limiter.hold_for_steering("a"));
    }

    #[tokio::test]
    async fn holds_a_late_steer_across_the_first_result_and_never_coalesces_already_written_input()
    {
        let s = steered().await;
        s.limiter.steer_queued(&s.queued.id).await.unwrap();
        let c = s
            .limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("c"))
            .unwrap();
        let d = s
            .limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("d"))
            .unwrap();
        assert_eq!(
            s.limiter.get(&c.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert!(s.limiter.get(&s.queued.id).unwrap().steering);
        assert!(s.limiter.hold_for_steering("a"));
        assert_eq!(
            s.limiter.get(&d.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        s.limiter.accept_steering("a", Some(42), &s.queued.id);
        assert_eq!(s.action.accepted.load(Ordering::SeqCst), 1);
        s.limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(
            s.limiter.get(&c.id).unwrap().state,
            RuntimeTaskState::Running
        );
        s.limiter.release("a", Outcome::Completed, None);
        flush().await;
        assert_eq!(
            s.limiter.get(&d.id).unwrap().state,
            RuntimeTaskState::Running
        );
    }

    #[tokio::test]
    async fn keeps_the_message_queued_if_validation_rejects_recovery_or_commands() {
        let s = steered().await;
        *lock(&s.action.validate_error) = Some("Recovering".into());
        let error = s.limiter.steer_queued(&s.queued.id).await.unwrap_err();
        assert!(error.0.contains("Recovering"));
        assert!(lock(&s.action.writes).is_empty());
        assert!(!s.limiter.get(&s.queued.id).unwrap().steering);
        assert!(!s.limiter.has_pending_steering("a"));
    }

    #[tokio::test]
    async fn cannot_steer_a_globally_queued_task_with_no_running_turn_in_its_session() {
        let s = steered().await;
        let action = Steer::new();
        let other = s
            .limiter
            .enqueue_user(
                TurnRequest::new("other", "/other", counting(&Arc::default()), |_| {}),
                UserTurn {
                    user_message_id: "other".into(),
                    steering: Some(action.steering()),
                    message: None,
                },
            )
            .unwrap();
        let error = s.limiter.steer_queued(&other.id).await.unwrap_err();
        assert!(error.0.contains("running"), "{error}");
        assert!(lock(&action.writes).is_empty());
    }

    #[tokio::test]
    async fn steering_a_message_that_left_the_queue_or_has_no_steering_is_refused() {
        let s = steered().await;
        let gone = s.limiter.steer_queued("nope").await.unwrap_err();
        assert_eq!(gone.0, "The message has already left the queue.");
        let plain = s
            .limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("plain"))
            .unwrap();
        let error = s.limiter.steer_queued(&plain.id).await.unwrap_err();
        assert_eq!(error.0, "Wait until the agent is running before steering.");
    }

    /// A running turn "a" and two waiting messages; the second is steered into the next turn.
    async fn next_turn_steer(
        write: Result<bool, String>,
    ) -> (
        TaskLimiter,
        RuntimeTask,
        RuntimeTask,
        RuntimeTask,
        Arc<AtomicUsize>,
    ) {
        let limiter = limiter(1);
        let owner = limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("a"))
            .unwrap();
        flush().await;
        let asked = Arc::new(AtomicUsize::new(0));
        let first = limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("first"))
            .unwrap();
        let second = limiter
            .enqueue_user(
                turn("a", counting(&Arc::default())),
                UserTurn {
                    user_message_id: "second".into(),
                    steering: Some(Steering::for_next_turn(|| Ok(()), {
                        let asked = Arc::clone(&asked);
                        move |_| {
                            asked.fetch_add(1, Ordering::SeqCst);
                            let write = write.clone();
                            async move { write }
                        }
                    })),
                    message: None,
                },
            )
            .unwrap();
        (limiter, owner, first, second, asked)
    }

    #[tokio::test]
    async fn a_next_turn_steer_starts_ahead_of_the_other_messages_when_the_turn_ends() {
        let (limiter, owner, first, second, asked) = next_turn_steer(Ok(true)).await;
        limiter.steer_queued(&second.id).await.unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(limiter.get(&second.id).unwrap().steering);
        assert!(!limiter.has_pending_steering("a"));
        // The turn is not ended by the steer itself; its own end frees the slot.
        assert_eq!(
            limiter.get(&owner.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Queued
        );

        limiter.release("a", Outcome::Completed, Some(&owner.id));
        flush().await;
        let started = limiter.get(&second.id).unwrap();
        assert_ne!(started.state, RuntimeTaskState::Queued);
        assert!(!started.steering);
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Queued
        );
    }

    #[tokio::test]
    async fn a_next_turn_steer_that_could_not_be_asked_for_goes_on_waiting() {
        let (limiter, owner, _, second, _) = next_turn_steer(Err("no run".into())).await;
        let error = limiter.steer_queued(&second.id).await.unwrap_err();
        assert_eq!(error.0, "no run");
        let waiting = limiter.get(&second.id).unwrap();
        assert_eq!(waiting.state, RuntimeTaskState::Queued);
        assert!(!waiting.steering);
        assert_eq!(
            limiter.get(&owner.id).unwrap().state,
            RuntimeTaskState::Running
        );
    }

    #[tokio::test]
    async fn a_next_turn_steer_still_waits_so_cancelling_and_stop_end_it() {
        let (limiter, _, _, second, _) = next_turn_steer(Ok(true)).await;
        limiter.steer_queued(&second.id).await.unwrap();
        assert!(limiter.cancel_queued(&second.id));
        assert!(limiter.get(&second.id).is_none());

        let (limiter, _, first, second, _) = next_turn_steer(Ok(true)).await;
        limiter.steer_queued(&second.id).await.unwrap();
        assert!(limiter.cancel_session("a"));
        assert!(limiter.get(&second.id).is_none());
        assert!(limiter.get(&first.id).is_none());
    }

    #[tokio::test]
    async fn does_not_retry_an_ambiguous_write_failure_or_strand_the_slot_after_an_early_result() {
        let s = steered().await;
        let (fail, gate) = oneshot::channel::<Result<bool, String>>();
        *lock(&s.action.gate) = Some(gate);
        let pending = {
            let (limiter, id) = (s.limiter.clone(), s.queued.id.clone());
            tokio::spawn(async move { limiter.steer_queued(&id).await })
        };
        flush().await;
        assert!(s.limiter.hold_for_steering("a"));
        let _ = fail.send(Err("Broken pipe".into()));
        let error = pending.await.unwrap().unwrap_err();
        assert!(error.0.contains("Broken pipe"));
        assert!(s.limiter.get(&s.owner.id).is_none());
        assert!(s.limiter.get(&s.queued.id).is_none());
        assert_eq!(s.normal.load(Ordering::SeqCst), 0);
        assert_eq!(s.action.accepted.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_write_the_cli_declined_fails_the_message_without_ending_the_turn() {
        let s = steered().await;
        let (decline, gate) = oneshot::channel::<Result<bool, String>>();
        *lock(&s.action.gate) = Some(gate);
        let pending = {
            let (limiter, id) = (s.limiter.clone(), s.queued.id.clone());
            tokio::spawn(async move { limiter.steer_queued(&id).await })
        };
        flush().await;
        let _ = decline.send(Ok(false));
        let error = pending.await.unwrap().unwrap_err();
        assert_eq!(error.0, "Claude could not accept the message.");
        assert!(s.limiter.get(&s.queued.id).is_none());
        assert_eq!(
            s.limiter.get(&s.owner.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert!(!s.limiter.has_pending_steering("a"));
    }

    #[tokio::test]
    async fn removes_unconsumed_steering_on_process_close_and_suppresses_admission_after_stop() {
        let s = steered().await;
        s.limiter.steer_queued(&s.queued.id).await.unwrap();
        s.limiter.cancel_session("a");
        assert!(s.limiter.has_pending_steering("a"));
        assert!(!s.limiter.hold_for_steering("a"));
        s.limiter.accept_steering("a", Some(42), &s.queued.id);
        assert_eq!(s.action.accepted.load(Ordering::SeqCst), 0);
        s.limiter.release("a", Outcome::Cancelled, None);
        assert!(s.limiter.snapshot().tasks.is_empty());
    }

    #[tokio::test]
    async fn fails_unconsumed_input_on_unexpected_exit_without_sending_it_again() {
        let (changed, updates) = recording();
        let limiter = TaskLimiter::new(1, changed).unwrap();
        limiter
            .enqueue_user(turn("a", counting(&Arc::default())), user("a"))
            .unwrap();
        flush().await;
        limiter.set_process("a", Some(42));
        let action = Steer::new();
        let normal = Arc::new(AtomicUsize::new(0));
        let queued = limiter
            .enqueue_user(
                TurnRequest::new("a", "/a", counting(&normal), |_| {}),
                UserTurn {
                    user_message_id: "b".into(),
                    steering: Some(action.steering()),
                    message: None,
                },
            )
            .unwrap();
        limiter.steer_queued(&queued.id).await.unwrap();
        lock(&updates).clear();
        limiter.release("a", Outcome::Failed, None);
        flush().await;
        assert!(limiter.snapshot().tasks.is_empty());
        assert_eq!(action.accepted.load(Ordering::SeqCst), 0);
        assert_eq!(normal.load(Ordering::SeqCst), 0);
        // The unconsumed message is announced first, while its turn is still in the queue.
        let seen = lock(&updates).clone();
        let first = seen[0].changed_task.as_ref().unwrap();
        assert_eq!(first.id, queued.id);
        assert_eq!(first.state, RuntimeTaskState::Failed);
        assert_eq!(
            first.error.as_deref(),
            Some("Claude stopped before consuming the message.")
        );
        assert_eq!(seen[0].tasks.len(), 1);
        assert_eq!(
            seen[1].changed_task.as_ref().unwrap().state,
            RuntimeTaskState::Failed
        );
        assert!(seen[1].tasks.is_empty());
    }

    // --- process binding ----------------------------------------------------------------------

    #[tokio::test]
    async fn binds_the_running_turn_to_its_process() {
        let limiter = limiter(2);
        let first = limiter
            .enqueue(turn("a", counting(&Arc::default())))
            .unwrap();
        flush().await;
        assert_eq!(limiter.task_for_process("a", Some(5)), None);
        limiter.set_process("a", Some(5));
        assert_eq!(
            limiter.task_for_process("a", Some(5)),
            Some(first.id.clone())
        );
        assert_eq!(limiter.task_for_process("a", Some(6)), None);
        assert_eq!(limiter.task_for_process("a", None), None);
        assert_eq!(limiter.task_for_process("b", Some(5)), None);
        // A late release of a previous turn does not end the one that holds the slot now.
        limiter.release("a", Outcome::Completed, Some("an-older-task"));
        assert!(limiter.get(&first.id).is_some());
        limiter.release("a", Outcome::Failed, Some(&first.id));
        assert!(limiter.get(&first.id).is_none());
        assert!(!limiter.has_task("a"));
    }

    #[tokio::test]
    async fn a_task_row_stop_leaves_queued_siblings_of_the_session_intact() {
        let limiter = limiter(1);
        let work = Arc::new(AtomicUsize::new(0));
        let first = limiter.enqueue(turn("session", counting(&work))).unwrap();
        let second = limiter.enqueue(turn("session", counting(&work))).unwrap();
        let third = limiter.enqueue(turn("session", counting(&work))).unwrap();
        flush().await;
        assert!(limiter.mark_stopping(&first.id));
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Stopping
        );
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(
            limiter.get(&third.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(work.load(Ordering::SeqCst), 1);
        limiter.release("session", Outcome::Completed, None);
        flush().await;
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert_eq!(
            limiter.get(&third.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(work.load(Ordering::SeqCst), 2);
        // A queued task is not the slot's owner.
        assert!(!limiter.mark_stopping(&third.id));
        assert!(!limiter.mark_stopping("nope"));
    }
    fn native_identity(
        root: &str,
        child: Option<&str>,
    ) -> super::super::types::NativeTaskRelationship {
        super::super::types::NativeTaskRelationship {
            runtime_id: "native".into(),
            root_session_id: root.into(),
            root_run_id: "run".into(),
            native_task_id: child.map(str::to_owned),
            pending_permission_count: Some(0),
        }
    }
    fn group(limit: u32) -> Option<NativeGroup> {
        Some(NativeGroup {
            key: "group".into(),
            limit,
        })
    }
    // H2: the rail shows "Waiting for you" from this count, also on a chat no window is on.
    #[tokio::test]
    async fn a_native_turns_card_count_is_set_on_its_own_entry_only() {
        let limiter = limiter(2);
        let work = Arc::new(AtomicUsize::new(0));
        let root = limiter
            .enqueue_native(
                turn("root", counting(&work)),
                native_identity("root", None),
                None,
            )
            .unwrap();
        let cli = limiter.enqueue(turn("cli", counting(&work))).unwrap();
        let count = |id: &str| {
            limiter
                .get(id)
                .and_then(|t| t.native.and_then(|n| n.pending_permission_count))
        };
        limiter.set_native_pending("root", &root.id, 1);
        assert_eq!(count(&root.id), Some(1));
        limiter.set_native_pending("other", &root.id, 0);
        assert_eq!(count(&root.id), Some(1), "another session's id is stale");
        limiter.set_native_pending("cli", &cli.id, 1);
        assert_eq!(count(&cli.id), None, "a CLI turn has no native identity");
        limiter.set_native_pending("root", &root.id, 0);
        assert_eq!(count(&root.id), Some(0));
    }
    #[tokio::test]
    async fn native_park_retains_session_owner_resume_never_replays_work() {
        let limiter = limiter(1);
        let work = Arc::new(AtomicUsize::new(0));
        let root = limiter
            .enqueue_native(
                turn("root", counting(&work)),
                native_identity("root", None),
                None,
            )
            .unwrap();
        flush().await;
        let next = limiter.enqueue(turn("root", counting(&work))).unwrap();
        let child = limiter
            .enqueue_native(
                turn("child", counting(&work)),
                native_identity("root", Some("child")),
                group(2),
            )
            .unwrap();
        limiter.park_native("root", &root.id).unwrap();
        // The slot the root gave up goes to another chat's turn; the child has its own limit.
        let other = limiter.enqueue(turn("other", counting(&work))).unwrap();
        flush().await;
        assert_eq!(
            limiter.get(&other.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert_eq!(
            limiter.get(&root.id).unwrap().state,
            RuntimeTaskState::Waiting
        );
        assert_eq!(limiter.get(&root.id).unwrap().slot_held, Some(false));
        assert_eq!(
            limiter.get(&next.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(
            limiter.get(&child.id).unwrap().state,
            RuntimeTaskState::Running
        );
        let resume = {
            let limiter = limiter.clone();
            let id = root.id.clone();
            tokio::spawn(async move { limiter.resume_native("root", &id).await })
        };
        flush().await;
        assert_eq!(
            limiter.get(&root.id).unwrap().state,
            RuntimeTaskState::Resuming
        );
        assert!(limiter.resume_native("root", &root.id).await.is_err());
        limiter.release("child", Outcome::Completed, Some(&child.id));
        flush().await;
        assert_eq!(
            limiter.get(&root.id).unwrap().state,
            RuntimeTaskState::Resuming,
            "a child ending frees no slot of the global limit"
        );
        limiter.release("other", Outcome::Completed, Some(&other.id));
        resume.await.unwrap().unwrap();
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 3);
        assert_eq!(
            limiter.get(&next.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        limiter.release("root", Outcome::Completed, Some(&root.id));
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 4);
    }
    #[tokio::test]
    async fn native_cancel_resume_wakes_without_capacity_and_preserves_next_turn() {
        let limiter = limiter(1);
        let work = Arc::new(AtomicUsize::new(0));
        let root = limiter
            .enqueue_native(
                turn("root", counting(&work)),
                native_identity("root", None),
                None,
            )
            .unwrap();
        flush().await;
        let child = limiter.enqueue(turn("other", counting(&work))).unwrap();
        limiter.park_native("root", &root.id).unwrap();
        flush().await;
        let resume = {
            let limiter = limiter.clone();
            let id = root.id.clone();
            tokio::spawn(async move { limiter.resume_native("root", &id).await })
        };
        flush().await;
        limiter.mark_stopping(&root.id);
        assert!(resume.await.unwrap().is_err());
        assert_eq!(limiter.get(&root.id).unwrap().slot_held, Some(false));
        assert_eq!(
            limiter.get(&child.id).unwrap().state,
            RuntimeTaskState::Running
        );
        limiter.release("root", Outcome::Cancelled, Some(&root.id));
        assert!(limiter.park_native("root", &root.id).is_err());
    }
    #[tokio::test]
    async fn native_child_group_cap_does_not_occupy_extra_global_slots() {
        let limiter = limiter(16);
        let work = Arc::new(AtomicUsize::new(0));
        let mut tasks = vec![];
        for i in 0..4 {
            tasks.push(
                limiter
                    .enqueue_native(
                        turn(&format!("child-{i}"), counting(&work)),
                        native_identity("root", Some("child")),
                        group(2),
                    )
                    .unwrap(),
            );
        }
        let other = limiter.enqueue(turn("unrelated", counting(&work))).unwrap();
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 3);
        assert_eq!(
            limiter.get(&tasks[2].id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(
            limiter.get(&other.id).unwrap().state,
            RuntimeTaskState::Running
        );
        limiter.release("child-0", Outcome::Completed, Some(&tasks[0].id));
        flush().await;
        assert_eq!(work.load(Ordering::SeqCst), 4);
        assert_eq!(
            limiter.get(&tasks[3].id).unwrap().state,
            RuntimeTaskState::Queued
        );
    }
    // 3b: the children of a run follow the run's own limit, not the global one, and the rest wait.
    #[tokio::test]
    async fn native_children_follow_their_groups_limit_and_not_the_global_one() {
        let limiter = limiter(1);
        let work = Arc::new(AtomicUsize::new(0));
        let busy = limiter.enqueue(turn("busy", counting(&work))).unwrap();
        let enqueue = |session: String, key: &str, limit: u32| {
            limiter
                .enqueue_native(
                    turn(&session, counting(&work)),
                    native_identity("root", Some(&session)),
                    Some(NativeGroup {
                        key: key.into(),
                        limit,
                    }),
                )
                .unwrap()
        };
        let wide: Vec<_> = (0..5)
            .map(|i| enqueue(format!("wide-{i}"), "wide", 3))
            .collect();
        let narrow: Vec<_> = (0..2)
            .map(|i| enqueue(format!("narrow-{i}"), "narrow", 1))
            .collect();
        let waiting = limiter.enqueue(turn("waiting", counting(&work))).unwrap();
        flush().await;
        let state = |id: &str| limiter.get(id).unwrap().state;
        assert_eq!(state(&busy.id), RuntimeTaskState::Running);
        // Started: a native turn stays Starting until its runtime names it; a finished one is gone.
        let running = |tasks: &[RuntimeTask]| {
            tasks
                .iter()
                .filter(|t| {
                    limiter
                        .get(&t.id)
                        .is_some_and(|t| t.state != RuntimeTaskState::Queued)
                })
                .count()
        };
        assert_eq!(
            running(&wide),
            3,
            "three of five, with a global limit of one"
        );
        assert_eq!(running(&narrow), 1);
        assert_eq!(state(&waiting.id), RuntimeTaskState::Queued);
        limiter.release("wide-0", Outcome::Completed, Some(&wide[0].id));
        flush().await;
        assert_eq!(running(&wide), 3, "the next one starts in the freed place");
        assert_eq!(state(&waiting.id), RuntimeTaskState::Queued);
        limiter.release("busy", Outcome::Completed, Some(&busy.id));
        flush().await;
        assert_eq!(state(&waiting.id), RuntimeTaskState::Running);
        assert_eq!(work.load(Ordering::SeqCst), 1 + 4 + 1 + 1);
    }

    // --- editing, waiting_messages and moving to the front ----------------------------------

    #[tokio::test]
    async fn update_queued_edits_the_text_and_keeps_the_attachments() {
        let q = Queue::new();
        let file = json!({ "type": "file", "fileName": "B.ts" });
        let b = q.add(
            "B",
            "s",
            QueuedPrompt {
                attachments: Some(vec![file.clone()]),
                model: Some("m".into()),
                ..Default::default()
            },
        );
        q.limiter
            .update_queued(&b.task.id, "B edited".into())
            .unwrap();
        let prompt = lock(&b.prompt).clone();
        assert_eq!(prompt.content, "B edited");
        assert_eq!(prompt.attachments, Some(vec![file]));
        assert_eq!(prompt.model.as_deref(), Some("m"));
        assert_eq!(b.updated.load(Ordering::SeqCst), 1);
        // The edit is what starts.
        flush().await;
        q.limiter.release("s", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&q.log), ["active", "B edited"]);
    }

    #[tokio::test]
    async fn update_queued_refuses_what_cannot_be_edited() {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let plain = q.add("C", "s", QueuedPrompt::default());
        let command = q.add("/compact", "s", QueuedPrompt::default());
        let with_file = q.add(
            "D",
            "s",
            QueuedPrompt {
                attachments: Some(vec![json!({ "type": "file" })]),
                ..Default::default()
            },
        );
        let err = |result: Result<(), TaskError>| result.unwrap_err().0;
        // The running message is not editable, nor is an unknown task.
        assert_eq!(
            err(q.limiter.update_queued(&q.active.id, "x".into())),
            "The message has already left the queue."
        );
        assert_eq!(
            err(q.limiter.update_queued("nope", "x".into())),
            "The message has already left the queue."
        );
        assert_eq!(
            err(q.limiter.update_queued(
                &b.task.id,
                "  
"
                .into()
            )),
            "A message needs text or an attachment."
        );
        assert!(err(q.limiter.update_queued(&plain.task.id, "/help".into()))
            .starts_with("A slash command cannot be turned"));
        assert!(
            err(q.limiter.update_queued(&command.task.id, "words".into()))
                .starts_with("A slash command cannot be turned")
        );
        // A message with an attachment may lose all its text.
        q.limiter
            .update_queued(&with_file.task.id, String::new())
            .unwrap();
        assert_eq!(lock(&b.prompt).content, "B");
        assert_eq!(b.updated.load(Ordering::SeqCst), 0);
        // A message being delivered is refused.
        flush().await;
        q.limiter.set_process("s", Some(7));
        q.limiter.steer_queued(&b.task.id).await.unwrap();
        assert_eq!(
            err(q.limiter.update_queued(&b.task.id, "again".into())),
            "The message has already left the queue."
        );
    }

    #[tokio::test]
    async fn waiting_messages_lists_only_user_messages_that_still_wait_in_queue_order() {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        let _internal = q
            .limiter
            .enqueue(turn("s", logging(&q.log, "internal")))
            .unwrap();
        let c = q.add("C", "s", QueuedPrompt::default());
        let _other = q.add("O", "other", QueuedPrompt::default());
        let waiting = |limiter: &TaskLimiter| -> Vec<String> {
            limiter
                .waiting_messages("s")
                .into_iter()
                .map(|(id, prompt)| format!("{id}={}", prompt.content))
                .collect()
        };
        // The internal task has no prompt. A message that is starting is listed until its turn is
        // named, so a stop in that window loses nothing.
        assert_eq!(waiting(&q.limiter), ["active=active", "B=B", "C=C"]);
        q.limiter.update_queued(&c.task.id, "C2".into()).unwrap();
        assert_eq!(waiting(&q.limiter), ["active=active", "B=B", "C=C2"]);
        q.limiter.move_queued_to_front(&c.task.id).unwrap();
        assert_eq!(waiting(&q.limiter), ["active=active", "C=C2", "B=B"]);
        assert!(q.limiter.waiting_messages("nobody").is_empty());
        let _ = b;
    }

    #[tokio::test]
    async fn move_queued_to_front_moves_within_the_session_and_returns_the_running_task() {
        let q = Queue::new();
        let other = q.add("O", "other", QueuedPrompt::default());
        let b = q.add("B", "s", QueuedPrompt::default());
        let c = q.add("C", "s", QueuedPrompt::default());
        flush().await;
        let running = q.limiter.move_queued_to_front(&c.task.id).unwrap();
        assert_eq!(running.map(|task| task.id), Some(q.active.id.clone()));
        // Other sessions keep their places.
        let order = ids(&q.limiter);
        let at = |id: &str| order.iter().position(|x| x == id).unwrap();
        assert!(at(&q.active.id) < at(&other.task.id));
        assert!(at(&other.task.id) < at(&c.task.id));
        assert!(at(&c.task.id) < at(&b.task.id));
        q.limiter.release("s", Outcome::Completed, None);
        flush().await;
        // The limit is one: the other session's message was ahead of this session's.
        q.limiter.release("other", Outcome::Completed, None);
        flush().await;
        assert_eq!(started(&q.log), ["active", "O", "C"]);
        assert_eq!(
            q.limiter.move_queued_to_front("nope").unwrap_err().0,
            "The message has already left the queue."
        );
    }

    #[tokio::test]
    async fn move_queued_to_front_refuses_a_message_written_into_the_turn() {
        let q = Queue::new();
        let b = q.add("B", "s", QueuedPrompt::default());
        flush().await;
        q.limiter.set_process("s", Some(7));
        q.limiter.steer_queued(&b.task.id).await.unwrap();
        assert_eq!(
            q.limiter.move_queued_to_front(&b.task.id).unwrap_err().0,
            "This message is already being delivered."
        );
    }
}
