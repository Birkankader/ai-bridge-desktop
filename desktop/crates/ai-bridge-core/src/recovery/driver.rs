//! The session driver's side of API recovery.
//!
//! Ports the `sessionRecovery` half of `backend/src/core/claude-process.ts`: `getSessionRecovery`,
//! `cancelApiRecovery`, and the four functions `ensureClaudeProcess` handed `new ApiRecovery(...)`
//! (`valid`, `status`, `failed`, `send`). The state machine is [`super::api_recovery`]; this file
//! is what runs its [`Effect`]s on the session: it broadcasts the status, sleeps the timer,
//! resends through the same path a user message takes, and releases the queue slot when the
//! cycle gives up.
//!
//! The machine lives in the session's [`SessionState`] next to the context budget, under the
//! driver's state lock, and nothing is ever run under that lock: [`ChatDriver::recovery_call`]
//! takes the effects out with the result and runs them once the lock is gone.

use super::api_failure::ApiFailureKind;
use super::api_recovery::{ApiRecovery, Dispatch, Effect, Lost, RecoveryPrompt};
use crate::chat::context_budget::ContextBudget;
use crate::chat::{object, ChatDriver, ChatError, EnsureParams, SessionState, StartDeclined};
use crate::protocol::MessageType;
use crate::tasks::{Outcome, RuntimeTaskState};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// What the closures `ensureClaudeProcess` gave `ApiRecovery` remembered from the call that
/// created it: the window and project a resend goes out for, and the permission mode to fall back
/// on when the session has none recorded.
#[derive(Debug, Clone)]
pub(crate) struct RecoveryTarget {
    pub connection_id: String,
    pub working_dir: String,
    pub input_mode: Option<String>,
}

/// The sleeping timer of a session's recovery. Dropping it (a cancel, a replacement, the session's
/// state going away) ends the sleep; once the sleep is over, the part of the task that sends is no
/// longer reachable from here and a cancel cannot cut it short, only make its answer moot.
pub(crate) type RecoveryTimer = oneshot::Sender<()>;

/// The effects of a session's recovery that are waiting to be run, and whether someone is running
/// them.
///
/// The machine says what it wants done under the driver's state lock; the effects must be run
/// without it. Two tasks that each took their effects under the lock and ran them afterwards could
/// run them in either order (a `waiting` status after the `idle` that followed it). So the effects
/// are queued under the lock, in the order the machine asked for them, and whoever finds nobody
/// running them runs all of them - the ones that arrive meanwhile too - in that order.
pub(crate) struct EffectQueue<E> {
    waiting: Vec<E>,
    running: bool,
}

impl<E> Default for EffectQueue<E> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            running: false,
        }
    }
}

impl<E> EffectQueue<E> {
    /// Queue `effects`. `true` when the caller is to run them (nobody is running any): it then
    /// takes [`EffectQueue::next_batch`] until that has nothing more.
    pub(crate) fn push(&mut self, effects: Vec<E>) -> bool {
        if effects.is_empty() {
            return false;
        }
        self.waiting.extend(effects);
        !std::mem::replace(&mut self.running, true)
    }

    /// What the runner runs next, oldest first. `None` ends the runner's job in this very step, so
    /// whatever is queued afterwards is run by the one that queues it.
    pub(crate) fn next_batch(&mut self) -> Option<Vec<E>> {
        if self.waiting.is_empty() {
            self.running = false;
            return None;
        }
        Some(std::mem::take(&mut self.waiting))
    }
}

/// Why a recovery resend did not go out.
enum SendFailure {
    /// The CLI was not started and the session was told why (`StartDeclined`).
    Declined,
    Message(String),
    /// The write failed because the CLI it was for had gone (it exited, or its stdin broke). The
    /// exit is handled on its own; the prompt may have to be scheduled again
    /// ([`ApiRecovery::dispatch_lost`]).
    Closed(String),
}

impl SessionState {
    /// The state of a session the driver has not seen yet.
    pub(crate) fn new(budget: ContextBudget, requested_model: Option<String>) -> Self {
        Self {
            budget,
            task_id: None,
            requested_model,
            text_only_models: Value::Null,
            recovery: ApiRecovery::new(),
            recovery_target: None,
            recovery_timer: None,
            recovery_effects: EffectQueue::default(),
        }
    }
}

impl ChatDriver {
    /// Remember who the first start of the session was for. Later starts leave it as it is, as
    /// the closure of the first call stayed what it captured.
    pub(crate) fn remember_recovery_target(
        &self,
        session_id: &str,
        connection_id: &str,
        working_dir: &str,
        input_mode: Option<&str>,
    ) {
        self.with_state(session_id, |state| {
            if state.recovery_target.is_none() {
                state.recovery_target = Some(RecoveryTarget {
                    connection_id: connection_id.to_owned(),
                    working_dir: working_dir.to_owned(),
                    input_mode: input_mode.map(str::to_owned),
                });
            }
        });
    }

    /// Run `call` on the session's recovery state, then run the effects it asked for. `None` when
    /// the session has no state (`getSessionRecovery(...)` was undefined).
    fn recovery_call<R>(
        &self,
        session_id: &str,
        call: impl FnOnce(&mut SessionState) -> R,
    ) -> Option<R> {
        let (value, run) = {
            let mut state = crate::chat::lock(&self.state);
            let state = state.session_states.get_mut(session_id)?;
            let value = call(state);
            let effects = state.recovery.take_effects();
            (value, state.recovery_effects.push(effects))
        };
        if run {
            self.run_recovery_effects(session_id);
        }
        Some(value)
    }

    /// Run the queued effects of the session, oldest first, until none is left (see
    /// [`EffectQueue`]). An effect that calls back into the recovery only queues; this loop runs
    /// it after the one in hand.
    fn run_recovery_effects(&self, session_id: &str) {
        loop {
            let batch = {
                let mut state = crate::chat::lock(&self.state);
                // A session whose state is gone has nothing left to run.
                state
                    .session_states
                    .get_mut(session_id)
                    .and_then(|state| state.recovery_effects.next_batch())
            };
            let Some(batch) = batch else {
                return;
            };
            self.apply_recovery_effects(session_id, batch);
        }
    }

    /// The `deps.valid()` of the recovery: the app is running, the session still exists and its
    /// turn is still in the queue and not being stopped.
    fn recovery_valid(&self, session_id: &str) -> bool {
        if self.deps.sessions.is_shutting_down()
            || self.deps.sessions.get_session(session_id).is_none()
        {
            return false;
        }
        let Some(Some(task_id)) = self.with_state(session_id, |state| state.task_id.clone()) else {
            return false;
        };
        self.deps
            .tasks
            .limiter()
            .get(&task_id)
            .is_some_and(|task| task.state != RuntimeTaskState::Stopping)
    }

    // --- what the stream tells it -------------------------------------------------------------

    /// One event of the CLI's stream: the budget and the cycle follow it (`recovery?.observe`).
    pub(crate) fn recovery_observe(&self, session_id: &str, event: &Value) {
        self.recovery_call(session_id, |state| {
            state.recovery.observe(&mut state.budget, event);
        });
    }

    /// The turn's `result`: true while the turn is held for a retry (`recovery?.result(event) ??
    /// false`).
    pub(crate) fn recovery_result(&self, session_id: &str, event: &Value) -> bool {
        let valid = self.recovery_valid(session_id);
        self.recovery_call(session_id, |state| {
            state.recovery.result(&state.budget, event, valid)
        })
        .unwrap_or(false)
    }

    /// The CLI died without a result: its stderr is the failure, and the turn ended on it. True
    /// while a retry is scheduled for it.
    pub(crate) fn recovery_observe_exit(&self, session_id: &str, error: &str) -> bool {
        let valid = self.recovery_valid(session_id);
        self.recovery_call(session_id, |state| {
            state.recovery.observe(
                &mut state.budget,
                &json!({ "type": "error", "error": error }),
            );
            state.recovery.result(
                &state.budget,
                &json!({ "type": "result", "is_error": true }),
                valid,
            )
        })
        .unwrap_or(false)
    }

    /// The session's CLI has exited. True when a retry's prompt had been dispatched to it (or was
    /// about to be) and nothing from it shows that it began on a turn: the prompt is scheduled again,
    /// at once, and goes to a CLI started with `--resume`, so the turn is still being recovered
    /// ([`ApiRecovery::exit_before_read`]). False, with the cycle ended and its failure told to the
    /// window, when the cycle has no resend left: whatever the CLI's exit code, so a clean exit does
    /// not leave a "compacting" status standing.
    pub(crate) fn recovery_resend_unread(&self, session_id: &str) -> bool {
        let valid = self.recovery_valid(session_id);
        self.recovery_call(session_id, |state| state.recovery.exit_before_read(valid))
            .unwrap_or(false)
    }

    /// A retry or compaction is waiting for its timer (`recovery.waiting ?? false`).
    pub(crate) fn recovery_waiting(&self, session_id: &str) -> bool {
        self.with_state(session_id, |state| state.recovery.waiting())
            .unwrap_or(false)
    }

    /// The session has a recovery and it does not let a message be steered into the turn
    /// (`recovery && !recovery.canSteer`).
    pub(crate) fn recovery_forbids_steering(&self, session_id: &str) -> bool {
        self.with_state(session_id, |state| !state.recovery.can_steer())
            .unwrap_or(false)
    }

    /// A user message is about to be written: start its cycle (`recovery.begin`). The prompt that
    /// is to be written instead of it, which is the same one unless it was swapped for `/compact`.
    pub(crate) fn recovery_begin(
        &self,
        session_id: &str,
        prompt: RecoveryPrompt,
    ) -> Result<RecoveryPrompt, ChatError> {
        let mut prompt = Some(prompt);
        let begun = self.recovery_call(session_id, |state| {
            let prompt = prompt.take().expect("the call runs once");
            state.recovery.begin(&state.budget, prompt)
        });
        match begun {
            Some(begun) => begun.map_err(ChatError),
            None => Ok(prompt.expect("nothing ran, so nothing was taken")),
        }
    }

    // --- Stop ---------------------------------------------------------------------------------

    /// `cancelApiRecovery`: a stop during backoff must release the retained queue slot at once.
    pub(crate) fn cancel_recovery(&self, session_id: &str) {
        let Some((waiting, task_id)) = self.recovery_call(session_id, |state| {
            let waiting = state.recovery.waiting();
            state.recovery.cancel();
            (waiting, state.task_id.clone())
        }) else {
            return;
        };
        if let (true, Some(task_id)) = (waiting, task_id) {
            self.deps.sessions.set_streaming(session_id, false);
            self.deps
                .tasks
                .limiter()
                .release(session_id, Outcome::Cancelled, Some(&task_id));
            self.broadcast(session_id, MessageType::STREAM_END, Map::new());
        }
    }

    /// Cancel the recovery of every session (a restart of the core).
    pub(crate) fn cancel_all_recoveries(&self) {
        let sessions: Vec<String> = crate::chat::lock(&self.state)
            .session_states
            .keys()
            .cloned()
            .collect();
        for session_id in sessions {
            self.cancel_recovery(&session_id);
        }
    }

    // --- running the effects ------------------------------------------------------------------

    fn apply_recovery_effects(&self, session_id: &str, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Status(status) => self.broadcast(
                    session_id,
                    MessageType::API_RECOVERY_STATUS,
                    status.to_payload(),
                ),
                Effect::Failed {
                    message,
                    kind,
                    declined,
                } => self.recovery_failed(session_id, message, kind, declined),
                Effect::Arm {
                    generation,
                    delay_ms,
                } => self.arm_recovery_timer(session_id, generation, delay_ms),
                Effect::Disarm => {
                    // Dropping the sender ends the sleep.
                    self.with_state(session_id, |state| state.recovery_timer = None);
                }
            }
        }
    }

    /// `deps.failed`: the cycle gave up. The user is told (unless the start was declined, whose
    /// reason the session already has), the turn is over and its slot is free.
    fn recovery_failed(
        &self,
        session_id: &str,
        message: String,
        kind: Option<ApiFailureKind>,
        declined: bool,
    ) {
        if !declined {
            let payload = match kind {
                Some(kind) => object([
                    ("error", Value::String(message)),
                    ("errorCode", "API_RECOVERY_STOPPED".into()),
                    ("kind", kind.as_str().into()),
                ]),
                None => object([("error", Value::String(message))]),
            };
            self.broadcast(session_id, MessageType::SERVICE_ERROR, payload);
        }
        self.deps.sessions.set_streaming(session_id, false);
        if let Some(Some(task_id)) = self.with_state(session_id, |state| state.task_id.clone()) {
            self.deps
                .tasks
                .limiter()
                .release(session_id, Outcome::Failed, Some(&task_id));
        }
    }

    /// `setTimeout`: after `delay_ms` the cycle is asked what to send. The delay is Node's; the
    /// configuration may shorten it for a test.
    fn arm_recovery_timer(&self, session_id: &str, generation: u64, delay_ms: i64) {
        let delay =
            Duration::from_millis(delay_ms.max(0) as u64).min(self.config.recovery_delay_cap);
        // The deadline is fixed now, not when the task first runs.
        let deadline = tokio::time::Instant::now() + delay;
        let (cancel, mut cancelled) = oneshot::channel::<()>();
        let driver = self.this();
        let id = session_id.to_owned();
        self.runtime.spawn(async move {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => {}
                _ = &mut cancelled => return,
            }
            driver.recovery_timer_fired(&id, generation).await;
        });
        // The previous timer, if any, is dropped here and stops. With no state the new one is
        // dropped at once, and stops too.
        self.with_state(session_id, |state| state.recovery_timer = Some(cancel));
    }

    /// The timer callback: send what the cycle wants sent, and tell it if that fails.
    async fn recovery_timer_fired(&self, session_id: &str, generation: u64) {
        let valid = self.recovery_valid(session_id);
        let Some(Some(dispatch)) =
            self.recovery_call(session_id, |state| state.recovery.fire(generation, valid))
        else {
            return;
        };
        let (message, declined) = match self.recovery_send(session_id, &dispatch).await {
            Ok(()) => return,
            Err(SendFailure::Declined) => (StartDeclined.to_string(), true),
            Err(SendFailure::Message(message)) => (message, false),
            Err(SendFailure::Closed(message)) => {
                // The CLI left while the prompt was going to it. Whichever of this and the exit
                // is handled first schedules the prompt again; the other finds it done.
                let valid = self.recovery_valid(session_id);
                let lost = self.recovery_call(session_id, |state| {
                    state.recovery.dispatch_lost(dispatch.seq, valid)
                });
                if matches!(lost, Some(Lost::Rearmed | Lost::Superseded)) {
                    return;
                }
                (message, false)
            }
        };
        self.recovery_call(session_id, |state| {
            state
                .recovery
                .send_failed(dispatch.generation, &message, declined);
        });
    }

    /// `deps.send`: start the CLI if it died, write the prompt the way the queue would, and say
    /// the stream is on again. Everything is checked again after each wait: the user may have
    /// pressed Stop, or closed the session, meanwhile.
    async fn recovery_send(
        &self,
        session_id: &str,
        dispatch: &Dispatch,
    ) -> Result<(), SendFailure> {
        let prompt: &RecoveryPrompt = &dispatch.prompt;
        if !self.recovery_valid(session_id) {
            return Ok(());
        }
        let Some((sending_task_id, Some(target))) = self.with_state(session_id, |state| {
            (state.task_id.clone(), state.recovery_target.clone())
        }) else {
            return Ok(());
        };
        let still_current = |driver: &Self| {
            driver.recovery_valid(session_id)
                && driver
                    .with_state(session_id, |state| state.task_id.clone())
                    .is_some_and(|task_id| task_id == sending_task_id)
        };
        let input_mode = self
            .deps
            .sessions
            .get_input_mode(session_id)
            .or_else(|| target.input_mode.clone());
        let driver: Arc<ChatDriver> = self.this();
        let started = driver
            .ensure_claude_process(
                EnsureParams::new(&target.working_dir, session_id)
                    .connection(&target.connection_id)
                    .input_mode(input_mode.as_deref())
                    .apply_reasoning_change(true),
            )
            .await
            .map_err(|error| SendFailure::Message(error.0))?;
        if !still_current(self) {
            if let Some(task_id) = &sending_task_id {
                self.deps
                    .tasks
                    .limiter()
                    .release(session_id, Outcome::Cancelled, Some(task_id));
            }
            return Ok(());
        }
        if !started {
            return Err(SendFailure::Declined);
        }
        // The CLI this waited for may have exited meanwhile, and the exit scheduled the prompt
        // again: that dispatch writes it, this one must not (the prompt would be written twice).
        // The chat is told about the prompt once, however often it is sent: this dispatch shows it
        // only when no earlier one of the same armed prompt did (one that went to a CLI that then
        // left). Asked in the same step as the check, so nothing can come between the two.
        let (current, first_showing) = self
            .recovery_call(session_id, |state| {
                let current = state.recovery.dispatch_current(dispatch.seq);
                (current, current && state.recovery.claim_echo(dispatch.seq))
            })
            .unwrap_or((false, false));
        if !current {
            return Ok(());
        }
        if first_showing && prompt.echo != Some(false) {
            self.broadcast(
                session_id,
                MessageType::USER_MESSAGE_BROADCAST,
                object([
                    ("sessionId", session_id.into()),
                    ("content", prompt.content.clone().into()),
                ]),
            );
        }
        // The CLI the prompt is about to go to, to tell afterwards whether a failed write was the
        // CLI's own end.
        let written_to = self.session_process(session_id);
        let failure = match self
            .send_message_to_process(
                session_id,
                &prompt.content,
                prompt.attachments.as_deref(),
                true,
                None,
            )
            .await
        {
            Ok(true) => None,
            Ok(false) => Some("Claude could not accept the automatic recovery message.".to_owned()),
            Err(error) => Some(error.0),
        };
        if let Some(message) = failure {
            // A failed write marks the pipe broken, so this is also true of a CLI that is alive but
            // cannot be written to; either way it is replaced before the prompt is sent again.
            let gone = written_to
                .as_ref()
                .is_none_or(|process| !process.writable());
            return Err(if gone {
                SendFailure::Closed(message)
            } else {
                SendFailure::Message(message)
            });
        }
        if still_current(self) {
            self.broadcast(session_id, MessageType::STREAM_START, Map::new());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::EffectQueue;

    // Task A asked for two effects and is running them; task B asks for one meanwhile. B's effect
    // must come after A's, and B must not run it itself while A is at it. (The old order of events
    // was the opposite: each took its effects under the lock and ran them after, in any order.)
    #[test]
    fn effects_asked_for_meanwhile_are_run_after_the_ones_in_hand_by_the_one_running() {
        let mut queue = EffectQueue::default();
        assert!(queue.push(vec!["a1", "a2"]), "nobody was running: A runs");
        let first = queue.next_batch().unwrap();
        assert_eq!(first, ["a1", "a2"]);
        // A is at "a1"; B arrives.
        assert!(!queue.push(vec!["b1"]), "A is running: B only queues");
        // A finished its batch and finds B's.
        assert_eq!(queue.next_batch().unwrap(), ["b1"]);
        // And C arrives while A is at "b1".
        assert!(!queue.push(vec!["c1", "c2"]));
        assert_eq!(queue.next_batch().unwrap(), ["c1", "c2"]);
        assert_eq!(queue.next_batch(), None);
        // A is over, in the same step that found nothing: the next one runs its own.
        assert!(queue.push(vec!["d1"]));
        assert_eq!(queue.next_batch().unwrap(), ["d1"]);
        assert_eq!(queue.next_batch(), None);
    }

    #[test]
    fn nothing_to_run_starts_no_runner_and_leaves_none_behind() {
        let mut queue: EffectQueue<&str> = EffectQueue::default();
        assert!(!queue.push(Vec::new()));
        assert_eq!(queue.next_batch(), None);
        assert!(queue.push(vec!["x"]), "an empty push did not take the job");
    }
}
