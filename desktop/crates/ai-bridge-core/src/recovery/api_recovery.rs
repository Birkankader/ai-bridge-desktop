//! The retry/compaction state machine that keeps a conversation going through API failures.
//!
//! Ports the `ApiRecovery` class of `backend/src/core/features/api-recovery.ts` with the "bounded
//! automatic recovery" cases of `api-recovery.test.ts`. One bounded cycle per admitted user
//! message. It retains the same queue slot across resume -> compact -> continue, so queued user
//! input cannot overtake it.
//!
//! Temporary failures (network, server, rate) are retried with growing delays up to a per-kind
//! limit, by asking Claude to continue where it stopped. A context failure escalates to
//! compaction, which rewrites the conversation. A reply cut off by the output limit is compacted
//! at once, then resumed in smaller steps.
//!
//! # What differs from the class, and why it is the same machine
//!
//! The class owned a `setTimeout` and called four injected functions (`valid`, `send`, `status`,
//! `failed`) from inside its methods. Here it is a plain state machine with nothing to call out
//! to: the methods change its state and leave what the class would have done as [`Effect`]s, in
//! order, for the caller to run once it has let go of the lock the machine lives under
//! ([`ApiRecovery::take_effects`]). The three that need the outside world are answered by the
//! caller instead of asked by the machine:
//!
//! * `valid()` is a flag the caller passes to [`ApiRecovery::result`] and [`ApiRecovery::fire`];
//! * the timer is [`Effect::Arm`]: the caller sleeps, then calls [`ApiRecovery::fire`] with the
//!   generation it was given;
//! * `send` is the [`Dispatch`] that [`ApiRecovery::fire`] returns, and a rejection of it comes
//!   back as [`ApiRecovery::send_failed`].
//!
//! # A prompt that went to a CLI that was already leaving
//!
//! The wait before an attempt can be 0 ms (an output-limit failure waits for nothing), and a CLI may
//! exit right after the result that started the wait. Then the timer can fire before the caller has
//! handled the exit, and the prompt goes to a CLI that is about to be gone: the exit, handled after
//! it, would end the turn. So a dispatch stays *in flight* until the CLI shows that it began on a
//! turn ([`shows_a_turn`]); if the CLI exits first, [`ApiRecovery::exit_before_read`] puts the same
//! prompt back on a 0 ms timer, and the caller starts the CLI again (`--resume`) and sends it once
//! more. The dispatch that went to the dead CLI is then out of date ([`ApiRecovery::dispatch_current`]
//! says so before its writer writes, so the prompt is never written twice), and one cycle resends at
//! most [`MAX_UNREAD_RESENDS`] times, so a CLI that dies at every start ends the turn with an error
//! (whatever its exit code says: the cycle is ended by [`ApiRecovery::exit_before_read`] itself, so a
//! status such as "compacting" is never left standing).
//!
//! The chat is told about a prompt once, however often it is sent: the sender asks
//! [`ApiRecovery::claim_echo`] after the dispatch check and shows the prompt only when it is the first
//! to claim it. A resend is the same armed prompt, so it does not show it again.
//!
//! The context budget is not owned either: the class wrapped it (`recovery.budget`), the driver
//! keeps it next to the machine in the session's state and lends it to the methods that read it.

use super::api_failure::{read_api_failure, transient_retry_delay, ApiFailure, ApiFailureKind};
use crate::chat::context_budget::{estimate_prompt_tokens, ContextBudget};
use crate::sessions::continue_prompts::{AUTO_CONTINUE_PROMPT, OUTPUT_CONTINUE_PROMPT};
use crate::sessions::js::{is_truthy, js_trim_start};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// Output-limit recoveries per user message. Each failure already stands for the CLI's own resume
/// attempts, so a reply that keeps outgrowing the limit after these needs the user to split the
/// work.
pub const MAX_OUTPUT_ATTEMPTS: u32 = 3;
/// Times one cycle sends a prompt again because the CLI it went to exited without showing that it
/// had read it. A CLI that dies at every start must end the turn, not be started for ever. (One exit
/// can use two: a write that failed because the CLI was leaving schedules the prompt, and the exit
/// then finds that dispatch in flight and schedules it once more.)
pub const MAX_UNREAD_RESENDS: u32 = 3;
/// Bounds alternating failure kinds, which each keep their own budget.
pub(crate) const MAX_TOTAL_TRANSIENT_ATTEMPTS: u32 = 12;
/// `setTimeout` overflows above this; a longer wait is never scheduled.
const MAX_TIMER_MS: i64 = 2_147_483_647;
/// The room kept free of the prompt when the whole window is the limit (`SAFETY_TOKENS`).
const PROMPT_SAFETY_TOKENS: i64 = 8_000;

/// Where the recovery is, as the window shows it (`RecoveryPhase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPhase {
    Waiting,
    Compacting,
    Continuing,
    Idle,
    Failed,
}

impl RecoveryPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Compacting => "compacting",
            Self::Continuing => "continuing",
            Self::Idle => "idle",
            Self::Failed => "failed",
        }
    }
}

/// `API_RECOVERY_STATUS` (`RecoveryStatus`).
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveryStatus {
    pub phase: RecoveryPhase,
    pub attempt: u32,
    /// When the next attempt is due (`Date.now()` milliseconds).
    pub retry_at: Option<i64>,
    /// The failure being recovered from. Absent for compaction the budget asked for.
    pub kind: Option<ApiFailureKind>,
    /// Automatic attempts allowed for this kind of failure, when bounded per kind.
    pub max_attempts: Option<u32>,
}

impl RecoveryStatus {
    fn new(phase: RecoveryPhase, attempt: u32) -> Self {
        Self {
            phase,
            attempt,
            retry_at: None,
            kind: None,
            max_attempts: None,
        }
    }

    /// The `API_RECOVERY_STATUS` payload: `{ ...status }`.
    pub fn to_payload(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert("phase".into(), self.phase.as_str().into());
        if let Some(kind) = self.kind {
            payload.insert("kind".into(), kind.as_str().into());
        }
        payload.insert("attempt".into(), self.attempt.into());
        if let Some(max_attempts) = self.max_attempts {
            payload.insert("maxAttempts".into(), max_attempts.into());
        }
        if let Some(retry_at) = self.retry_at {
            payload.insert("retryAt".into(), retry_at.into());
        }
        payload
    }
}

/// A message the recovery may send in place of the user's (`RecoveryPrompt`).
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveryPrompt {
    pub content: String,
    /// `Some(false)`: a preflight-delayed user message is already visible in the chat.
    pub echo: Option<bool>,
    /// As the window sent them.
    pub attachments: Option<Vec<Value>>,
}

impl RecoveryPrompt {
    pub fn text(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            echo: None,
            attachments: None,
        }
    }
}

/// What the machine wants done, in the order the class would have done it.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// `deps.status(status)`: broadcast `API_RECOVERY_STATUS`.
    Status(RecoveryStatus),
    /// `deps.failed(message, kind, cause)`. `declined`: the cause was a start the driver declined
    /// (`cause instanceof StartDeclined`), whose reason the session was already told.
    Failed {
        message: String,
        kind: Option<ApiFailureKind>,
        declined: bool,
    },
    /// `setTimeout`: call [`ApiRecovery::fire`] with `generation` after `delay_ms`.
    Arm { generation: u64, delay_ms: i64 },
    /// `clearTimeout` of the timer last armed.
    Disarm,
}

/// A prompt [`ApiRecovery::fire`] wants sent (`deps.send`). If sending it fails, say so with
/// [`ApiRecovery::send_failed`] and the same generation.
#[derive(Debug, Clone, PartialEq)]
pub struct Dispatch {
    pub generation: u64,
    /// Which dispatch of the cycle this is. A sender asks [`ApiRecovery::dispatch_current`] with it
    /// just before it writes, and writes nothing when a later dispatch has taken its place.
    pub seq: u64,
    pub prompt: RecoveryPrompt,
}

/// What [`ApiRecovery::dispatch_lost`] decided about a prompt that could not be written because
/// the CLI it was for had gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// The prompt is scheduled again, at once: the caller has nothing more to do.
    Rearmed,
    /// Something else has dealt with it (the exit was handled and rescheduled the prompt, or the
    /// cycle ended): the caller has nothing more to do.
    Superseded,
    /// The prompt cannot be sent again (the cycle's resends are used up, or the session went):
    /// fail the cycle with the send's own message ([`ApiRecovery::send_failed`]).
    GiveUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Normal,
    Resume,
    Compact,
    Continued,
}

/// What the status shows of a retry that has a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Progress {
    kind: ApiFailureKind,
    attempt: u32,
    max_attempts: u32,
}

/// What a scheduled attempt will do when its timer fires.
#[derive(Debug, Clone)]
struct Armed {
    generation: u64,
    stage: Stage,
    prompt: RecoveryPrompt,
    shown: RecoveryStatus,
    /// Whether the chat was already told about this prompt ([`ApiRecovery::claim_echo`]). It stays
    /// with the prompt when the prompt is scheduled again, so a resend is not shown a second time.
    echoed: bool,
}

/// A dispatched prompt that nothing from the CLI has shown to be read yet (see the module
/// documentation).
#[derive(Debug, Clone)]
struct Flight {
    seq: u64,
    armed: Armed,
}

/// Whether `event` shows that the CLI has begun on a turn, or ended one: the model's output, a
/// tool's result, a compaction or an API retry. The CLI's bookkeeping around a turn
/// (`session_state_changed`, `turn_duration`, ...) and the `init` of a fresh start say nothing
/// about a prompt, so they do not count: a fresh CLI announces itself before it reads anything.
fn shows_a_turn(event: &Value) -> bool {
    match event.get("type").and_then(Value::as_str) {
        Some("assistant" | "user" | "stream_event" | "result") => true,
        Some("system") => matches!(
            event.get("subtype").and_then(Value::as_str),
            Some("compact_boundary" | "api_retry")
        ),
        _ => false,
    }
}

/// `Date.now()`; replaceable so a test can fix what `retryAt` says.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// One bounded recovery cycle per admitted user message.
pub struct ApiRecovery {
    clock: Clock,
    effects: Vec<Effect>,
    timer: Option<Armed>,
    /// The prompt that [`ApiRecovery::fire`] last handed out, until the CLI shows that it read it.
    flight: Option<Flight>,
    /// Counts the dispatches of the cycle; a dispatch whose number is not the latest is out of date.
    dispatches: u64,
    /// How many times this cycle sent a prompt again for a CLI that left before reading it.
    unread_resends: u32,
    generation: u64,
    stage: Stage,
    active: bool,
    compacted: bool,
    compact_confirmed: bool,
    last_failure: Option<ApiFailure>,
    deferred: Option<RecoveryPrompt>,
    manual_command: bool,
    attempt: u32,
    transient_attempts: HashMap<ApiFailureKind, u32>,
    total_transient_attempts: u32,
    output_attempts: u32,
    /// Whether `/compact` compacts this conversation. An ACP harness compacts its context by
    /// itself and takes `/compact` only when it offers that command; any other would get it as an
    /// ordinary message for the model.
    compactable: bool,
}

impl Default for ApiRecovery {
    fn default() -> Self {
        Self::new()
    }
}

/// `harness` of a `system/init` event names a third-party agent behind the ACP bridge
/// (`isAcpHarness`).
fn is_acp_harness(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(crate::harness::is_acp_harness)
}

fn has_parent(event: &Value) -> bool {
    is_truthy(event.get("parent_tool_use_id")) || is_truthy(event.get("parentToolUseID"))
}

impl ApiRecovery {
    pub fn new() -> Self {
        Self::with_clock(Arc::new(crate::time::now_millis))
    }

    pub fn with_clock(clock: Clock) -> Self {
        Self {
            clock,
            effects: Vec::new(),
            timer: None,
            flight: None,
            dispatches: 0,
            unread_resends: 0,
            generation: 0,
            stage: Stage::Normal,
            active: false,
            compacted: false,
            compact_confirmed: false,
            last_failure: None,
            deferred: None,
            manual_command: false,
            attempt: 0,
            transient_attempts: HashMap::new(),
            total_transient_attempts: 0,
            output_attempts: 0,
            compactable: true,
        }
    }

    /// What the last calls asked for, oldest first. Take it before releasing the lock the machine
    /// lives under, run it after.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn status(&mut self, status: RecoveryStatus) {
        self.effects.push(Effect::Status(status));
    }

    /// A retry or a compaction is waiting for its timer (`recovery.waiting`).
    pub fn waiting(&self) -> bool {
        self.timer.is_some()
    }

    /// Whether a message typed during the turn may be steered into it (`recovery.canSteer`).
    pub fn can_steer(&self) -> bool {
        self.active
            && self.stage == Stage::Normal
            && !self.waiting()
            && !self.manual_command
            && self.last_failure.is_none()
    }

    /// The user's message is about to be written: start a cycle for it. May swap the prompt for
    /// `/compact` (the message is sent after it), and refuses one larger than the whole window.
    pub fn begin(
        &mut self,
        budget: &ContextBudget,
        prompt: RecoveryPrompt,
    ) -> Result<RecoveryPrompt, String> {
        self.cancel();
        self.status(RecoveryStatus::new(RecoveryPhase::Idle, 0));
        self.active = true;
        self.stage = Stage::Normal;
        self.compacted = false;
        self.compact_confirmed = false;
        self.last_failure = None;
        self.attempt = 0;
        self.transient_attempts.clear();
        self.total_transient_attempts = 0;
        self.output_attempts = 0;
        self.unread_resends = 0;
        self.manual_command = js_trim_start(&prompt.content).starts_with('/');
        if self.manual_command {
            return Ok(prompt);
        }
        let estimate = estimate_prompt_tokens(
            &prompt.content,
            prompt.attachments.as_deref().unwrap_or(&[]),
        );
        // Never silently truncate the user's instructions or attachments.
        let window = budget.window();
        if window != 0 && estimate >= window - budget.max_output() - PROMPT_SAFETY_TOKENS {
            self.active = false;
            return Err("This message may exceed the model context budget on its own. Shorten it or attach files by path.".into());
        }
        if self.compactable && budget.should_compact(estimate) {
            self.deferred = Some(RecoveryPrompt {
                echo: Some(false),
                ..prompt
            });
            self.stage = Stage::Compact;
            self.compacted = true;
            self.attempt += 1;
            let attempt = self.attempt;
            self.status(RecoveryStatus::new(RecoveryPhase::Compacting, attempt));
            return Ok(RecoveryPrompt::text("/compact"));
        }
        Ok(prompt)
    }

    /// One event of the CLI's stream. The budget follows it; so does the cycle.
    pub fn observe(&mut self, budget: &mut ContextBudget, event: &Value) {
        budget.observe(event);
        // A sub-agent's output is not the CLI having begun on the prompt: a background task can
        // speak long after its turn, and a CLI that then dies has still not read the retry.
        if has_parent(event) {
            return;
        }
        if shows_a_turn(event) {
            self.flight = None;
        }
        let event_type = event.get("type").and_then(Value::as_str);
        let subtype = event.get("subtype").and_then(Value::as_str);
        if event_type == Some("system") && subtype == Some("init") {
            self.compactable = !is_acp_harness(event.get("harness"))
                || event
                    .get("slash_commands")
                    .and_then(Value::as_array)
                    .is_some_and(|commands| commands.iter().any(|c| c.as_str() == Some("compact")));
        }
        if event_type == Some("system") && subtype == Some("compact_boundary") {
            self.compact_confirmed = true;
        }
        if let Some(failure) = read_api_failure(event) {
            budget.learn_error(&failure.text);
            self.last_failure = Some(failure);
        }
        // Native retries may already have recovered before the enclosing result.
        else if event_type == Some("assistant")
            && !is_truthy(event.get("error"))
            && !is_truthy(event.get("is_api_error_message"))
            && !is_truthy(event.get("isApiErrorMessage"))
        {
            self.last_failure = None;
        }
    }

    /// The turn's `result`. Returns true while an intermediate result is held for recovery.
    /// `valid`: the session and its turn are still there to recover (`deps.valid()`).
    pub fn result(&mut self, budget: &ContextBudget, event: &Value, valid: bool) -> bool {
        // A turn ended, so whatever was dispatched was read.
        self.flight = None;
        if !self.active || !valid {
            self.cancel();
            return false;
        }
        if self.waiting() {
            return true;
        }
        let failed =
            event.get("is_error") == Some(&Value::Bool(true)) || self.last_failure.is_some();
        let failure = self.last_failure.clone();
        if self.stage == Stage::Compact {
            // A dropped connection during compaction retries the compaction itself; the user's
            // held message stays deferred until it succeeds.
            if let (true, Some(failure)) = (failed, &failure) {
                if self.retry_transient(failure, Stage::Compact, RecoveryPrompt::text("/compact")) {
                    return true;
                }
            }
            if failed || !self.compact_confirmed {
                self.finish_failure(
                    "Automatic compaction did not complete. The conversation is preserved; retry /compact when the API is available.",
                    None,
                    false,
                );
                return false;
            }
            let next = self
                .deferred
                .take()
                .unwrap_or_else(|| RecoveryPrompt::text("continue"));
            self.schedule(Stage::Continued, next, 0, None);
            return true;
        }
        if failed {
            let Some(failure) = failure.filter(|_| !self.manual_command) else {
                self.cancel();
                return false;
            };
            if failure.kind == ApiFailureKind::Output {
                return self.recover_output(&failure);
            }
            if failure.kind != ApiFailureKind::Context {
                if self.retry_transient(
                    &failure,
                    Stage::Resume,
                    RecoveryPrompt::text(AUTO_CONTINUE_PROMPT),
                ) {
                    return true;
                }
                let attempts = self
                    .transient_attempts
                    .get(&failure.kind)
                    .copied()
                    .unwrap_or(0);
                self.finish_failure(
                    &format!(
                        "Automatic retry stopped after {attempts} attempts. The {} error is still present; the conversation is preserved.",
                        failure.kind
                    ),
                    Some(failure.kind),
                    false,
                );
                return false;
            }
            if self.stage == Stage::Normal {
                self.schedule(
                    Stage::Resume,
                    RecoveryPrompt::text("continue"),
                    failure.retry_ms,
                    None,
                );
                return true;
            }
            if self.stage == Stage::Resume && !self.compacted && self.compactable {
                self.compacted = true;
                self.schedule(
                    Stage::Compact,
                    RecoveryPrompt::text("/compact"),
                    (failure.retry_ms * 2).min(MAX_TIMER_MS),
                    None,
                );
                return true;
            }
            self.finish_failure(
                if self.compactable {
                    "Automatic recovery stopped after resume and compaction attempts. The API error is still present."
                } else {
                    "Automatic recovery stopped after a resume attempt. The context is still full; the conversation is preserved."
                },
                None,
                false,
            );
            return false;
        }
        if !self.manual_command
            && self.compactable
            && !self.compacted
            && !self.compact_confirmed
            && budget.should_compact(0)
        {
            self.compacted = true;
            self.schedule(Stage::Compact, RecoveryPrompt::text("/compact"), 0, None);
            return true;
        }
        self.cancel();
        false
    }

    /// The timer armed for `generation` ran out. The prompt to send now, if the cycle is still
    /// there to send it; `valid` as for [`Self::result`].
    pub fn fire(&mut self, generation: u64, valid: bool) -> Option<Dispatch> {
        match &self.timer {
            Some(armed) if armed.generation == generation => {}
            // Cancelled, or replaced by a later timer: nothing is due.
            _ => return None,
        }
        let armed = self.timer.take()?;
        if generation != self.generation || !valid {
            self.cancel();
            return None;
        }
        self.last_failure = None;
        self.dispatches += 1;
        let seq = self.dispatches;
        self.flight = Some(Flight {
            seq,
            armed: armed.clone(),
        });
        let mut shown = armed.shown;
        shown.phase = if armed.stage == Stage::Compact {
            RecoveryPhase::Compacting
        } else {
            RecoveryPhase::Continuing
        };
        shown.retry_at = None;
        self.status(shown);
        Some(Dispatch {
            generation,
            seq,
            prompt: armed.prompt,
        })
    }

    /// Whether the dispatch numbered `seq` is still the one the cycle wants written. The sender
    /// asks just before it writes: it is not when the CLI it waited for left and the prompt was
    /// scheduled again ([`Self::exit_before_read`]), or the cycle was stopped or replaced.
    pub fn dispatch_current(&self, seq: u64) -> bool {
        self.active && seq == self.dispatches
    }

    /// The CLI the session had has exited. If a dispatched prompt is still in flight - it went to
    /// that CLI (or was about to) and nothing since shows that the CLI began on a turn - the turn
    /// is not over: the same prompt goes back on a 0 ms timer, to be sent to a CLI started again.
    /// True when it did, which is when the caller counts the turn as still recovering.
    ///
    /// `valid` as for [`Self::result`]. False without a prompt in flight. False too when the cycle's
    /// resends are used up ([`MAX_UNREAD_RESENDS`]), and then the cycle is over, with its failure
    /// message ([`Effect::Failed`]) and a `failed` status, whatever the CLI's exit code is: the exit
    /// that the caller reports for a non-zero code would end the cycle too, but a clean exit would
    /// leave the last status ("compacting") standing for ever.
    pub fn exit_before_read(&mut self, valid: bool) -> bool {
        let Some(flight) = self.flight.take() else {
            return false;
        };
        if !self.active || !valid {
            return false;
        }
        if self.unread_resends >= MAX_UNREAD_RESENDS {
            self.finish_failure(
                "Automatic recovery stopped: Claude kept exiting before it read the automatic message. The conversation is preserved.",
                None,
                false,
            );
            return false;
        }
        self.reschedule(flight.armed);
        true
    }

    /// Whether the sender of the dispatch numbered `seq` is to show its prompt in the chat now: true
    /// the first time the prompt is claimed, false when an earlier dispatch of the same armed prompt
    /// (one that went to a CLI that then left) already did. The sender asks right after
    /// [`Self::dispatch_current`] said yes, and shows the prompt only when this does; a dispatch that
    /// is out of date never claims, so the prompt is shown by the one that writes it.
    pub fn claim_echo(&mut self, seq: u64) -> bool {
        match self.flight.as_mut() {
            Some(flight) if flight.seq == seq => !std::mem::replace(&mut flight.armed.echoed, true),
            // No flight to remember it in: nothing can be sent again for it, either.
            _ => true,
        }
    }

    /// The dispatch numbered `seq` could not be written because the CLI it was for had gone. The
    /// exit may have been handled first, and then it has already scheduled the prompt again
    /// ([`Lost::Superseded`]); if not, this does it ([`Lost::Rearmed`]), and the exit that follows
    /// finds a retry waiting. `valid` as for [`Self::result`].
    pub fn dispatch_lost(&mut self, seq: u64, valid: bool) -> Lost {
        if !self.active || seq != self.dispatches {
            return Lost::Superseded;
        }
        match self.flight.take() {
            Some(flight)
                if flight.seq == seq && valid && self.unread_resends < MAX_UNREAD_RESENDS =>
            {
                self.reschedule(flight.armed);
                Lost::Rearmed
            }
            _ => Lost::GiveUp,
        }
    }

    /// Put a prompt that was dispatched in vain back on a 0 ms timer, as the same attempt: it
    /// shows as `waiting` again and the dispatches before it are out of date.
    fn reschedule(&mut self, armed: Armed) {
        self.unread_resends += 1;
        self.dispatches += 1;
        let generation = self.generation;
        let mut shown = armed.shown.clone();
        shown.phase = RecoveryPhase::Waiting;
        shown.retry_at = Some((self.clock)());
        self.status(shown.clone());
        self.timer = Some(Armed {
            generation,
            shown,
            ..armed
        });
        self.effects.push(Effect::Arm {
            generation,
            delay_ms: 0,
        });
    }

    /// Sending a dispatched prompt failed (`send` rejected). `declined`: the CLI was not started
    /// and the session was already told why. A cycle that has been cancelled since ignores it.
    pub fn send_failed(&mut self, generation: u64, message: &str, declined: bool) {
        if generation == self.generation {
            self.finish_failure(message, None, declined);
        }
    }

    /// Stop: no retry is pending any more (`recovery.cancel()`).
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.dispatches += 1;
        self.flight = None;
        if self.timer.take().is_some() {
            self.effects.push(Effect::Disarm);
        }
        self.deferred = None;
        if self.active {
            let attempt = self.attempt;
            self.status(RecoveryStatus::new(RecoveryPhase::Idle, attempt));
        }
        self.active = false;
    }

    fn finish_failure(&mut self, message: &str, kind: Option<ApiFailureKind>, declined: bool) {
        self.cancel();
        let mut status = RecoveryStatus::new(RecoveryPhase::Failed, self.attempt);
        status.kind = kind;
        self.status(status);
        self.effects.push(Effect::Failed {
            message: message.to_owned(),
            kind,
            declined,
        });
    }

    /// Resume a reply the output limit cut off. The first time, compact first: a nearly full
    /// context also shrinks the output budget the CLI is started with, and once compaction frees
    /// room the CLI restarts with the larger budget before the reply continues.
    fn recover_output(&mut self, failure: &ApiFailure) -> bool {
        self.output_attempts += 1;
        let attempt = self.output_attempts;
        if attempt > MAX_OUTPUT_ATTEMPTS {
            self.finish_failure(
                &format!("Automatic recovery stopped after {MAX_OUTPUT_ATTEMPTS} attempts. Claude's reply still exceeds the output token limit; the conversation is preserved."),
                Some(ApiFailureKind::Output),
                false,
            );
            return false;
        }
        let progress = Progress {
            kind: failure.kind,
            attempt,
            max_attempts: MAX_OUTPUT_ATTEMPTS,
        };
        if self.compactable && !self.compacted {
            self.compacted = true;
            self.deferred = Some(RecoveryPrompt::text(OUTPUT_CONTINUE_PROMPT));
            self.schedule(
                Stage::Compact,
                RecoveryPrompt::text("/compact"),
                failure.retry_ms,
                Some(progress),
            );
        } else {
            self.schedule(
                Stage::Resume,
                RecoveryPrompt::text(OUTPUT_CONTINUE_PROMPT),
                failure.retry_ms,
                Some(progress),
            );
        }
        true
    }

    /// Schedule the next attempt for a temporary failure, or return false once its budget is
    /// spent.
    fn retry_transient(
        &mut self,
        failure: &ApiFailure,
        stage: Stage,
        prompt: RecoveryPrompt,
    ) -> bool {
        let Some(max_attempts) = failure
            .kind
            .max_attempts()
            .filter(|_| failure.kind.is_transient())
        else {
            return false;
        };
        let attempt = self
            .transient_attempts
            .get(&failure.kind)
            .copied()
            .unwrap_or(0)
            + 1;
        if attempt > max_attempts || self.total_transient_attempts >= MAX_TOTAL_TRANSIENT_ATTEMPTS {
            return false;
        }
        self.transient_attempts.insert(failure.kind, attempt);
        self.total_transient_attempts += 1;
        self.schedule(
            stage,
            prompt,
            transient_retry_delay(failure, attempt),
            Some(Progress {
                kind: failure.kind,
                attempt,
                max_attempts,
            }),
        );
        true
    }

    fn schedule(
        &mut self,
        stage: Stage,
        prompt: RecoveryPrompt,
        delay_ms: i64,
        progress: Option<Progress>,
    ) {
        self.stage = stage;
        self.last_failure = None;
        self.compact_confirmed = false;
        let generation = self.generation;
        self.attempt += 1;
        let mut shown = match progress {
            Some(progress) => {
                let mut status = RecoveryStatus::new(RecoveryPhase::Waiting, progress.attempt);
                status.kind = Some(progress.kind);
                status.max_attempts = Some(progress.max_attempts);
                status
            }
            None => RecoveryStatus::new(RecoveryPhase::Waiting, self.attempt),
        };
        shown.retry_at = Some((self.clock)() + delay_ms);
        self.status(shown.clone());
        self.timer = Some(Armed {
            generation,
            stage,
            prompt,
            shown,
            echoed: false,
        });
        self.effects.push(Effect::Arm {
            generation,
            delay_ms,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Env;
    use serde_json::json;
    use std::sync::atomic::{AtomicI64, Ordering};

    const CONTEXT_ERROR: &str = "API Error:400 This model's maximum context length is 126000 tokens. However, you requested 32000 output tokens and your prompt contains at lease 101011 input tokens, for a total of at least 133011 tokens. Please reduce the length of the input prompt or the number of requested output tokens. (parameter=input_token, value=101011)";
    const OUTPUT_ERROR: &str = "API Error: Claude's response exceeded the 8192 output token maximum. To configure this behavior, set the CLAUDE_CODE_MAX_OUTPUT_TOKENS environment variable.";

    fn api(text: &str) -> Value {
        json!({ "type": "assistant", "is_api_error_message": true,
            "message": { "content": [{ "type": "text", "text": text }] } })
    }

    fn cut_off() -> Value {
        let mut event = api(OUTPUT_ERROR);
        event["error"] = "max_output_tokens".into();
        event
    }

    fn result_event(is_error: bool) -> Value {
        json!({ "type": "result", "is_error": is_error })
    }

    fn compact_boundary() -> Value {
        json!({ "type": "system", "subtype": "compact_boundary" })
    }

    /// The machine with a fake clock and a fake timer, standing in for the driver: the `Arm` it
    /// asks for becomes a pending deadline, [`Fixture::advance`] runs it when time passes, and
    /// every prompt dispatched is recorded as `sent` (the class's `send` mock).
    struct Fixture {
        recovery: ApiRecovery,
        budget: ContextBudget,
        now: Arc<AtomicI64>,
        pending: Option<(i64, u64)>,
        valid: bool,
        sent: Vec<RecoveryPrompt>,
        /// The `seq` of each dispatch, in step with `sent`.
        seqs: Vec<u64>,
        statuses: Vec<RecoveryStatus>,
        failed: Vec<(String, Option<ApiFailureKind>, bool)>,
        /// The next dispatch is rejected with this message (and whether the start was declined).
        reject_next: Option<(String, bool)>,
        /// What each wait asked for, in milliseconds.
        waits: Vec<i64>,
        _tempdir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let tempdir = tempfile::tempdir().unwrap();
            let now = Arc::new(AtomicI64::new(1_000_000));
            let clock: Clock = {
                let now = Arc::clone(&now);
                Arc::new(move || now.load(Ordering::SeqCst))
            };
            let budget =
                ContextBudget::new(&Map::new(), &Env::new(), Some("custom"), tempdir.path());
            let mut fixture = Self {
                recovery: ApiRecovery::with_clock(clock),
                budget,
                now,
                pending: None,
                valid: true,
                sent: Vec::new(),
                seqs: Vec::new(),
                statuses: Vec::new(),
                failed: Vec::new(),
                reject_next: None,
                waits: Vec::new(),
                _tempdir: tempdir,
            };
            fixture
                .begin(RecoveryPrompt::text("finish the current task"))
                .unwrap();
            fixture
        }

        fn run_effects(&mut self) {
            for effect in self.recovery.take_effects() {
                match effect {
                    Effect::Status(status) => self.statuses.push(status),
                    Effect::Failed {
                        message,
                        kind,
                        declined,
                    } => self.failed.push((message, kind, declined)),
                    Effect::Arm {
                        generation,
                        delay_ms,
                    } => {
                        self.waits.push(delay_ms);
                        self.pending =
                            Some((self.now.load(Ordering::SeqCst) + delay_ms, generation));
                    }
                    Effect::Disarm => self.pending = None,
                }
            }
        }

        fn begin(&mut self, prompt: RecoveryPrompt) -> Result<RecoveryPrompt, String> {
            let begun = self.recovery.begin(&self.budget, prompt);
            self.run_effects();
            begun
        }

        fn observe(&mut self, event: Value) {
            self.recovery.observe(&mut self.budget, &event);
            self.run_effects();
        }

        /// `recovery.observe(event); recovery.result(event)`
        fn finish(&mut self, event: Value) -> bool {
            self.observe(event.clone());
            self.result(event)
        }

        fn result(&mut self, event: Value) -> bool {
            let held = self.recovery.result(&self.budget, &event, self.valid);
            self.run_effects();
            held
        }

        fn fire_due(&mut self) {
            let Some((due, generation)) = self.pending else {
                return;
            };
            if due > self.now.load(Ordering::SeqCst) {
                return;
            }
            self.pending = None;
            let dispatch = self.recovery.fire(generation, self.valid);
            self.run_effects();
            if let Some(dispatch) = dispatch {
                self.seqs.push(dispatch.seq);
                self.sent.push(dispatch.prompt);
                if let Some((message, declined)) = self.reject_next.take() {
                    self.recovery
                        .send_failed(dispatch.generation, &message, declined);
                    self.run_effects();
                }
            }
        }

        /// The CLI exits: `exit_before_read`, and the effects it asked for.
        fn exit(&mut self) -> bool {
            let rescheduled = self.recovery.exit_before_read(self.valid);
            self.run_effects();
            rescheduled
        }

        /// `vi.advanceTimersByTimeAsync(ms)`
        fn advance(&mut self, ms: i64) {
            let target = self.now.load(Ordering::SeqCst) + ms;
            if let Some((due, _)) = self.pending {
                if due <= target {
                    self.now
                        .store(due.max(self.now.load(Ordering::SeqCst)), Ordering::SeqCst);
                    self.fire_due();
                }
            }
            self.now.store(target, Ordering::SeqCst);
        }

        /// `vi.runAllTimersAsync()`
        fn run_all(&mut self) {
            while let Some((due, _)) = self.pending {
                self.now
                    .store(due.max(self.now.load(Ordering::SeqCst)), Ordering::SeqCst);
                self.fire_due();
            }
        }

        fn last_status(&self) -> &RecoveryStatus {
            self.statuses.last().unwrap()
        }

        fn last_sent(&self) -> &str {
            &self.sent.last().unwrap().content
        }

        fn learn_window(&mut self, window: i64, max_output: Option<i64>) {
            let mut usage = json!({ "contextWindow": window });
            if let Some(max_output) = max_output {
                usage["maxOutputTokens"] = max_output.into();
            }
            self.budget
                .observe(&json!({ "type": "result", "modelUsage": { "custom": usage } }));
        }

        fn used_tokens(&mut self, tokens: i64) {
            self.budget.observe(
                &json!({ "type": "assistant", "message": { "usage": { "input_tokens": tokens } } }),
            );
        }
    }

    #[test]
    fn waits_for_a_terminal_result_then_resumes_compacts_on_repeat_failure_and_continues_only_after_the_compact_boundary(
    ) {
        let mut f = Fixture::new();
        f.observe(api(CONTEXT_ERROR));
        f.advance(10_000);
        assert!(f.sent.is_empty());
        assert!(f.finish(result_event(true)));
        f.advance(2_000);
        assert_eq!(f.last_sent(), "continue");
        f.observe(api(CONTEXT_ERROR));
        assert!(f.finish(result_event(true)));
        f.advance(4_000);
        assert_eq!(f.last_sent(), "/compact");
        f.observe(compact_boundary());
        assert_eq!(f.sent.len(), 2);
        assert!(f.result(result_event(false)));
        f.advance(0);
        assert_eq!(f.last_sent(), "continue");
        assert!(!f.finish(result_event(false)));
        f.run_all();
        assert_eq!(f.sent.len(), 3);
    }

    #[test]
    fn stops_after_a_failed_compact_or_after_a_failed_post_compact_continue_without_looping() {
        for compact_success in [false, true] {
            let mut f = Fixture::new();
            for _ in 0..2 {
                f.observe(api(CONTEXT_ERROR));
                f.finish(result_event(true));
                f.run_all();
            }
            if compact_success {
                f.observe(compact_boundary());
                f.finish(result_event(false));
                f.run_all();
            }
            f.observe(api(CONTEXT_ERROR));
            assert!(!f.finish(result_event(true)));
            f.run_all();
            assert_eq!(f.sent.len(), if compact_success { 3 } else { 2 });
            assert_eq!(f.failed.len(), 1);
            // No kind (nothing temporary was retried) and no cause (no send was rejected).
            assert_eq!((f.failed[0].1, f.failed[0].2), (None, false));
        }
    }

    #[test]
    fn stops_when_an_automatic_send_is_rejected_and_hands_failed_what_the_send_threw() {
        let mut f = Fixture::new();
        let rejection = "Claude could not accept the automatic recovery message.";
        f.reject_next = Some((rejection.into(), false));
        f.observe(api("API Error:500 internal server error"));
        assert!(f.finish(result_event(true)));
        f.advance(5_000);
        assert_eq!(f.sent.len(), 1);
        assert_eq!(f.failed, [(rejection.to_owned(), None, false)]);
        assert_eq!(
            *f.last_status(),
            RecoveryStatus::new(RecoveryPhase::Failed, 1)
        );
        assert!(!f.recovery.waiting());
        f.run_all();
        assert_eq!(f.sent.len(), 1);
    }

    #[test]
    fn a_start_the_driver_declined_is_failed_without_a_message_of_its_own() {
        let mut f = Fixture::new();
        f.reject_next = Some(("Claude was not started for this session.".into(), true));
        f.observe(api("API Error:500 internal server error"));
        assert!(f.finish(result_event(true)));
        f.advance(5_000);
        assert_eq!(f.failed.len(), 1);
        assert!(f.failed[0].2, "the failure says the start was declined");
    }

    #[test]
    fn retries_a_dropped_connection_with_growing_delays_and_the_continuation_prompt_then_stops_with_its_kind(
    ) {
        let mut f = Fixture::new();
        let socket = || {
            let mut event = api("API Error: The socket connection was closed unexpectedly. For more information, pass `verbose: true` in the second argument to fetch()");
            event["error"] = "unknown".into();
            event
        };
        let mut delays = Vec::new();
        for attempt in 1..=8_u32 {
            f.observe(socket());
            assert!(f.finish(result_event(true)));
            let status = f.last_status().clone();
            assert_eq!(
                (
                    status.phase,
                    status.kind,
                    status.attempt,
                    status.max_attempts
                ),
                (
                    RecoveryPhase::Waiting,
                    Some(ApiFailureKind::Network),
                    attempt,
                    Some(8)
                )
            );
            let wait = status.retry_at.unwrap() - f.now.load(Ordering::SeqCst);
            delays.push(wait);
            f.advance(wait);
            assert_eq!(f.sent.len(), attempt as usize);
            assert_eq!(f.last_sent(), AUTO_CONTINUE_PROMPT);
            let status = f.last_status();
            assert_eq!(
                (status.phase, status.kind, status.attempt),
                (
                    RecoveryPhase::Continuing,
                    Some(ApiFailureKind::Network),
                    attempt
                )
            );
        }
        assert_eq!(
            delays,
            [2000, 4000, 8000, 16000, 30000, 30000, 30000, 30000]
        );
        f.observe(socket());
        assert!(!f.finish(result_event(true)));
        assert_eq!(f.failed.len(), 1);
        assert_eq!(f.failed[0].1, Some(ApiFailureKind::Network));
        let status = f.last_status();
        assert_eq!(
            (status.phase, status.kind),
            (RecoveryPhase::Failed, Some(ApiFailureKind::Network))
        );
        f.run_all();
        assert_eq!(f.sent.len(), 8);
    }

    #[test]
    fn ends_recovery_when_the_continuation_succeeds_and_never_compacts_for_a_temporary_failure() {
        let mut f = Fixture::new();
        let mut dropped =
            api("API Error: Connection closed mid-response. The response above may be incomplete.");
        dropped["error"] = "server_error".into();
        f.observe(dropped);
        assert!(f.finish(result_event(true)));
        f.advance(2_000);
        f.observe(api("API Error:503 service unavailable"));
        assert!(f.finish(result_event(true)));
        f.advance(5_000);
        assert_eq!(
            f.sent
                .iter()
                .map(|p| p.content.as_str())
                .collect::<Vec<_>>(),
            [AUTO_CONTINUE_PROMPT, AUTO_CONTINUE_PROMPT]
        );
        f.observe(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "done" }] } }));
        assert!(!f.finish(result_event(false)));
        assert_eq!(f.last_status().phase, RecoveryPhase::Idle);
        assert!(f.failed.is_empty());
        f.run_all();
        assert_eq!(f.sent.len(), 2);
    }

    #[test]
    fn bounds_server_errors_and_rate_limits_separately_with_provider_sized_delays() {
        fn fail(f: &mut Fixture, event: Value) -> bool {
            f.observe(event);
            let before = f.now.load(Ordering::SeqCst);
            let held = f.result(result_event(true));
            if held {
                let retry_at = f.last_status().retry_at.unwrap();
                f.advance(retry_at - before);
            }
            held
        }
        let mut f = Fixture::new();
        for _ in 0..ApiFailureKind::Server.max_attempts().unwrap() {
            assert!(fail(&mut f, api("API Error:500 internal server error")));
        }
        assert_eq!(f.waits, [5000, 10000, 20000, 40000, 60000, 60000]);
        // A different temporary kind keeps its own budget.
        assert!(fail(&mut f, api("API Error:429 too many requests")));
        assert_eq!(*f.waits.last().unwrap(), 60000);
        assert!(!fail(&mut f, api("API Error:500 internal server error")));
        assert_eq!(f.failed[0].1, Some(ApiFailureKind::Server));
    }

    #[test]
    fn compacts_a_reply_cut_off_by_the_output_limit_at_once_then_resumes_it_in_smaller_steps() {
        let mut f = Fixture::new();
        f.observe(cut_off());
        assert!(f.result(result_event(true)));
        let status = f.last_status().clone();
        assert_eq!(
            (
                status.phase,
                status.kind,
                status.attempt,
                status.max_attempts
            ),
            (
                RecoveryPhase::Waiting,
                Some(ApiFailureKind::Output),
                1,
                Some(MAX_OUTPUT_ATTEMPTS)
            )
        );
        f.advance(0);
        assert_eq!(f.last_sent(), "/compact");
        let status = f.last_status();
        assert_eq!(
            (status.phase, status.kind, status.attempt),
            (RecoveryPhase::Compacting, Some(ApiFailureKind::Output), 1)
        );
        f.observe(compact_boundary());
        assert!(f.result(result_event(false)));
        f.advance(0);
        assert_eq!(f.last_sent(), OUTPUT_CONTINUE_PROMPT);
        assert!(!f.result(result_event(false)));
        f.run_all();
        assert_eq!(f.sent.len(), 2);
        assert!(f.failed.is_empty());
    }

    #[test]
    fn resumes_later_output_limit_failures_without_compacting_again_then_stops_with_its_kind() {
        let mut f = Fixture::new();
        f.observe(cut_off());
        f.result(result_event(true));
        f.run_all();
        f.observe(compact_boundary());
        f.result(result_event(false));
        f.run_all();
        for attempt in 2..=MAX_OUTPUT_ATTEMPTS {
            f.observe(cut_off());
            assert!(f.result(result_event(true)));
            let status = f.last_status();
            assert_eq!(
                (status.phase, status.kind, status.attempt),
                (
                    RecoveryPhase::Waiting,
                    Some(ApiFailureKind::Output),
                    attempt
                )
            );
            f.run_all();
        }
        let sent: Vec<&str> = f.sent.iter().map(|p| p.content.as_str()).collect();
        let mut expected = vec!["/compact"];
        expected.extend(std::iter::repeat_n(
            OUTPUT_CONTINUE_PROMPT,
            MAX_OUTPUT_ATTEMPTS as usize,
        ));
        assert_eq!(sent, expected);
        f.observe(cut_off());
        assert!(!f.result(result_event(true)));
        assert_eq!(f.failed.len(), 1);
        assert_eq!(f.failed[0].1, Some(ApiFailureKind::Output));
        let status = f.last_status();
        assert_eq!(
            (status.phase, status.kind),
            (RecoveryPhase::Failed, Some(ApiFailureKind::Output))
        );
        f.run_all();
        assert_eq!(f.sent.len(), MAX_OUTPUT_ATTEMPTS as usize + 1);
    }

    // --- a prompt that went to a CLI that was already leaving ----------------------------------

    /// A fixture whose output-limit retry (the `/compact` of its first attempt, after a wait of
    /// 0 ms) has been dispatched and not yet answered by the CLI.
    fn dispatched_with_no_wait() -> Fixture {
        let mut f = Fixture::new();
        f.observe(cut_off());
        assert!(f.result(result_event(true)));
        assert_eq!(f.waits, [0], "an output-limit failure waits for nothing");
        f.advance(0);
        assert_eq!(f.last_sent(), "/compact");
        assert!(f.recovery.dispatch_current(f.seqs[0]));
        f
    }

    #[test]
    fn a_cli_that_exits_before_reading_the_retry_gets_the_same_prompt_again_at_once() {
        let mut f = dispatched_with_no_wait();
        let first = f.seqs[0];
        assert!(f.exit(), "the exit leaves the turn still recovering");
        assert!(f.recovery.waiting(), "a retry is waiting for its timer");
        // The same attempt, shown as waiting again, due now.
        let status = f.last_status().clone();
        assert_eq!(
            (
                status.phase,
                status.kind,
                status.attempt,
                status.max_attempts
            ),
            (
                RecoveryPhase::Waiting,
                Some(ApiFailureKind::Output),
                1,
                Some(MAX_OUTPUT_ATTEMPTS)
            )
        );
        assert_eq!(status.retry_at, Some(f.now.load(Ordering::SeqCst)));
        assert_eq!(f.waits, [0, 0]);
        assert!(
            !f.recovery.dispatch_current(first),
            "the dispatch that went to the dead CLI is out of date"
        );
        // The timer fires: the same prompt, once more, as a newer dispatch.
        f.advance(0);
        assert_eq!(f.sent.len(), 2);
        assert_eq!(f.sent[0], f.sent[1]);
        assert!(f.seqs[1] > first);
        assert!(f.recovery.dispatch_current(f.seqs[1]));
        assert_eq!(f.last_status().phase, RecoveryPhase::Compacting);
        // The CLI started again reads it and goes on: nothing is sent a third time.
        f.observe(compact_boundary());
        assert!(!f.exit());
        assert!(f.result(result_event(false)));
        f.run_all();
        assert_eq!(f.last_sent(), OUTPUT_CONTINUE_PROMPT);
        assert_eq!(f.sent.len(), 3);
        assert!(f.failed.is_empty());
    }

    #[test]
    fn a_cli_that_began_on_a_turn_before_exiting_has_read_the_prompt() {
        // What the CLI says once it works on a turn, or has ended one.
        let read = [
            json!({ "type": "assistant", "message": { "content": [] } }),
            json!({ "type": "stream_event", "event": { "type": "message_start" } }),
            json!({ "type": "user", "message": { "content": [] } }),
            json!({ "type": "result", "is_error": false }),
            json!({ "type": "system", "subtype": "compact_boundary" }),
            json!({ "type": "system", "subtype": "api_retry" }),
        ];
        for event in read {
            let mut f = dispatched_with_no_wait();
            f.observe(event.clone());
            assert!(!f.exit(), "{event}");
            assert!(!f.recovery.waiting(), "{event}");
        }
        // What it says around a turn, or when it starts, says nothing about the prompt.
        let not_read = [
            json!({ "type": "system", "subtype": "init", "session_id": "s" }),
            json!({ "type": "system", "subtype": "session_state_changed", "state": "idle" }),
            json!({ "type": "system", "subtype": "turn_duration" }),
            json!({ "type": "system", "subtype": "status" }),
            json!({ "type": "control_response", "response": { "subtype": "success" } }),
            json!({ "type": "rate_limit_event" }),
            // A sub-agent speaks for itself, whenever it likes: it says nothing about the prompt.
            json!({ "type": "assistant", "parent_tool_use_id": "toolu_1", "message": { "content": [] } }),
            json!({ "type": "user", "parentToolUseID": "toolu_1", "message": { "content": [] } }),
            json!({ "type": "stream_event", "parent_tool_use_id": "toolu_1",
                "event": { "type": "message_start" } }),
        ];
        for event in not_read {
            let mut f = dispatched_with_no_wait();
            f.observe(event.clone());
            assert!(f.exit(), "{event}");
            assert!(f.recovery.waiting(), "{event}");
        }
    }

    // A background sub-agent can speak after the turn that started it, so its output can land
    // between the dispatch of a retry and the read of it. If that cleared the flight, the CLI's exit
    // that followed would be an ordinary one and end the turn with an error instead of resending
    // the retry (the validator's test 9, INFO-4 of R7f).
    #[test]
    fn a_sub_agent_event_between_the_dispatch_and_the_exit_does_not_stop_the_resend() {
        let mut f = dispatched_with_no_wait();
        f.observe(
            json!({ "type": "assistant", "parent_tool_use_id": "toolu_bg",
            "message": { "content": [{ "type": "text", "text": "background agent" }] } }),
        );
        assert!(
            f.exit(),
            "the retry was not read: it goes to a CLI started again"
        );
        f.advance(0);
        assert_eq!(f.sent.len(), 2);
        assert_eq!(f.sent[0], f.sent[1]);
        // The main thread's own output does clear it, as before.
        f.observe(compact_boundary());
        assert!(!f.exit());
    }

    // The chat is told about a retry once per armed prompt. The sender asks after the dispatch check;
    // a resend is the same prompt, so it is not shown again (LOW-1 of R7f: the chat showed
    // `/compact` twice when the CLI took it and left).
    #[test]
    fn a_prompt_is_shown_in_the_chat_once_however_often_it_is_sent() {
        let mut f = dispatched_with_no_wait();
        assert!(
            f.recovery.claim_echo(f.seqs[0]),
            "the first dispatch shows the prompt"
        );
        for resend in 1..=MAX_UNREAD_RESENDS as usize {
            assert!(f.exit(), "resend {resend}");
            f.advance(0);
            let seq = f.seqs[resend];
            assert!(f.recovery.dispatch_current(seq));
            assert!(
                !f.recovery.claim_echo(seq),
                "the resend {resend} of the same prompt shows nothing"
            );
        }
        // The next prompt of the cycle is another one, and is shown.
        let mut f = dispatched_with_no_wait();
        assert!(f.recovery.claim_echo(f.seqs[0]));
        f.observe(compact_boundary());
        assert!(f.result(result_event(false)));
        f.run_all();
        assert_eq!(f.last_sent(), OUTPUT_CONTINUE_PROMPT);
        assert!(f.recovery.claim_echo(*f.seqs.last().unwrap()));
    }

    #[test]
    fn a_dispatch_the_exit_overtook_shows_nothing_and_the_one_that_writes_shows_the_prompt() {
        let mut f = dispatched_with_no_wait();
        assert!(f.exit());
        f.advance(0);
        assert!(!f.recovery.dispatch_current(f.seqs[0]));
        assert!(f.recovery.dispatch_current(f.seqs[1]));
        assert!(
            f.recovery.claim_echo(f.seqs[1]),
            "nobody showed it before, so the one that writes does"
        );
    }

    #[test]
    fn a_write_that_failed_after_the_prompt_was_shown_does_not_show_it_again_when_it_is_sent_again()
    {
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        assert!(f.recovery.claim_echo(seq));
        assert_eq!(f.recovery.dispatch_lost(seq, true), Lost::Rearmed);
        f.run_effects();
        f.advance(0);
        assert!(!f.recovery.claim_echo(f.seqs[1]));
    }

    #[test]
    fn nothing_is_sent_again_for_a_turn_that_ended_or_was_stopped() {
        // The turn ended: its result came.
        let mut f = dispatched_with_no_wait();
        f.result(result_event(false));
        assert!(!f.exit());
        // Stop: the cycle was cancelled, and a dispatch of it is out of date.
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        f.recovery.cancel();
        f.run_effects();
        assert!(!f.recovery.dispatch_current(seq));
        assert!(!f.exit());
        assert!(!f.recovery.waiting());
        // The session went away (or the app is closing): the exit is an ordinary one.
        let mut f = dispatched_with_no_wait();
        f.valid = false;
        assert!(!f.exit());
        assert!(!f.recovery.waiting());
        f.valid = true;
        assert!(
            !f.exit(),
            "the prompt in flight was dropped with the answer"
        );
        // No prompt was dispatched at all.
        let mut f = Fixture::new();
        assert!(!f.exit());
    }

    #[test]
    fn a_cli_that_keeps_exiting_before_it_reads_the_prompt_ends_the_cycle_after_a_bounded_number_of_resends(
    ) {
        let mut f = dispatched_with_no_wait();
        for resend in 1..=MAX_UNREAD_RESENDS {
            assert!(f.exit(), "resend {resend}");
            f.advance(0);
            assert_eq!(f.sent.len(), 1 + resend as usize);
        }
        // The exit after the last resend is an ordinary one, which the caller reports. The cycle is
        // over, with its failure message and a `failed` status: a clean exit (code 0) reports
        // nothing, and would otherwise leave the last status ("compacting") for ever.
        assert!(!f.exit());
        assert!(!f.recovery.waiting());
        assert_eq!(f.failed.len(), 1);
        assert!(
            f.failed[0].0.starts_with("Automatic recovery stopped"),
            "{:?}",
            f.failed
        );
        assert_eq!((f.failed[0].1, f.failed[0].2), (None, false));
        assert_eq!(f.last_status().phase, RecoveryPhase::Failed);
        assert!(!f.recovery.dispatch_current(*f.seqs.last().unwrap()));
        // A new message starts a new cycle with its resends back.
        f.begin(RecoveryPrompt::text("again")).unwrap();
        f.observe(cut_off());
        assert!(f.result(result_event(true)));
        f.advance(0);
        assert!(f.exit());
    }

    // The close handler of the CLI looks at its exit once. A second look, after the 0 ms timer of the
    // resend fired, would find a retry in flight and no retry waiting, and end the cycle that had
    // just been sent again (`recovery_observe_exit` is that look). This is why `finish_close` does
    // not ask again once the first look found the turn still recovering.
    #[test]
    fn a_second_look_at_an_exit_after_the_resend_fired_would_end_the_cycle() {
        let mut f = dispatched_with_no_wait();
        assert!(f.exit(), "the first look: the prompt is scheduled again");
        f.advance(0);
        let seq = *f.seqs.last().unwrap();
        assert!(
            f.recovery.dispatch_current(seq),
            "the resend was dispatched"
        );
        // The second look: the error of the exit, then the turn's end.
        f.observe(json!({ "type": "error", "error": "Claude CLI exited with code 1" }));
        assert!(!f.result(result_event(true)));
        assert!(
            !f.recovery.dispatch_current(seq),
            "the cycle is over and the resend would not be written"
        );
    }

    #[test]
    fn a_dispatch_that_could_not_be_written_is_scheduled_again_by_whichever_side_sees_it_first() {
        // The write fails first: it schedules the prompt again, and the exit then finds a retry
        // waiting and has nothing to do.
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        assert_eq!(f.recovery.dispatch_lost(seq, true), Lost::Rearmed);
        f.run_effects();
        assert!(f.recovery.waiting());
        assert_eq!(f.waits, [0, 0]);
        assert!(!f.exit(), "the retry is already waiting");
        assert!(f.recovery.waiting());
        f.advance(0);
        assert_eq!(f.sent.len(), 2);

        // The exit is handled first: the failed write finds that it was dealt with.
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        assert!(f.exit());
        assert_eq!(f.recovery.dispatch_lost(seq, true), Lost::Superseded);
        f.run_effects();
        assert_eq!(f.waits, [0, 0], "scheduled once, not twice");
        f.advance(0);
        assert_eq!(f.sent.len(), 2, "and sent once");

        // A cycle that was stopped has nothing to resend.
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        f.recovery.cancel();
        assert_eq!(f.recovery.dispatch_lost(seq, true), Lost::Superseded);

        // The session is gone, or the resends are used up: the send's own failure stands.
        let mut f = dispatched_with_no_wait();
        let seq = f.seqs[0];
        assert_eq!(f.recovery.dispatch_lost(seq, false), Lost::GiveUp);
        let mut f = dispatched_with_no_wait();
        for _ in 0..MAX_UNREAD_RESENDS {
            assert!(f.exit());
            f.advance(0);
        }
        let seq = *f.seqs.last().unwrap();
        assert_eq!(f.recovery.dispatch_lost(seq, true), Lost::GiveUp);
        assert!(!f.recovery.waiting());
    }

    fn long_prompt() -> RecoveryPrompt {
        RecoveryPrompt {
            content: "a".repeat(1100),
            echo: None,
            attachments: Some(vec![json!({ "type": "image", "fileName": "a.png",
                "mimeType": "image/png", "base64": "AAAA" })]),
        }
    }

    #[test]
    fn retries_a_compaction_interrupted_by_a_dropped_connection_without_losing_the_held_message() {
        let mut f = Fixture::new();
        f.learn_window(126_000, None);
        f.used_tokens(85_000);
        let prompt = long_prompt();
        assert_eq!(
            f.begin(prompt.clone()),
            Ok(RecoveryPrompt::text("/compact"))
        );
        let mut dropped = api("API Error: Connection error.");
        dropped["error"] = "server_error".into();
        f.observe(dropped);
        assert!(f.result(result_event(true)));
        f.advance(2_000);
        assert_eq!(f.last_sent(), "/compact");
        f.observe(compact_boundary());
        assert!(f.result(result_event(false)));
        f.run_all();
        assert_eq!(
            *f.sent.last().unwrap(),
            RecoveryPrompt {
                echo: Some(false),
                ..prompt
            }
        );
    }

    #[test]
    fn does_not_treat_an_unconfirmed_compact_result_as_successful() {
        let mut f = Fixture::new();
        for _ in 0..2 {
            f.observe(api(CONTEXT_ERROR));
            f.finish(result_event(true));
            f.run_all();
        }
        assert!(!f.result(result_event(false)));
        assert_eq!(f.failed.len(), 1);
    }

    #[test]
    fn cancels_backoff_on_stop_and_ignores_events_from_a_detached_session() {
        let mut f = Fixture::new();
        f.observe(api("API Error:500 internal server error"));
        f.finish(result_event(true));
        f.recovery.cancel();
        f.run_effects();
        f.run_all();
        assert!(f.sent.is_empty());
        f.begin(RecoveryPrompt::text("new request")).unwrap();
        f.observe(api(CONTEXT_ERROR));
        f.valid = false;
        assert!(!f.result(result_event(true)));
        assert!(f.pending.is_none(), "no timer is left");
        assert!(!f.recovery.waiting());
    }

    #[test]
    fn a_timer_that_fires_after_the_session_went_away_sends_nothing() {
        let mut f = Fixture::new();
        f.observe(api("API Error:500 internal server error"));
        assert!(f.finish(result_event(true)));
        f.valid = false;
        f.advance(5_000);
        assert!(f.sent.is_empty());
        assert!(!f.recovery.waiting());
    }

    #[test]
    fn a_stale_timer_is_ignored() {
        let mut f = Fixture::new();
        f.observe(api("API Error:500 internal server error"));
        assert!(f.finish(result_event(true)));
        let (_, generation) = f.pending.unwrap();
        f.recovery.cancel();
        f.run_effects();
        // The wake-up of a timer that was cancelled in the meantime.
        assert_eq!(f.recovery.fire(generation, true), None);
        assert!(f.recovery.take_effects().is_empty());
    }

    #[test]
    fn leaves_manual_slash_commands_alone_and_does_not_repeat_errors_already_recovered_by_the_cli()
    {
        let mut f = Fixture::new();
        f.observe(api("API Error:500 internal server error"));
        f.observe(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "done" }] } }));
        assert!(!f.result(result_event(false)));
        f.begin(RecoveryPrompt::text("/compact")).unwrap();
        f.observe(api(CONTEXT_ERROR));
        assert!(!f.result(result_event(true)));
        assert!(f.sent.is_empty());
    }

    #[test]
    fn proactively_compacts_at_the_budget_threshold_and_continues_once() {
        let mut f = Fixture::new();
        f.learn_window(126_000, Some(32_000));
        f.observe(
            json!({ "type": "assistant", "message": { "usage": { "input_tokens": 87000 } } }),
        );
        assert!(f.result(result_event(false)));
        f.run_all();
        assert_eq!(f.last_sent(), "/compact");
        f.observe(compact_boundary());
        f.result(result_event(false));
        f.run_all();
        assert_eq!(f.last_sent(), "continue");
        assert!(!f.result(result_event(false)));
    }

    #[test]
    fn preflights_the_next_message_retaining_its_attachments_and_exact_text_through_compaction() {
        let mut f = Fixture::new();
        f.learn_window(126_000, None);
        f.used_tokens(85_000);
        let prompt = long_prompt();
        assert_eq!(
            f.begin(prompt.clone()),
            Ok(RecoveryPrompt::text("/compact"))
        );
        assert_eq!(
            f.last_status().phase,
            RecoveryPhase::Compacting,
            "the window is told the compaction started"
        );
        f.observe(compact_boundary());
        f.result(result_event(false));
        f.run_all();
        assert_eq!(
            f.sent,
            [RecoveryPrompt {
                echo: Some(false),
                ..prompt
            }]
        );
    }

    #[test]
    fn never_sends_compact_to_a_harness_that_does_not_offer_it() {
        let mut f = Fixture::new();
        f.observe(json!({ "type": "system", "subtype": "init", "harness": "deepseek", "slash_commands": [] }));
        f.learn_window(126_000, Some(32_000));
        f.observe(
            json!({ "type": "assistant", "message": { "usage": { "input_tokens": 87000 } } }),
        );
        assert!(!f.result(result_event(false)));
        assert_eq!(
            f.begin(RecoveryPrompt::text("next")),
            Ok(RecoveryPrompt::text("next"))
        );
        // A context failure is still resumed once; the harness may have compacted meanwhile.
        f.observe(api(CONTEXT_ERROR));
        assert!(f.result(result_event(true)));
        f.run_all();
        assert_eq!(f.last_sent(), "continue");
        f.observe(api(CONTEXT_ERROR));
        assert!(!f.result(result_event(true)));
        f.run_all();
        assert_eq!(f.sent.len(), 1);
        assert!(f.failed[0].0.contains("context is still full"));
    }

    #[test]
    fn a_harness_that_offers_compact_is_compacted_like_claude() {
        let mut f = Fixture::new();
        f.observe(
            json!({ "type": "system", "subtype": "init", "harness": "deepseek",
            "slash_commands": ["compact"] }),
        );
        f.learn_window(126_000, Some(32_000));
        f.observe(
            json!({ "type": "assistant", "message": { "usage": { "input_tokens": 87000 } } }),
        );
        assert!(f.result(result_event(false)));
        f.run_all();
        assert_eq!(f.last_sent(), "/compact");
    }

    #[test]
    fn a_message_larger_than_the_whole_window_is_refused_and_ends_the_cycle() {
        let mut f = Fixture::new();
        f.learn_window(10_000, None);
        let refusal = f.begin(RecoveryPrompt::text("x".repeat(20_000)));
        assert!(refusal.unwrap_err().starts_with("This message may exceed"));
        assert!(
            !f.recovery.can_steer(),
            "no cycle is active after a refusal"
        );
    }

    #[test]
    fn can_steer_only_in_a_plain_turn() {
        let mut f = Fixture::new();
        assert!(f.recovery.can_steer());
        f.observe(api("API Error:500 internal server error"));
        assert!(!f.recovery.can_steer(), "a failure is pending");
        assert!(f.finish(result_event(true)));
        assert!(!f.recovery.can_steer(), "a retry is waiting");
        f.recovery.cancel();
        f.begin(RecoveryPrompt::text("/model")).unwrap();
        assert!(!f.recovery.can_steer(), "a slash command");
    }

    #[test]
    fn the_status_payload_is_what_the_window_reads() {
        let mut waiting = RecoveryStatus::new(RecoveryPhase::Waiting, 2);
        waiting.kind = Some(ApiFailureKind::Network);
        waiting.max_attempts = Some(8);
        waiting.retry_at = Some(1_234);
        assert_eq!(
            Value::Object(waiting.to_payload()),
            json!({ "phase": "waiting", "kind": "network", "attempt": 2,
                "maxAttempts": 8, "retryAt": 1234 })
        );
        assert_eq!(
            Value::Object(RecoveryStatus::new(RecoveryPhase::Idle, 0).to_payload()),
            json!({ "phase": "idle", "attempt": 0 })
        );
    }
}
