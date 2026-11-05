//! Scheduled messages: the "send later" timer core.
//!
//! Ports `backend/src/core/features/scheduled-messages.ts` and `scheduled-messages-store.ts`, the
//! scheduler cases of `scheduled-messages.test.ts` and the shape of `shared/scheduled-message.ts`.
//!
//! At `sendAt` the engine runs a per-kind PRE-SEND HOOK and, if the hook says so, DELIVERS the
//! message the same way a person does: it does NOT write to the CLI's stdin directly. It picks the
//! one window that should send ([`Scheduler::pick_scheduled_delivery_target`]) and pushes
//! `DELIVER_SCHEDULED_MESSAGE` to it; that window runs its normal submit path. The reservation is
//! kept until the window answers with `SCHEDULED_MESSAGE_DELIVERED` (at-least-once), which is why
//! `proceed: true` does NOT remove it here. If no window is available, delivery is skipped and the
//! reservation stays for the next attach. The engine is deliberately domain-agnostic: it never
//! knows *why* a send should proceed (quota reset, etc.). That decision lives entirely in the hook
//! a higher layer registers with [`Scheduler::register_hook`] ([`crate::recovery::auto_resume`]).
//!
//! Hook contract ([`HookResult`]):
//!
//! * `proceed`: deliver now via the chosen window; KEEP the reservation until its delivered-ACK
//!   arrives;
//! * `done` without `proceed`: give up, remove the reservation, tell the session (no send);
//! * neither: leave the reservation for a later restore or an explicitly re-armed timer.
//!
//! While an update of the app is being installed ([`crate::app_update::InstallGate`]) a due
//! reservation is not handed to a window: it waits and is looked at again every
//! [`INSTALL_RETRY`], so it goes out at once if the install does not go ahead, and stays in its
//! file for the next start if it does.
//!
//! A message the user schedules can repeat (hourly, daily, on weekdays, weekly, in a time zone;
//! [`recurrence`]). Its reservation then stays: `sendAt` is always the next run, and every run, once
//! the window has answered, moves it on ([`Scheduler::settle_scheduled_delivery`]). A run that is late
//! by more than its grace is not sent but recorded as missed, and one send per wake-up is the most
//! there is. The last run, its status and the failures in a row are kept in the reservation; three
//! sends that fail in a row pause it.
//!
//! The timers live in memory only. The reservations outlive the app in
//! `~/.ai-bridge/scheduled-messages.json` ([`store`]) and are re-armed whenever a session's CLI is
//! started ([`Scheduler::restore_schedules_for_session`], called from the session driver).

pub mod clock;
pub mod recurrence;
pub mod store;

pub use clock::{ElapsedClock, SystemClock, WallClock};
pub use recurrence::Repeat;
pub use store::{Patch, ScheduledStore, StoreError};

use crate::app_update::{GateSlot, InstallGate};
use crate::connections::{ConnectionId, Connections};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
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
    /// The window (panel) that created this reservation, when known. At send time the engine
    /// prefers delivering through this exact window (it is the window the user set the
    /// reservation from, so it best matches "a person sending from that window"); if it is gone,
    /// delivery falls back to another window on the session, then the most recently focused one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_id: Option<String>,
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

/// The window a due reservation is handed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryTarget {
    pub connection_id: ConnectionId,
    /// The window must load the session before it sends (it is not on it now).
    pub needs_session_switch: bool,
}

/// `2 ** 31 - 1`: the longest single wait (`setTimeout`'s limit; a longer one is waited in parts).
const MAX_TIMER_DELAY_MS: i64 = (1 << 31) - 1;

/// How long a due reservation waits before it is looked at again while an update is being
/// installed.
pub const INSTALL_RETRY: Duration = Duration::from_secs(2);

/// How long a due run of a repeating reservation waits for a window to appear before it looks
/// again (until its grace runs out).
pub const NO_WINDOW_RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Engine {
    /// Live timers keyed by reservation id (in memory; lost on a restart, rebuilt by restore).
    timers: HashMap<String, Timer>,
    /// One live recipient per reservation until ACK; a new connection may retry delivery.
    awaiting_delivery: HashMap<String, Awaiting>,
}

/// A delivery that is out with a window.
#[derive(Clone)]
struct Awaiting {
    connection: ConnectionId,
    /// Which run it is: the run's `sendAt` for a due one, `now:<id>` for "Run now". The window
    /// echoes it, so the answer of an earlier run does not settle this one.
    occurrence: String,
    /// The user asked for it (Run now): it does not move the next run.
    manual: bool,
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
    /// Due, with no window to send it.
    NoWindow,
    /// Due while a Run now was out with a window: moved on, nothing else recorded.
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
    Deliver(Option<DeliveryTarget>),
    /// No window yet for a repeating run that is still within its grace: the timer stays.
    Retry,
    GiveUp,
    Wait,
}

/// The "send later" engine.
pub struct Scheduler {
    store: ScheduledStore,
    sink: Arc<dyn Sink>,
    sessions: Arc<LiveSessions>,
    connections: Arc<Connections>,
    clock: Arc<dyn WallClock>,
    runtime: Handle,
    /// Per-kind pre-send hook registry; a kind with none always proceeds.
    hooks: Mutex<HashMap<String, ScheduleHook>>,
    engine: Mutex<Engine>,
    next_token: AtomicU64,
    /// The installing gate: nothing is delivered while the app is being updated.
    gate: GateSlot,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Scheduler {
    /// Must be called inside a Tokio runtime. The reservations are in `data_dir`
    /// (`~/.ai-bridge`).
    pub fn new(
        data_dir: &Path,
        sink: Arc<dyn Sink>,
        sessions: Arc<LiveSessions>,
        connections: Arc<Connections>,
    ) -> Arc<Self> {
        Self::with_clock(data_dir, sink, sessions, connections, Arc::new(SystemClock))
    }

    /// [`Scheduler::new`] with the wall clock replaced (a test with a paused runtime moves it
    /// together with the runtime's own).
    pub fn with_clock(
        data_dir: &Path,
        sink: Arc<dyn Sink>,
        sessions: Arc<LiveSessions>,
        connections: Arc<Connections>,
        clock: Arc<dyn WallClock>,
    ) -> Arc<Self> {
        let mut hooks = HashMap::new();
        // The default stub of AUTO_RESUME; `recovery::auto_resume` replaces it with the hook that
        // reports the timed retry.
        hooks.insert(kind::AUTO_RESUME.to_owned(), always_proceed());
        Arc::new(Self {
            store: ScheduledStore::in_data_dir(data_dir),
            sink,
            sessions,
            connections,
            clock,
            runtime: Handle::current(),
            hooks: Mutex::new(hooks),
            engine: Mutex::new(Engine::default()),
            next_token: AtomicU64::new(1),
            gate: GateSlot::default(),
        })
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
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

    // --- who gets it --------------------------------------------------------------------------

    /// The one window that should send a due reservation (`pickScheduledDeliveryTarget`), or
    /// `None` when no window is alive (the reservation then redelivers on the next attach).
    ///
    /// 1. A window already on the session, the reservation's own among them first (no switch
    ///    needed);
    /// 2. the reservation's own window, alive but on another session: it switches;
    /// 3. the most recently focused window: it switches.
    ///
    /// In the desktop app a window is both its connection and its panel: the reservation's panel
    /// id is the label of the window that made it.
    pub fn pick_scheduled_delivery_target(
        &self,
        session_id: &str,
        reservation_panel_id: Option<&str>,
    ) -> Option<DeliveryTarget> {
        let own = reservation_panel_id
            .filter(|panel| self.connections.contains(panel))
            .map(str::to_owned);
        let subscribers = self.sessions.subscribers(session_id);
        let target = |connection_id: String, needs_session_switch| DeliveryTarget {
            connection_id,
            needs_session_switch,
        };
        if !subscribers.is_empty() {
            if let Some(own) = own.as_ref().filter(|own| subscribers.contains(own)) {
                return Some(target(own.clone(), false));
            }
            if let Some(connection) = subscribers
                .iter()
                .find(|connection| self.connections.contains(connection))
            {
                return Some(target(connection.clone(), false));
            }
        }
        if let Some(own) = own {
            return Some(target(own, true));
        }
        self.connections
            .last_focused()
            .map(|connection| target(connection, true))
    }

    // --- arming -------------------------------------------------------------------------------

    /// Arm a timer for one reservation. `sendAt` in the past fires at once. Idempotent per
    /// reservation id (a second call for an already-armed id does nothing), so restore passes
    /// never create duplicate timers; a reservation whose delivery is out with a window that is
    /// still there is not armed either.
    pub fn register_timer(self: &Arc<Self>, message: ScheduledMessage, hook: ScheduleHook) {
        // A paused reservation does not run until it is resumed.
        if message.is_paused() {
            return;
        }
        let mut engine = self.engine();
        if engine.timers.contains_key(&message.id) {
            return;
        }
        if let Some(previous) = engine.awaiting_delivery.get(&message.id).cloned() {
            if self.connections.contains(&previous.connection) {
                return;
            }
            engine.awaiting_delivery.remove(&message.id);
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

        // An update of the app is being installed: nothing is delivered now (the window would only
        // be refused its send). Look again shortly; the timer stays registered, so a cancel or an
        // edit in between still finds it.
        if self.gate.is_up() {
            self.postpone(message, hook, token);
            return;
        }

        // A run the user asked for (Run now) is out with a window: this one is not sent as well.
        let in_flight = self
            .engine()
            .awaiting_delivery
            .get(&message.id)
            .is_some_and(|awaiting| self.connections.contains(&awaiting.connection));
        if in_flight {
            if message.repeat.is_some() {
                // Moved on; the manual run settles itself and re-arms.
                self.advance(&message.session_id, &message.id, Outcome::Skipped)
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

        // A run of a repeating message that is late by more than its grace (the app was closed or
        // the computer asleep) is not sent: it is recorded and the message moves to its next run.
        // One-off messages are sent however late.
        if let Some(repeat) = &message.repeat {
            let late = millis_from_iso(&message.send_at)
                .map_or(0, |due| self.clock.now_ms().saturating_sub(due));
            if late > repeat.grace_ms() {
                self.advance(&message.session_id, &message.id, Outcome::Missed)
                    .await;
                return;
            }
        }

        let result = hook(message.clone()).await;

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
            // A Run now that landed while the hook was deciding holds the window: this run is not
            // sent as well.
            if engine
                .awaiting_delivery
                .get(&message.id)
                .is_some_and(|awaiting| self.connections.contains(&awaiting.connection))
            {
                engine.timers.remove(&message.id);
                return;
            }
            // A run of a repeating message that finds no window (the app was just started and its
            // window is not up yet) is still on time: look again shortly, as long as its grace
            // allows. Only when the grace runs out with no window is the run given up.
            let target = result.proceed.then(|| {
                self.pick_scheduled_delivery_target(
                    &message.session_id,
                    message.panel_id.as_deref(),
                )
            });
            if matches!(target, Some(None))
                && message.repeat.is_some()
                && self.can_wait_for_window(&message)
            {
                Verdict::Retry
            } else {
                engine.timers.remove(&message.id);
                if let Some(target) = target {
                    // Deliver like a person would: hand the message to ONE chosen window, which
                    // runs its normal send path. The reservation is kept until that window answers
                    // (SCHEDULED_MESSAGE_DELIVERED), so a window dying mid-delivery redelivers. If
                    // no window is available right now, do nothing: the reservation stays and
                    // re-fires when a window attaches (restore).
                    if let Some(target) = &target {
                        engine.awaiting_delivery.insert(
                            message.id.clone(),
                            Awaiting {
                                connection: target.connection_id.clone(),
                                occurrence: message.send_at.clone(),
                                manual: false,
                            },
                        );
                    }
                    Verdict::Deliver(target)
                } else if result.done {
                    Verdict::GiveUp
                } else {
                    // A waiting hook leaves the reservation for restore or explicit re-arming.
                    Verdict::Wait
                }
            }
        };
        match verdict {
            Verdict::Deliver(Some(target)) => {
                // Only a repeating message names its run: a one-off one is its own, as it always was.
                let occurrence = message.repeat.is_some().then_some(message.send_at.as_str());
                self.push_delivery(&message, &target, occurrence);
            }
            Verdict::Deliver(None) => {
                // No window to send it and no grace left: a repeating message moves on to its next
                // run, which the status says; a one-off one stays for the next attach.
                if message.repeat.is_some() {
                    self.advance(&message.session_id, &message.id, Outcome::NoWindow)
                        .await;
                }
            }
            Verdict::Retry => self.postpone_by(message, hook, token, NO_WINDOW_RETRY),
            Verdict::Wait => {}
            Verdict::GiveUp => {
                // The hook gave up: drop the reservation and notify.
                if let Err(error) = self.store.remove(&message.session_id, &message.id).await {
                    tracing::warn!(id = %message.id, %error, "could not drop a scheduled message");
                }
                self.broadcast_update(&message.session_id).await;
            }
        }
    }

    /// Whether a due run of a repeating message can still wait one [`NO_WINDOW_RETRY`] for a window
    /// without going past its grace.
    fn can_wait_for_window(&self, message: &ScheduledMessage) -> bool {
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

    /// Hand a reservation to the window that sends it. `occurrence` names the run, when it has a
    /// name: the window echoes it, and does not take a later run for a repeat of this one.
    fn push_delivery(
        &self,
        message: &ScheduledMessage,
        target: &DeliveryTarget,
        occurrence: Option<&str>,
    ) {
        let mut payload = Map::new();
        payload.insert("id".into(), message.id.clone().into());
        payload.insert("sessionId".into(), message.session_id.clone().into());
        payload.insert("message".into(), message.message.clone().into());
        payload.insert(
            "needsSessionSwitch".into(),
            target.needs_session_switch.into(),
        );
        if let Some(occurrence) = occurrence {
            payload.insert("occurrence".into(), occurrence.into());
        }
        self.send_to(
            &target.connection_id,
            MessageType::DELIVER_SCHEDULED_MESSAGE,
            payload,
        );
    }

    fn send_to(&self, connection: &str, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self
            .sink
            .send_to(connection, Envelope::to_connection(kind, payload, None))
        {
            tracing::warn!(connection, %error, "could not deliver a scheduled message");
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

    /// Forget a reservation's timer and its pending delivery. A timer that is still sleeping
    /// stops; one that is running its hook has its result thrown away.
    fn forget(&self, id: &str) {
        let mut engine = self.engine();
        engine.awaiting_delivery.remove(id);
        Self::drop_timer(&mut engine, id);
    }

    /// Forget a reservation's timer only; a delivery that is out with a window stays.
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
    /// (a Run now does not move it), pause it after [`MAX_CONSECUTIVE_FAILURES`] failed sends in a
    /// row, arm its timer again unless it is paused, and tell the session.
    async fn advance(self: &Arc<Self>, session_id: &str, id: &str, outcome: Outcome) {
        let now = self.clock.now_ms();
        let modified = self
            .store
            .modify(session_id, id, |object| {
                let repeat = repeat_in(object)
                    .ok_or_else(|| StoreError("This message does not repeat.".into()))?;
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
                if !outcome.manual() {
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
                    // The Run now that is out with a window settles itself and re-arms.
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
    /// such reservation exists. Id, kind, panel and creation time are kept.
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
        // nothing). A paused reservation is not armed again. A delivery that is out with a window
        // for the very run the entry still holds stays: dropping it would send that run twice.
        let in_flight = self
            .engine()
            .awaiting_delivery
            .get(id)
            .is_some_and(|awaiting| awaiting.manual || awaiting.occurrence == updated.send_at);
        if in_flight {
            self.forget_timer(id);
        } else {
            self.forget(id);
        }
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

    /// The window a delivery went to reports what became of it. Settles only that window's
    /// current attempt: a rejected admission releases the claim for a later attach without
    /// deleting or immediately retrying the reservation. Other windows and stale acknowledgements
    /// cannot settle the active recipient's work. The reservation, when this settled one.
    ///
    /// `occurrence` is the run the window echoes (`DELIVER_SCHEDULED_MESSAGE` names it); an answer
    /// that names another run than the one out with the window is an old one and settles nothing.
    /// A repeating reservation stays and moves on to its next run; a one-off one is removed when
    /// delivered.
    pub async fn settle_scheduled_delivery(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        connection_id: &str,
        occurrence: Option<&str>,
        delivered: bool,
    ) -> Option<ScheduledMessage> {
        let current = || {
            self.engine()
                .awaiting_delivery
                .get(id)
                .filter(|awaiting| {
                    awaiting.connection == connection_id
                        && occurrence.is_none_or(|run| awaiting.occurrence == run)
                })
                .cloned()
        };
        let awaiting = current()?;
        let message = self
            .store
            .read_for_session(session_id)
            .await
            .into_iter()
            .find(|schedule| schedule.id == id)?;
        if current().is_none_or(|now| now.occurrence != awaiting.occurrence) {
            return None;
        }
        if message.repeat.is_some() {
            let outcome = match (awaiting.manual, delivered) {
                (false, true) => Outcome::Sent,
                (false, false) => Outcome::NotSent,
                (true, true) => Outcome::ManualSent,
                (true, false) => Outcome::ManualNotSent,
            };
            self.advance(session_id, id, outcome).await;
        } else if delivered {
            if let Err(error) = self.cancel_schedule(session_id, id).await {
                tracing::warn!(id, %error, "could not remove a delivered scheduled message");
            }
        } else {
            self.engine().awaiting_delivery.remove(id);
            // A Run now that was refused leaves the reservation as it was: still waiting for its
            // time, when that has not come. (A due one is not tried again by itself.)
            let waiting =
                millis_from_iso(&message.send_at).is_some_and(|due| due > self.clock.now_ms());
            if awaiting.manual && waiting {
                let hook = self.resolve_hook(&message.kind);
                self.register_timer(message.clone(), hook);
            }
        }
        Some(message)
    }

    /// Send a reservation now ("Run now"), through the same one-window delivery as a due run, the
    /// window that asked first. A repeating one keeps its next run; a one-off one is removed once
    /// the window says it was sent. The error is what the window shows.
    pub async fn run_scheduled_message(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        connection: &str,
    ) -> Result<(), StoreError> {
        let message = self
            .store
            .read_for_session(session_id)
            .await
            .into_iter()
            .find(|schedule| schedule.id == id)
            .ok_or_else(|| StoreError("No such scheduled message.".into()))?;
        if message.kind == kind::AUTO_RESUME {
            return Err(StoreError("Auto-resume runs on its own.".into()));
        }
        let target = self
            .pick_scheduled_delivery_target(session_id, Some(connection))
            .ok_or_else(|| StoreError("No window can send it now.".into()))?;
        let occurrence = format!("now:{}", uuid::Uuid::new_v4());
        {
            let mut engine = self.engine();
            if engine
                .awaiting_delivery
                .get(id)
                .is_some_and(|awaiting| self.connections.contains(&awaiting.connection))
            {
                return Err(StoreError("This message is being sent now.".into()));
            }
            engine.awaiting_delivery.insert(
                id.to_owned(),
                Awaiting {
                    connection: target.connection_id.clone(),
                    occurrence: occurrence.clone(),
                    manual: true,
                },
            );
        }
        self.push_delivery(&message, &target, Some(&occurrence));
        Ok(())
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
    /// alive so reservations that outlived an app restart resume ticking. Already-armed ids are
    /// skipped, so repeated calls are safe.
    pub async fn restore_schedules_for_session(self: &Arc<Self>, session_id: &str) {
        for message in self.store.read_for_session(session_id).await {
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
        engine.awaiting_delivery.clear();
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
