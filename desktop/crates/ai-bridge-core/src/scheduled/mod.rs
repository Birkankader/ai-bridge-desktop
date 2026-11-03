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
//! The timers live in memory only. The reservations outlive the app in
//! `~/.ai-bridge/scheduled-messages.json` ([`store`]) and are re-armed whenever a session's CLI is
//! started ([`Scheduler::restore_schedules_for_session`], called from the session driver).

pub mod clock;
pub mod store;

pub use clock::{ElapsedClock, SystemClock, WallClock};
pub use store::{Patch, ScheduledStore, StoreError};

use crate::app_update::{GateSlot, InstallGate};
use crate::connections::{ConnectionId, Connections};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use crate::sessions::LiveSessions;
use crate::time::millis_from_iso;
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(flatten)]
    pub extra: Map<String, Value>,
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

#[derive(Default)]
struct Engine {
    /// Live timers keyed by reservation id (in memory; lost on a restart, rebuilt by restore).
    timers: HashMap<String, Timer>,
    /// One live recipient per reservation until ACK; a new connection may retry delivery.
    awaiting_delivery: HashMap<String, ConnectionId>,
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
        let mut engine = self.engine();
        if engine.timers.contains_key(&message.id) {
            return;
        }
        if let Some(previous) = engine.awaiting_delivery.get(&message.id).cloned() {
            if self.connections.contains(&previous) {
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
            engine.timers.remove(&message.id);
            if result.proceed {
                // Deliver like a person would: hand the message to ONE chosen window, which runs
                // its normal send path. The reservation is kept until that window answers
                // (SCHEDULED_MESSAGE_DELIVERED), so a window dying mid-delivery redelivers. If no
                // window is available right now, do nothing: the reservation stays and re-fires
                // when a window attaches (restore).
                let target = self.pick_scheduled_delivery_target(
                    &message.session_id,
                    message.panel_id.as_deref(),
                );
                if let Some(target) = &target {
                    engine
                        .awaiting_delivery
                        .insert(message.id.clone(), target.connection_id.clone());
                }
                Verdict::Deliver(target)
            } else if result.done {
                Verdict::GiveUp
            } else {
                // A waiting hook leaves the reservation for restore or explicit re-arming.
                Verdict::Wait
            }
        };
        match verdict {
            Verdict::Deliver(Some(target)) => {
                let mut payload = Map::new();
                payload.insert("id".into(), message.id.clone().into());
                payload.insert("sessionId".into(), message.session_id.clone().into());
                payload.insert("message".into(), message.message.clone().into());
                payload.insert(
                    "needsSessionSwitch".into(),
                    target.needs_session_switch.into(),
                );
                self.send_to(
                    &target.connection_id,
                    MessageType::DELIVER_SCHEDULED_MESSAGE,
                    payload,
                );
            }
            Verdict::Deliver(None) | Verdict::Wait => {}
            Verdict::GiveUp => {
                // The hook gave up: drop the reservation and notify.
                if let Err(error) = self.store.remove(&message.session_id, &message.id).await {
                    tracing::warn!(id = %message.id, %error, "could not drop a scheduled message");
                }
                self.broadcast_update(&message.session_id).await;
            }
        }
    }

    /// Keep the timer of `message` and wake it again after [`INSTALL_RETRY`]. A timer that was
    /// replaced or cancelled meanwhile (another token, or none) is left alone.
    fn postpone(self: &Arc<Self>, message: ScheduledMessage, hook: ScheduleHook, token: u64) {
        let mut engine = self.engine();
        let Some(timer) = engine.timers.get_mut(&message.id) else {
            return;
        };
        if timer.token != token {
            return;
        }
        let scheduler = Arc::clone(self);
        let sleep = self.runtime.spawn(async move {
            tokio::time::sleep(INSTALL_RETRY).await;
            scheduler.wake(message, hook, token).await;
        });
        timer.sleeping = Some(sleep.abort_handle());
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
        if let Some(timer) = engine.timers.remove(id) {
            if let Some(sleep) = timer.sleeping {
                sleep.abort();
            }
        }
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

    /// Edit a reservation in place (message and/or sendAt): persist the patch, re-arm its timer
    /// against the (possibly new) sendAt, and broadcast. `false` when no such reservation exists.
    /// Id, kind, panel and creation time are kept.
    pub async fn edit_scheduled_message(
        self: &Arc<Self>,
        session_id: &str,
        id: &str,
        patch: &Patch,
    ) -> Result<bool, StoreError> {
        let Some(updated) = self.store.update(session_id, id, patch).await? else {
            return Ok(false);
        };
        // Clear the old timer first, so a new sendAt takes effect (registering an armed id does
        // nothing).
        self.forget(id);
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
    pub async fn settle_scheduled_delivery(
        &self,
        session_id: &str,
        id: &str,
        connection_id: &str,
        delivered: bool,
    ) -> Option<ScheduledMessage> {
        let is_recipient =
            || self.engine().awaiting_delivery.get(id).map(String::as_str) == Some(connection_id);
        if !is_recipient() {
            return None;
        }
        let message = self
            .store
            .read_for_session(session_id)
            .await
            .into_iter()
            .find(|schedule| schedule.id == id)?;
        if !is_recipient() {
            return None;
        }
        if delivered {
            if let Err(error) = self.cancel_schedule(session_id, id).await {
                tracing::warn!(id, %error, "could not remove a delivered scheduled message");
            }
        } else {
            self.engine().awaiting_delivery.remove(id);
        }
        Some(message)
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

/// The JSON of a reservation, as the ACK of `SCHEDULE_MESSAGE` and the list carry it.
pub fn to_json(message: &ScheduledMessage) -> Value {
    serde_json::to_value(message).unwrap_or_else(|_| json!({ "id": message.id }))
}

#[cfg(test)]
mod tests;
