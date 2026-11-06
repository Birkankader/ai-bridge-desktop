//! Scheduled messages: the "send later" timer core.
//!
//! Ports `backend/src/core/features/scheduled-messages.ts` and `scheduled-messages-store.ts`, the
//! scheduler cases of `scheduled-messages.test.ts` and the shape of `shared/scheduled-message.ts`.
//!
//! At `sendAt` the engine runs a per-kind PRE-SEND HOOK and, if the hook says so, SENDS the message
//! to its chat itself, through the same send a window makes ([`ChatSender`], which runs
//! `SEND_MESSAGE` in the core: the chat's queue, its CLI or the built-in agent). No window takes
//! part, so a due message goes out while the only window shows Settings, another chat, or nothing.
//! The engine is deliberately domain-agnostic: it never knows *why* a send should proceed (quota
//! reset, etc.). That decision lives entirely in the hook a higher layer registers with
//! [`Scheduler::register_hook`] ([`crate::recovery::auto_resume`]).
//!
//! Hook contract ([`HookResult`]):
//!
//! * `proceed`: send now;
//! * `done` without `proceed`: give up, remove the reservation, tell the session (no send);
//! * neither: leave the reservation for a later restore or an explicitly re-armed timer.
//!
//! # Once per run
//!
//! Every run has a durable identity: before the message is handed to the chat, the reservation
//! records the run (`delivery`: its `occurrence` and the `userMessageId` the message is sent with),
//! and the record goes when the run is settled (a one-off message removed, a repeating one moved to
//! its next run). A run whose record is still there when it is looked at again - the app stopped
//! between the send and its settling - is not sent blindly a second time: when the chat already has
//! a message with that id (waiting in its queue, or started in a built-in chat's journal), the run
//! is settled as sent; when a built-in chat holds it from before the restart, the same message id is
//! sent, which takes the held copy out; otherwise it is sent again with the same id. A CLI chat
//! keeps no queue across a restart, so a run of one whose prompt reached the CLI just before the app
//! stopped can go out twice.
//!
//! While an update of the app is being installed ([`crate::app_update::InstallGate`]) a due
//! reservation is not sent: it waits and is looked at again every [`INSTALL_RETRY`], so it goes
//! out at once if the install does not go ahead, and stays in its file for the next start if it
//! does.
//!
//! A message the user schedules can repeat (hourly, daily, on weekdays, weekly, in a time zone;
//! [`recurrence`]). Its reservation then stays: `sendAt` is always the next run, and every run, once
//! it is settled, moves it on. A run that is late by more than its grace is not sent but recorded as
//! missed, and one send per wake-up is the most there is. The last run, its status and the failures
//! in a row are kept in the reservation; three sends that fail in a row pause it.
//!
//! The chat's folder (`workingDir`) is recorded with the reservation when it is made. A reservation
//! an older release made has none; the engine then takes the folder from the live session or the
//! built-in agent's store, and until either knows it, the run waits as it waited for a window before
//! (status `noWindow` when its grace runs out).
//!
//! The timers live in memory only. The reservations outlive the app in
//! `~/.ai-bridge/scheduled-messages.json` ([`store`]) and are re-armed at the start of the app
//! ([`Scheduler::restore_all_schedules`]), whenever a session's CLI is started and whenever a window
//! asks for a chat's list ([`Scheduler::restore_schedules_for_session`]).

pub mod clock;
pub mod recurrence;
pub mod store;

pub use clock::{ElapsedClock, SystemClock, WallClock};
pub use recurrence::Repeat;
pub use store::{Patch, ScheduledStore, StoreError};

use crate::app_update::{GateSlot, InstallGate};
use crate::protocol::MessageType;
use crate::recovery::AutoResumeStatus;
use crate::sessions::LiveSessions;
use crate::time::{iso_from_millis, millis_from_iso};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

/// Which higher-level feature created a reservation (`ScheduledMessageKind`). It selects the
/// pre-send hook from the engine's per-kind registry. The value is whatever the entry holds, so a
/// kind a later version adds is not lost.
pub mod kind {
    /// Reservation created by the "auto-resume on limit reset" feature.
    pub const AUTO_RESUME: &str = "AUTO_RESUME";
    /// A plain "schedule send" the user created directly (from the command palette): an arbitrary
    /// message to deliver at an arbitrary time. No pre-send hook is registered for this kind, so
    /// the engine falls back to always-proceed and just delivers `message` at `sendAt`.
    pub const USER_SCHEDULED: &str = "USER_SCHEDULED";
}

/// A "send later" reservation bound to ONE chat session (`ScheduledMessage`). Field names are
/// preserved verbatim end to end; a key this build does not know is kept in `extra`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledMessage {
    /// Reservation id (unique per reservation).
    pub id: String,
    /// The session this reservation is bound to.
    pub session_id: String,
    /// ISO 8601 timestamp at which the message should be sent.
    pub send_at: String,
    /// The message to deliver at `sendAt` (e.g. "continue").
    pub message: String,
    /// Which higher-level feature created this reservation (selects the pre-send hook).
    #[serde(default)]
    pub kind: String,
    /// ISO 8601 timestamp at which the reservation was created.
    #[serde(default)]
    pub created_at: String,
    /// The window (panel) that created this reservation, when known. Kept as a record of where it
    /// was made; the send does not go through a window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_id: Option<String>,
    /// The chat's folder, so the message can be sent with no window on the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// The permission mode the window had when the message was scheduled or last edited. A chat
    /// whose CLI is running is sent in that CLI's mode instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_mode: Option<String>,
    /// The run being handed to the chat, until it is settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    /// How it repeats. Absent: a one-off message, removed once it is sent. Present: `sendAt` is the
    /// next run, and the reservation stays after each run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// A repeating message that does not run until it is resumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// Why it is paused when the user did not do it: [`PAUSED_AFTER_FAILURES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_reason: Option<String>,
    /// ISO 8601 timestamp of the last run (the due time of a missed one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<String>,
    /// What became of the last run: `sent`, `notSent`, `missed` or `noWindow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_status: Option<String>,
    /// Sends that were not admitted in a row; [`MAX_CONSECUTIVE_FAILURES`] pause the reservation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consecutive_failures: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One run on its way to the chat (`delivery`): written to the reservation before the message is
/// sent, removed when the run is settled.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    /// Which run: the run's `sendAt`, or `now:<id>` for Run now.
    pub occurrence: String,
    /// The id the message is sent with, the same every time this run is sent.
    pub user_message_id: String,
}

impl Delivery {
    fn manual(&self) -> bool {
        self.occurrence.starts_with(MANUAL_RUN)
    }
}

/// The start of the occurrence of a Run now.
const MANUAL_RUN: &str = "now:";

/// `pausedReason` of a reservation paused after [`MAX_CONSECUTIVE_FAILURES`] failed sends.
pub const PAUSED_AFTER_FAILURES: &str = "failures";

/// `pausedReason` of a reservation paused because its next run cannot be worked out (its time zone
/// is no longer known, or the stored repeat was edited by hand).
pub const PAUSED_NO_NEXT_RUN: &str = "no-next-run";

/// `lastStatus` values.
pub mod status {
    pub const SENT: &str = "sent";
    pub const NOT_SENT: &str = "notSent";
    pub const MISSED: &str = "missed";
    /// The run was due and the chat's folder was not known (the name is from when a window sent it).
    pub const NO_WINDOW: &str = "noWindow";
}

/// A repeating message is paused when this many sends in a row were not admitted by the chat.
pub const MAX_CONSECUTIVE_FAILURES: u32 = 3;

/// How many repeating messages one chat may have.
pub const MAX_REPEATING_PER_CHAT: usize = 20;

impl ScheduledMessage {
    pub fn is_paused(&self) -> bool {
        self.paused == Some(true)
    }
}

/// What a pre-send hook decided (`{ proceed, done?, error? }`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookResult {
    pub proceed: bool,
    pub done: bool,
    pub error: Option<String>,
}

impl HookResult {
    /// Deliver now.
    pub fn proceed() -> Self {
        Self {
            proceed: true,
            ..Self::default()
        }
    }

    /// Not yet: leave the reservation where it is.
    pub fn waiting() -> Self {
        Self::default()
    }

    /// Give up: drop the reservation.
    pub fn give_up(error: Option<String>) -> Self {
        Self {
            proceed: false,
            done: true,
            error,
        }
    }
}

pub type HookFuture = Pin<Box<dyn Future<Output = HookResult> + Send>>;

/// The pre-send hook of a reservation kind (`ScheduleHook`).
pub type ScheduleHook = Arc<dyn Fn(ScheduledMessage) -> HookFuture + Send + Sync>;

/// A hook that always delivers: the default of every kind nothing registered for.
pub fn always_proceed() -> ScheduleHook {
    Arc::new(|_| Box::pin(async { HookResult::proceed() }))
}

/// One message for a chat, as the engine hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledSend {
    pub session_id: String,
    pub working_dir: String,
    pub message: String,
    /// The run's durable id ([`Delivery::user_message_id`]).
    pub user_message_id: String,
    pub input_mode: Option<String>,
    /// The built-in chat holds this message from before a restart: the send takes that copy out.
    pub held: bool,
}

/// Whether a chat already has a run's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// Waiting in the chat's queue, running, or started in its journal.
    Admitted,
    /// Held by a built-in chat from before a restart (waiting for someone to send it).
    Held,
    /// Not there.
    No,
}

pub type SendFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;
pub type FindFuture = Pin<Box<dyn Future<Output = Found> + Send>>;

/// What sends a due message to its chat. The core's own is the `SEND_MESSAGE` handler
/// ([`crate::handlers`]); a test records.
pub trait ChatSender: Send + Sync {
    /// Queue `send` as a user message of its chat. `Err` is why the chat refused it.
    fn send(&self, send: ScheduledSend) -> SendFuture;
    /// Whether the chat has the message `user_message_id` already.
    fn find(&self, session_id: &str, working_dir: &str, user_message_id: &str) -> FindFuture;
    /// The chat's folder, when the reservation does not name it.
    fn working_dir(&self, session_id: &str) -> Option<String>;
    /// The mode of the chat's running CLI, when it has one.
    fn live_input_mode(&self, session_id: &str) -> Option<String>;
}

/// `2 ** 31 - 1`: the longest single wait (`setTimeout`'s limit; a longer one is waited in parts).
const MAX_TIMER_DELAY_MS: i64 = (1 << 31) - 1;

/// How long a due reservation waits before it is looked at again while an update is being
/// installed.
pub const INSTALL_RETRY: Duration = Duration::from_secs(2);

/// How long a due run of a repeating reservation whose chat's folder is not known yet waits before
/// it looks again (until its grace runs out).
pub const NO_WINDOW_RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Engine {
    /// Live timers keyed by reservation id (in memory; lost on a restart, rebuilt by restore).
    timers: HashMap<String, Timer>,
    /// The reservations whose run is being sent now, until it is settled: nothing sends them as well.
    sending: HashMap<String, Delivery>,
}

/// What became of a run of a repeating reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Sent at its time.
    Sent,
    /// The chat refused the send.
    NotSent,
    /// Late by more than the grace: not sent.
    Missed,
    /// Due, with the chat's folder not known.
    NoWindow,
    /// Due while a Run now was being sent: moved on, nothing else recorded.
    Skipped,
    /// Run now, sent.
    ManualSent,
    /// Run now, refused.
    ManualNotSent,
}

impl Outcome {
    fn manual(self) -> bool {
        matches!(self, Outcome::ManualSent | Outcome::ManualNotSent)
    }

    fn of(manual: bool, delivered: bool) -> Self {
        match (manual, delivered) {
            (false, true) => Outcome::Sent,
            (false, false) => Outcome::NotSent,
            (true, true) => Outcome::ManualSent,
            (true, false) => Outcome::ManualNotSent,
        }
    }

    fn status(self) -> Option<&'static str> {
        match self {
            Outcome::Sent | Outcome::ManualSent => Some(status::SENT),
            Outcome::NotSent | Outcome::ManualNotSent => Some(status::NOT_SENT),
            Outcome::Missed => Some(status::MISSED),
            Outcome::NoWindow => Some(status::NO_WINDOW),
            Outcome::Skipped => None,
        }
    }
}

struct Timer {
    /// Which timer this is: a stale wake-up finds another token (or none) and does nothing.
    token: u64,
    /// The sleep, until it ends. A timer that is running its hook is never aborted, only
    /// forgotten: its result is thrown away when it arrives.
    sleeping: Option<AbortHandle>,
}

enum Verdict {
    Send(String),
    /// The chat's folder is not known yet for a repeating run still within its grace: the timer
    /// stays.
    Retry,
    /// The chat's folder is not known and there is no grace left.
    NoFolder,
    GiveUp,
    Wait,
}

/// What was found of a run an earlier wake-up did not settle.
enum Leftover {
    /// Nothing (or a record of another run, now cleared): the reservation as it stands.
    None(ScheduledMessage),
    /// This very run, not in the chat yet: send it again under the same id.
    Resend(ScheduledMessage, Delivery, bool),
    /// It reached the chat and is settled now; the reservation was moved on or removed.
    Settled,
}

/// The "send later" engine.
pub struct Scheduler {
    store: ScheduledStore,
    sessions: Arc<LiveSessions>,
    clock: Arc<dyn WallClock>,
    runtime: Handle,
    /// Per-kind pre-send hook registry; a kind with none always proceeds.
    hooks: Mutex<HashMap<String, ScheduleHook>>,
    engine: Mutex<Engine>,
    next_token: AtomicU64,
    /// The installing gate: nothing is delivered while the app is being updated.
    gate: GateSlot,
    /// What sends a due message to its chat; set once the services exist.
    sender: Mutex<Option<Arc<dyn ChatSender>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Scheduler {
    /// Must be called inside a Tokio runtime. The reservations are in `data_dir`
    /// (`~/.ai-bridge`).
    pub fn new(data_dir: &Path, sessions: Arc<LiveSessions>) -> Arc<Self> {
        Self::with_clock(data_dir, sessions, Arc::new(SystemClock))
    }

    /// [`Scheduler::new`] with the wall clock replaced (a test with a paused runtime moves it
    /// together with the runtime's own).
    pub fn with_clock(
        data_dir: &Path,
        sessions: Arc<LiveSessions>,
        clock: Arc<dyn WallClock>,
    ) -> Arc<Self> {
        let mut hooks = HashMap::new();
        // The default stub of AUTO_RESUME; `recovery::auto_resume` replaces it with the hook that
        // reports the timed retry.
        hooks.insert(kind::AUTO_RESUME.to_owned(), always_proceed());
        Arc::new(Self {
            store: ScheduledStore::in_data_dir(data_dir),
            sessions,
            clock,
            runtime: Handle::current(),
            hooks: Mutex::new(hooks),
            engine: Mutex::new(Engine::default()),
            next_token: AtomicU64::new(1),
            gate: GateSlot::default(),
            sender: Mutex::new(None),
        })
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
    }

    /// Set what sends a due message to its chat.
    pub fn set_sender(&self, sender: Arc<dyn ChatSender>) {
        *lock(&self.sender) = Some(sender);
    }

    fn sender(&self) -> Option<Arc<dyn ChatSender>> {
        lock(&self.sender).clone()
    }

    pub fn store(&self) -> &ScheduledStore {
        &self.store
    }

    fn engine(&self) -> MutexGuard<'_, Engine> {
        lock(&self.engine)
    }

    /// Register (or replace) the pre-send hook for a reservation kind (`registerHook`).
    pub fn register_hook(&self, kind: &str, hook: ScheduleHook) {
        lock(&self.hooks).insert(kind.to_owned(), hook);
    }

    /// The hook for a kind, defaulting to always-proceed when none is registered.
    fn resolve_hook(&self, kind: &str) -> ScheduleHook {
        lock(&self.hooks)
            .get(kind)
            .cloned()
            .unwrap_or_else(always_proceed)
    }

    /// The folder of a reservation's chat: its own, or what the live session or the built-in
    /// agent's store knows (a reservation an older release made names none).
    fn folder_of(&self, message: &ScheduledMessage) -> Option<String> {
        message
            .working_dir
            .clone()
            .filter(|dir| !dir.is_empty())
            .or_else(|| self.sender()?.working_dir(&message.session_id))
    }

    fn is_sending(&self, id: &str) -> bool {
        self.engine().sending.contains_key(id)
    }

    // --- arming -------------------------------------------------------------------------------

    /// Arm a timer for one reservation. `sendAt` in the past fires at once. Idempotent per
    /// reservation id (a second call for an already-armed id does nothing), so restore passes
    /// never create duplicate timers.
    pub fn register_timer(self: &Arc<Self>, message: ScheduledMessage, hook: ScheduleHook) {
        // A paused reservation does not run until it is resumed.
        if message.is_paused() {
            return;
        }
        let mut engine = self.engine();
        if engine.timers.contains_key(&message.id) {
            return;
        }
        // An unreadable `sendAt` waits no time at all, and the hook decides what that means.
        let delay_ms = millis_from_iso(&message.send_at).map_or(0, |due| {
            (due - self.clock.now_ms()).clamp(0, MAX_TIMER_DELAY_MS)
        });
        let token = self.next_token.fetch_add(1, Ordering::SeqCst);
        let id = message.id.clone();
        let scheduler = Arc::clone(self);
        // The deadline is fixed now, not when the task first runs.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(delay_ms as u64);
        let sleep = self.runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            scheduler.wake(message, hook, token).await;
        });
        engine.timers.insert(
            id,
            Timer {
                token,
                sleeping: Some(sleep.abort_handle()),
            },
        );
    }

    /// Whether `token` is still the timer of reservation `id`.
    fn is_current(&self, id: &str, token: u64) -> bool {
        self.engine()
            .timers
            .get(id)
            .is_some_and(|timer| timer.token == token)
    }

    /// The timer callback (`fire`): run the hook, then act on its verdict.
    async fn wake(self: Arc<Self>, message: ScheduledMessage, hook: ScheduleHook, token: u64) {
        {
            let mut engine = self.engine();
            match engine.timers.get_mut(&message.id) {
                Some(timer) if timer.token == token => timer.sleeping = None,
                _ => return,
            }
        }
        // A long wait is cut in parts, and the wall clock can move backwards. Re-arm against
        // sendAt instead of sending early in either case.
        if millis_from_iso(&message.send_at).is_some_and(|due| due > self.clock.now_ms()) {
            {
                let mut engine = self.engine();
                if engine
                    .timers
                    .get(&message.id)
                    .is_none_or(|timer| timer.token != token)
                {
                    return;
                }
                engine.timers.remove(&message.id);
            }
            self.register_timer(message, hook);
            return;
        }

        // An update of the app is being installed: nothing is sent now (the chat would only refuse
        // it). Look again shortly; the timer stays registered, so a cancel or an edit in between
        // still finds it.
        if self.gate.is_up() {
            self.postpone(message, hook, token);
            return;
        }

        // A run the user asked for (Run now) is being sent: this one is not sent as well.
        if self.is_sending(&message.id) {
            if message.repeat.is_some() {
                // Moved on; the manual run settles itself and re-arms.
                self.advance(&message.session_id, &message.id, Outcome::Skipped, None)
                    .await;
            } else {
                // The manual run settles it. Nothing is left sleeping on a timer that is over.
                let mut engine = self.engine();
                if engine
                    .timers
                    .get(&message.id)
                    .is_some_and(|timer| timer.token == token)
                {
                    engine.timers.remove(&message.id);
                }
            }
            return;
        }

        // A run an earlier wake-up handed to the chat and never settled (the app stopped in
        // between) is settled once, or sent again under its own id; never a second message.
        let (message, resend) = match self.take_up_leftover(message).await {
            Leftover::None(message) => (message, None),
            Leftover::Resend(message, delivery, held) => (message, Some((delivery, held))),
            Leftover::Settled => return,
        };
        if !self.is_current(&message.id, token) {
            return;
        }

        // A run of a repeating message that is late by more than its grace (the app was closed or
        // the computer asleep) is not sent: it is recorded and the message moves to its next run.
        // One-off messages are sent however late.
        if let Some(repeat) = &message.repeat {
            let late = millis_from_iso(&message.send_at)
                .map_or(0, |due| self.clock.now_ms().saturating_sub(due));
            if late > repeat.grace_ms() {
                self.advance(
                    &message.session_id,
                    &message.id,
                    Outcome::Missed,
                    Some(&message.send_at),
                )
                .await;
                return;
            }
        }

        let result = hook(message.clone()).await;
        let folder = result.proceed.then(|| self.folder_of(&message)).flatten();
        let (delivery, held) = resend.unwrap_or_else(|| {
            let delivery = Delivery {
                occurrence: message.send_at.clone(),
                user_message_id: uuid::Uuid::new_v4().to_string(),
            };
            (delivery, false)
        });

        // Cancellation, editing or shutdown may invalidate a hook that was awaiting. Its timer
        // identity stayed registered meanwhile, so a restore could not fork it.
        let verdict = {
            let mut engine = self.engine();
            if engine
                .timers
                .get(&message.id)
                .is_none_or(|timer| timer.token != token)
            {
                return;
            }
            // A Run now that landed while the hook was deciding is being sent: this run is not
            // sent as well.
            if engine.sending.contains_key(&message.id) {
                engine.timers.remove(&message.id);
                return;
            }
            if !result.proceed {
                engine.timers.remove(&message.id);
                if result.done {
                    Verdict::GiveUp
                } else {
                    // A waiting hook leaves the reservation for restore or explicit re-arming.
                    Verdict::Wait
                }
            } else if let Some(folder) = folder {
                engine.timers.remove(&message.id);
                engine.sending.insert(message.id.clone(), delivery.clone());
                Verdict::Send(folder)
            } else if message.repeat.is_some() && self.can_wait_for_folder(&message) {
                // The chat's folder is not known yet (a reservation of an older release, just
                // after the app started): look again shortly, as long as the run's grace allows.
                Verdict::Retry
            } else {
                engine.timers.remove(&message.id);
                Verdict::NoFolder
            }
        };
        match verdict {
            Verdict::Send(folder) => {
                // The outcome is settled inside; a refusal was told to the session there.
                let _ = self.deliver(message, delivery, held, folder).await;
            }
            Verdict::Wait => {}
            Verdict::NoFolder => {
                // No grace left: a repeating message moves on to its next run, which the status
                // says; a one-off one stays for the next restore (a window opening its chat).
                if message.repeat.is_some() {
                    self.advance(
                        &message.session_id,
                        &message.id,
                        Outcome::NoWindow,
                        Some(&message.send_at),
                    )
                    .await;
                }
            }
            Verdict::Retry => self.postpone_by(message, hook, token, NO_WINDOW_RETRY),
            Verdict::GiveUp => {
                // The hook gave up: drop the reservation and notify.
                if let Err(error) = self.store.remove(&message.session_id, &message.id).await {
                    tracing::warn!(id = %message.id, %error, "could not drop a scheduled message");
                }
                self.broadcast_update(&message.session_id).await;
            }
        }
    }

    /// Whether a due run of a repeating message can still wait one [`NO_WINDOW_RETRY`] for its
    /// chat's folder without going past its grace.
    fn can_wait_for_folder(&self, message: &ScheduledMessage) -> bool {
        let (Some(repeat), Some(due)) = (&message.repeat, millis_from_iso(&message.send_at)) else {
            return false;
        };
        let retry_ms = i64::try_from(NO_WINDOW_RETRY.as_millis()).unwrap_or(i64::MAX);
        self.clock.now_ms().saturating_add(retry_ms) <= due.saturating_add(repeat.grace_ms())
    }

    /// Keep the timer of `message` and wake it again after [`INSTALL_RETRY`]. A timer that was
    /// replaced or cancelled meanwhile (another token, or none) is left alone.
    fn postpone(self: &Arc<Self>, message: ScheduledMessage, hook: ScheduleHook, token: u64) {
        self.postpone_by(message, hook, token, INSTALL_RETRY);
    }

    /// [`Scheduler::postpone`] with the wait chosen.
    fn postpone_by(
        self: &Arc<Self>,
        message: ScheduledMessage,
        hook: ScheduleHook,
        token: u64,
        delay: Duration,
    ) {
        let mut engine = self.engine();
        let Some(timer) = engine.timers.get_mut(&message.id) else {
            return;
        };
        if timer.token != token {
            return;
        }
        let scheduler = Arc::clone(self);
        let sleep = self.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            scheduler.wake(message, hook, token).await;
        });
        timer.sleeping = Some(sleep.abort_handle());
    }

    // --- sending ------------------------------------------------------------------------------

    /// A reservation that still records a run (`delivery`): settle it when the chat has its
    /// message, send it again under the same id when it is this run and the chat does not, and
    /// otherwise forget the record. A record whose chat's folder is not known stays.
    async fn take_up_leftover(self: &Arc<Self>, mut message: ScheduledMessage) -> Leftover {
        let Some(record) = message.delivery.clone() else {
            return Leftover::None(message);
        };
        let (Some(sender), Some(folder)) = (self.sender(), self.folder_of(&message)) else {
            return Leftover::None(message);
        };
        let found = sender
            .find(&message.session_id, &folder, &record.user_message_id)
            .await;
        if found == Found::Admitted {
            self.settle(&message.session_id, &message.id, &record, Ok(()))
                .await;
            return Leftover::Settled;
        }
        if !record.manual() && record.occurrence == message.send_at {
            return Leftover::Resend(message, record, found == Found::Held);
        }
        // Another run's record (a Run now cut off by a stop) that never reached the chat. A copy a
        // built-in chat holds stays held, for the user to send or remove.
        self.clear_record(&message.session_id, &message.id, &record)
            .await;
        message.delivery = None;
        Leftover::None(message)
    }

    /// Send one run of a reservation to its chat and settle it. The caller has put the run in
    /// `sending`; it leaves it once settled. `Err` is why the chat refused it.
    async fn deliver(
        self: &Arc<Self>,
        message: ScheduledMessage,
        delivery: Delivery,
        held: bool,
        folder: String,
    ) -> Result<(), String> {
        let result = self.send_run(&message, &delivery, held, folder).await;
        self.settle(&message.session_id, &message.id, &delivery, result.clone())
            .await;
        let mut engine = self.engine();
        if engine.sending.get(&message.id) == Some(&delivery) {
            engine.sending.remove(&message.id);
        }
        result
    }

    /// Record the run in the reservation, then hand the message to the chat.
    async fn send_run(
        &self,
        message: &ScheduledMessage,
        delivery: &Delivery,
        held: bool,
        folder: String,
    ) -> Result<(), String> {
        let sender = self
            .sender()
            .ok_or_else(|| "Nothing can send this message now.".to_owned())?;
        let record = serde_json::to_value(delivery).map_err(|error| error.to_string())?;
        // Written before the chat sees the message, so a stop in between is recognised.
        let recorded = self
            .store
            .modify(&message.session_id, &message.id, |object| {
                object.insert("delivery".into(), record);
                if !object.contains_key("workingDir") {
                    object.insert("workingDir".into(), folder.clone().into());
                }
                Ok(())
            })
            .await;
        match recorded {
            Ok(Some(_)) => {}
            Ok(None) => return Err("The scheduled message is gone.".into()),
            Err(error) => return Err(format!("The run could not be recorded: {error}")),
        }
        // The chat's views learn the run's id before its message arrives, so its row is known as
        // this run's (an auto-resume keeps its notice through a send that fails).
        self.broadcast_update(&message.session_id).await;
        let input_mode = sender
            .live_input_mode(&message.session_id)
            .or_else(|| message.input_mode.clone());
        sender
            .send(ScheduledSend {
                session_id: message.session_id.clone(),
                working_dir: folder,
                message: message.message.clone(),
                user_message_id: delivery.user_message_id.clone(),
                input_mode,
                held,
            })
            .await
    }

    /// A run is over: a repeating reservation records it and moves on, a one-off one sent is
    /// removed, a one-off one refused stays (a Run now keeps waiting for its time; a due one is not
    /// tried again by itself). A record of another run in the meantime is left alone.
    async fn settle(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        delivery: &Delivery,
        result: Result<(), String>,
    ) {
        let Some(message) = self
            .store
            .read_for_session(session_id)
            .await
            .into_iter()
            .find(|schedule| schedule.id == id)
        else {
            return;
        };
        if message
            .delivery
            .as_ref()
            .is_some_and(|record| record != delivery)
        {
            return;
        }
        let delivered = result.is_ok();
        if message.repeat.is_some() {
            self.advance(
                session_id,
                id,
                Outcome::of(delivery.manual(), delivered),
                Some(&delivery.occurrence),
            )
            .await;
        } else if delivered {
            if let Err(error) = self.cancel_schedule(session_id, id).await {
                tracing::warn!(id, %error, "could not remove a delivered scheduled message");
            }
        } else {
            self.clear_record(session_id, id, delivery).await;
            self.broadcast_update(session_id).await;
        }
        if let Err(error) = result {
            tracing::warn!(id, session_id, %error, "a scheduled message was not sent");
            if message.kind == kind::AUTO_RESUME {
                self.sessions.broadcast_to_session(
                    session_id,
                    MessageType::AUTO_RESUME_STATUS,
                    AutoResumeStatus::failed(session_id, id, error).to_payload(),
                    None,
                );
            }
        }
    }

    /// Take a run's record out of its reservation, when it is still that run's.
    async fn clear_record(&self, session_id: &str, id: &str, delivery: &Delivery) {
        let Ok(record) = serde_json::to_value(delivery) else {
            return;
        };
        let cleared = self
            .store
            .modify(session_id, id, |object| {
                if object.get("delivery") == Some(&record) {
                    object.remove("delivery");
                }
                Ok(())
            })
            .await;
        if let Err(error) = cleared {
            tracing::warn!(id, %error, "could not clear the run of a scheduled message");
        }
    }

    /// Broadcast the session's current reservation list so every subscriber refreshes.
    async fn broadcast_update(&self, session_id: &str) {
        let schedules = self.store.read_raw_for_session(session_id).await;
        let mut payload = Map::new();
        payload.insert("sessionId".into(), session_id.into());
        payload.insert("schedules".into(), Value::Array(schedules));
        self.sessions.broadcast_to_session(
            session_id,
            MessageType::SCHEDULED_MESSAGE_UPDATED,
            payload,
            None,
        );
    }

    /// Forget a reservation's timer and the run being sent. A timer that is still sleeping stops;
    /// one that is running its hook has its result thrown away.
    fn forget(&self, id: &str) {
        let mut engine = self.engine();
        engine.sending.remove(id);
        Self::drop_timer(&mut engine, id);
    }

    /// Forget a reservation's timer only; a run that is being sent stays.
    fn forget_timer(&self, id: &str) {
        Self::drop_timer(&mut self.engine(), id);
    }

    fn drop_timer(engine: &mut Engine, id: &str) {
        if let Some(timer) = engine.timers.remove(id) {
            if let Some(sleep) = timer.sleeping {
                sleep.abort();
            }
        }
    }

    /// A run of a repeating reservation is over: record what became of it, move it to its next run
    /// (a Run now does not move it, nor does a run that is no longer the one the entry holds), pause
    /// it after [`MAX_CONSECUTIVE_FAILURES`] failed sends in a row, arm its timer again unless it is
    /// paused, and tell the session. The run's record goes.
    async fn advance(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        outcome: Outcome,
        run: Option<&str>,
    ) {
        let now = self.clock.now_ms();
        let modified = self
            .store
            .modify(session_id, id, |object| {
                let repeat = repeat_in(object)
                    .ok_or_else(|| StoreError("This message does not repeat.".into()))?;
                if outcome != Outcome::Skipped {
                    object.remove("delivery");
                }
                let due = object
                    .get("sendAt")
                    .and_then(Value::as_str)
                    .and_then(millis_from_iso);
                if let Some(status) = outcome.status() {
                    object.insert("lastStatus".into(), status.into());
                    // A missed run is shown at the time it was due.
                    let ran = if outcome == Outcome::Missed {
                        due.unwrap_or(now)
                    } else {
                        now
                    };
                    object.insert("lastRunAt".into(), iso_from_millis(ran).into());
                }
                let failures = object
                    .get("consecutiveFailures")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                match outcome {
                    Outcome::Sent | Outcome::ManualSent => {
                        object.insert("consecutiveFailures".into(), 0.into());
                    }
                    Outcome::NotSent | Outcome::ManualNotSent => {
                        let failures = failures.saturating_add(1);
                        object.insert("consecutiveFailures".into(), failures.into());
                        if failures >= u64::from(MAX_CONSECUTIVE_FAILURES) {
                            object.insert("paused".into(), true.into());
                            object.insert("pausedReason".into(), PAUSED_AFTER_FAILURES.into());
                        }
                    }
                    Outcome::Missed | Outcome::NoWindow | Outcome::Skipped => {}
                }
                // An edit while the run was out already set the next run.
                let same_run =
                    run.is_none_or(|run| object.get("sendAt").and_then(Value::as_str) == Some(run));
                if !outcome.manual() && same_run {
                    let from = due.map_or(now, |due| due.max(now));
                    match repeat.next_after(from) {
                        Some(next) => {
                            object.insert("sendAt".into(), iso_from_millis(next).into());
                        }
                        None => {
                            // Not a silent stop: the row says it is paused and why.
                            object.insert("paused".into(), true.into());
                            object.insert("pausedReason".into(), PAUSED_NO_NEXT_RUN.into());
                        }
                    }
                }
                Ok(())
            })
            .await;
        match modified {
            Ok(Some(updated)) => {
                if outcome == Outcome::Skipped {
                    // The Run now that is being sent settles itself and re-arms.
                    self.forget_timer(id);
                } else {
                    self.forget(id);
                }
                let hook = self.resolve_hook(&updated.kind);
                self.register_timer(updated, hook);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(id, %error, "could not move a repeating scheduled message on");
                self.forget_timer(id);
            }
        }
        self.broadcast_update(session_id).await;
    }

    // --- the operations -----------------------------------------------------------------------

    /// Create a reservation: persist it, arm its timer, and broadcast the change.
    pub async fn schedule_message(
        self: &Arc<Self>,
        message: ScheduledMessage,
    ) -> Result<(), StoreError> {
        self.store.add(&message).await?;
        let hook = self.resolve_hook(&message.kind);
        let session_id = message.session_id.clone();
        self.register_timer(message, hook);
        self.broadcast_update(&session_id).await;
        Ok(())
    }

    /// Edit a reservation in place (message, sendAt, pause or resume, how it repeats): persist the
    /// patch, re-arm its timer against the (possibly new) sendAt, and broadcast. `false` when no
    /// such reservation exists. Id, kind, panel and creation time are kept; `input_mode`, when
    /// given, replaces the mode the message is sent in.
    ///
    /// Resuming, and a new `repeat`, set `sendAt` to the next matching time after now (the core's
    /// word, not the window's); a resume also clears the failure count. Pausing stops the timer.
    pub async fn edit_scheduled_message(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        patch: &Patch,
    ) -> Result<bool, StoreError> {
        // The new repeat is read and checked before anything is written.
        let new_repeat: Option<Option<Repeat>> = match &patch.repeat {
            None => None,
            Some(None) => Some(None),
            Some(Some(value)) => {
                let repeat: Repeat = serde_json::from_value(value.clone())
                    .map_err(|error| StoreError(format!("repeat is not valid: {error}")))?;
                repeat
                    .validate()
                    .map_err(|error| StoreError(format!("repeat: {error}")))?;
                Some(Some(repeat))
            }
        };
        if matches!(new_repeat, Some(None)) && patch.send_at.is_none() {
            return Err(StoreError(
                "A message that does not repeat needs the time to send it at.".into(),
            ));
        }
        let now = self.clock.now_ms();
        let Some(updated) = self
            .store
            .modify(session_id, id, |object| {
                patch.apply_fields(object);
                let mut next_run = false;
                match &new_repeat {
                    Some(None) => {
                        for key in REPEAT_KEYS {
                            object.remove(*key);
                        }
                    }
                    Some(Some(repeat)) => {
                        if object.get("kind").and_then(Value::as_str) == Some(kind::AUTO_RESUME) {
                            return Err(StoreError(
                                "Only a message you schedule can repeat.".into(),
                            ));
                        }
                        // The same repeat sent again (the user edited only the text) keeps the
                        // next run where it is.
                        let unchanged = repeat_in(object).as_ref() == Some(repeat);
                        let value = serde_json::to_value(repeat)
                            .map_err(|error| StoreError(error.to_string()))?;
                        object.insert("repeat".into(), value);
                        next_run = !unchanged;
                    }
                    None => {}
                }
                match patch.paused {
                    Some(true) => {
                        if repeat_in(object).is_none() {
                            return Err(StoreError(
                                "Only a repeating message can be paused.".into(),
                            ));
                        }
                        object.insert("paused".into(), true.into());
                        // The user paused it: there is no reason to show.
                        object.remove("pausedReason");
                    }
                    Some(false) => {
                        object.remove("paused");
                        object.remove("pausedReason");
                        object.remove("consecutiveFailures");
                        next_run = true;
                    }
                    None => {}
                }
                if next_run {
                    if let Some(repeat) = repeat_in(object) {
                        let next = repeat.next_after(now).ok_or_else(|| {
                            StoreError("The next run cannot be worked out.".into())
                        })?;
                        object.insert("sendAt".into(), iso_from_millis(next).into());
                    }
                }
                Ok(())
            })
            .await?
        else {
            return Ok(false);
        };
        // Clear the old timer first, so a new sendAt takes effect (registering an armed id does
        // nothing). A paused reservation is not armed again. A run that is being sent now stays:
        // it settles itself, and its record keeps it from going out twice.
        self.forget_timer(id);
        let hook = self.resolve_hook(&updated.kind);
        self.register_timer(updated, hook);
        self.broadcast_update(session_id).await;
        Ok(true)
    }

    /// Cancel a reservation: clear its timer, remove it from the store, and broadcast.
    pub async fn cancel_schedule(&self, session_id: &str, id: &str) -> Result<(), StoreError> {
        self.forget(id);
        self.store.remove(session_id, id).await?;
        self.broadcast_update(session_id).await;
        Ok(())
    }

    /// Send a reservation now ("Run now"), the same way a due run is sent. A repeating one keeps
    /// its next run; a one-off one is removed once the chat took it. The error is what the window
    /// shows: why it could not be sent.
    pub async fn run_scheduled_message(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
    ) -> Result<(), StoreError> {
        let read = || async {
            self.store
                .read_for_session(session_id)
                .await
                .into_iter()
                .find(|schedule| schedule.id == id)
        };
        let message = read()
            .await
            .ok_or_else(|| StoreError("No such scheduled message.".into()))?;
        if message.kind == kind::AUTO_RESUME {
            return Err(StoreError("Auto-resume runs on its own.".into()));
        }
        if self.is_sending(id) {
            return Err(StoreError("This message is being sent now.".into()));
        }
        // A run an earlier wake-up did not settle is settled first.
        let message = match self.take_up_leftover(message).await {
            Leftover::None(message) | Leftover::Resend(message, ..) => message,
            Leftover::Settled => match read().await {
                Some(message) => message,
                None => return Ok(()),
            },
        };
        let folder = self.folder_of(&message).ok_or_else(|| {
            StoreError("The chat's folder is not known yet. Open the chat, then try again.".into())
        })?;
        let delivery = Delivery {
            occurrence: format!("{MANUAL_RUN}{}", uuid::Uuid::new_v4()),
            user_message_id: uuid::Uuid::new_v4().to_string(),
        };
        {
            let mut engine = self.engine();
            if engine.sending.contains_key(id) {
                return Err(StoreError("This message is being sent now.".into()));
            }
            engine.sending.insert(id.to_owned(), delivery.clone());
        }
        self.deliver(message, delivery, false, folder)
            .await
            .map_err(StoreError)
    }

    /// Drop every reservation belonging to a session, clearing their timers first. Called when the
    /// session itself goes away, so a reservation can never fire into a conversation that no
    /// longer exists: the delivery would either resurrect a deleted session or fail with no one to
    /// report to.
    pub async fn cancel_schedules_for_session(&self, session_id: &str) -> Result<(), StoreError> {
        let schedules = self.store.read_raw_for_session(session_id).await;
        if schedules.is_empty() {
            return Ok(());
        }
        for id in schedules
            .iter()
            .filter_map(|entry| entry.get("id").and_then(Value::as_str))
        {
            self.forget(id);
        }
        self.store.remove_for_session(session_id).await?;
        self.broadcast_update(session_id).await;
        Ok(())
    }

    /// Re-arm timers for a session's persisted reservations. Called when a session's process comes
    /// alive and when a window asks for a chat's list, so reservations that outlived an app restart
    /// resume ticking. A reservation that does not name its chat's folder gets the live session's.
    /// Already-armed ids are skipped, so repeated calls are safe.
    pub async fn restore_schedules_for_session(self: &Arc<Self>, session_id: &str) {
        let live_folder = self
            .sessions
            .get_session(session_id)
            .map(|record| record.working_dir)
            .filter(|dir| !dir.is_empty());
        for mut message in self.store.read_for_session(session_id).await {
            if let (None, Some(folder)) = (&message.working_dir, &live_folder) {
                let learned = self
                    .store
                    .modify(session_id, &message.id, |object| {
                        if !object.contains_key("workingDir") {
                            object.insert("workingDir".into(), folder.clone().into());
                        }
                        Ok(())
                    })
                    .await;
                match learned {
                    Ok(Some(updated)) => message = updated,
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(id = %message.id, %error, "could not record the folder of a scheduled message");
                    }
                }
            }
            if self.engine().timers.contains_key(&message.id) {
                continue;
            }
            let hook = self.resolve_hook(&message.kind);
            self.register_timer(message, hook);
        }
    }

    /// Re-arm every chat's reservations, at the start of the app. A built-in chat has no process whose
    /// start would do it.
    pub async fn restore_all_schedules(self: &Arc<Self>) {
        for session_id in self.store.read_all().await.keys() {
            self.restore_schedules_for_session(session_id).await;
        }
    }

    /// Clear every armed timer (on shutdown and restart). Does not touch the persisted store.
    pub fn clear_all_timers(&self) {
        let mut engine = self.engine();
        for (_, timer) in engine.timers.drain() {
            if let Some(sleep) = timer.sleeping {
                sleep.abort();
            }
        }
        engine.sending.clear();
    }

    /// How many reservations have a live timer (tests).
    pub fn armed_count(&self) -> usize {
        self.engine().timers.len()
    }
}

/// The keys of an entry that only a repeating message has; a one-off message has none of them.
const REPEAT_KEYS: &[&str] = &[
    "repeat",
    "paused",
    "pausedReason",
    "lastRunAt",
    "lastStatus",
    "consecutiveFailures",
];

/// The `repeat` of a stored entry, when it has one this build can read.
fn repeat_in(object: &Map<String, Value>) -> Option<Repeat> {
    serde_json::from_value(object.get("repeat")?.clone()).ok()
}

/// The JSON of a reservation, as the ACK of `SCHEDULE_MESSAGE` and the list carry it.
pub fn to_json(message: &ScheduledMessage) -> Value {
    serde_json::to_value(message).unwrap_or_else(|_| json!({ "id": message.id }))
}

#[cfg(test)]
mod tests;
