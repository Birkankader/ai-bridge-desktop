//! Keeps a native turn going through provider failures that time can fix, with the kinds and delays of
//! the CLI path (`crate::recovery`) and no limit on the attempts: a user may leave a turn running for
//! days, so only Stop ends the wait.
//!
//! The provider's own retries cover a request that never started. What is left for here is a failure
//! those retries gave up on, and a stream that broke off. A failed attempt ran no tool, because a
//! tool call only runs from a complete message, so the same request is simply sent again. Its partial
//! text is discarded: the journal keeps it, the provider view never had it, and the window drops it.
//! The one exception is screen steps that ran while the reply was being written (`early_steps`): they
//! go into the history first, and the next request is built again with them.
//!
//! The attempts count consecutive failures, for the delay: a completed response shows the provider is
//! back.
//!
//! A reply that came back broken is not an outage: time may not fix it and each try may be paid for. It
//! goes again a limited number of times in a row, and only then ends the turn, with the chat intact.
//!
//! A console run started with `--max-wait` does not sit out a provider that asks for a longer wait than
//! that (a 429's `Retry-After`): the turn ends with the provider's words, so a process another program
//! runs, such as a reviewer of a pull request, gives the gateway back instead of holding it.
use super::{goal, lock, provider, store, NativeRuntime, Run};
use crate::protocol::MessageType;
use crate::recovery::{
    transient_retry_delay, ApiFailure, ApiFailureKind, RecoveryPhase, RecoveryStatus,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{atomic::Ordering, Mutex};
use std::time::Duration;

/// Broken replies in a row before the turn gives up on them.
const MAX_DEVIATIONS: u32 = 10;
/// Replies in a row that broke off while they arrived before the model is told so. A gateway may cut
/// every long reply or long tool call at the same place, and the same request then never gets through.
const CUTS_BEFORE_NOTE: u32 = 3;

/// What a provider error is, when asking again can help. A refusal is not: the same request would be
/// refused however long it waited.
fn classify(error: &str) -> Option<ApiFailure> {
    if !provider::outage(error) && !provider::deviation(error) {
        return None;
    }
    let status = provider::http_status(error);
    let asked = provider::retry_after(error);
    let kind = if asked.is_some() || status == Some(429) {
        ApiFailureKind::Rate
    } else if (status.is_some() && status != Some(408))
        || error.starts_with("Provider is overloaded")
        || error.starts_with("Provider reported an error")
    {
        ApiFailureKind::Server
    } else {
        ApiFailureKind::Network
    };
    Some(ApiFailure {
        kind,
        retry_ms: i64::try_from(asked.unwrap_or(0).saturating_mul(1000)).unwrap_or(i64::MAX),
        text: error.to_owned(),
    })
}

/// The next attempt after a failure.
pub(crate) struct Retry {
    kind: ApiFailureKind,
    attempt: u32,
    delay: Duration,
}
impl Retry {
    /// `rate`, `server` or `network`.
    pub(crate) fn kind(&self) -> &'static str {
        self.kind.as_str()
    }
    /// The how-manieth failure of this kind in a row.
    pub(crate) fn attempt(&self) -> u32 {
        self.attempt
    }
    /// How long to wait before asking again.
    pub(crate) fn delay(&self) -> Duration {
        self.delay
    }
}
pub(super) enum Next {
    /// Waiting cannot help; the error ends the turn as it always did.
    Refused,
    Retry(Retry),
}

/// When a failed provider request is asked again, for every request that has to go on through
/// failures time can fix: a chat's turn ([`TurnRecovery`]) and a pull request's review of its diff.
/// An outage (a 429, a gateway that is down) is waited out with no limit on the tries, a broken reply
/// goes again [`MAX_DEVIATIONS`] times in a row, and a refusal is not asked again. The tries count
/// failures in a row, by kind, for the delay; [`Patience::completed`] starts them over.
#[derive(Default)]
pub(crate) struct Patience {
    attempts: HashMap<ApiFailureKind, u32>,
    deviations: u32,
}
impl Patience {
    /// The wait before asking again after `error`, or `None` when asking again cannot help.
    pub(crate) fn next(&mut self, error: &str) -> Option<Retry> {
        let failure = classify(error)?;
        if provider::deviation(error) {
            self.deviations = self.deviations.saturating_add(1);
            if self.deviations > MAX_DEVIATIONS {
                return None;
            }
        }
        let attempt = self.attempts.entry(failure.kind).or_insert(0);
        *attempt = attempt.saturating_add(1);
        let attempt = *attempt;
        let delay = if cfg!(test) {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(transient_retry_delay(&failure, attempt).max(0) as u64)
        };
        Some(Retry {
            kind: failure.kind,
            attempt,
            delay,
        })
    }
    /// A complete response arrived: the provider is back, so the failures in a row start over.
    pub(crate) fn completed(&mut self) {
        self.attempts.clear();
        self.deviations = 0;
    }
}

/// Whether the provider asked for a longer wait than a console run's `--max-wait` sits out.
fn waits_too_long(max_wait: Option<Duration>, error: &str) -> bool {
    max_wait
        .zip(provider::retry_after(error))
        .is_some_and(|(max, asked)| Duration::from_secs(asked) > max)
}

/// One turn's recovery state. Dropping it, however the turn ended, takes the status off the window.
pub(super) struct TurnRecovery<'a> {
    runtime: &'a NativeRuntime,
    session: &'a str,
    patience: Patience,
    /// A console run's `--max-wait`: a longer wait the provider asks for ends the turn.
    max_wait: Option<Duration>,
    cuts: u32,
    output: u32,
    filtered: u32,
    shown: bool,
}
impl<'a> TurnRecovery<'a> {
    pub(super) fn new(runtime: &'a NativeRuntime, session: &'a str) -> Self {
        Self {
            runtime,
            session,
            patience: Patience::default(),
            max_wait: runtime
                .headless_policy()
                .and_then(|policy| policy.max_wait)
                .map(Duration::from_secs),
            cuts: 0,
            output: 0,
            filtered: 0,
            shown: false,
        }
    }
    pub(super) fn next(&mut self, error: &str) -> Next {
        if classify(error).is_none() || waits_too_long(self.max_wait, error) {
            return Next::Refused;
        }
        self.cuts = if provider::stream_broke(error) {
            self.cuts.saturating_add(1)
        } else {
            0
        };
        match self.patience.next(error) {
            Some(retry) => Next::Retry(retry),
            None => Next::Refused,
        }
    }
    /// A complete response arrived: the provider is back, so the temporary failures start over.
    pub(super) fn completed(&mut self) {
        self.patience.completed();
        self.cuts = 0;
        self.clear_status();
    }
    /// The reply has just broken off for the third time in a row: once in a run of breaks, so a
    /// gateway that stays down for days adds one note to the chat and not one for every wait.
    pub(super) fn cut_again(&self) -> bool {
        self.cuts == CUTS_BEFORE_NOTE
    }
    /// A reply that was not cut off: the output-limit attempts start over.
    pub(super) fn output_completed(&mut self) {
        self.output = 0;
    }
    /// The next output-limit attempt.
    pub(super) fn output_attempt(&mut self) -> u32 {
        self.output = self.output.saturating_add(1);
        self.output
    }
    /// The next attempt after the provider's own filter stopped a reply.
    pub(super) fn filtered_attempt(&mut self) -> u32 {
        self.filtered = self.filtered.saturating_add(1);
        self.filtered
    }
    /// A reply the filter let through.
    pub(super) fn filter_passed(&mut self) {
        self.filtered = 0;
    }
    fn clear_status(&mut self) {
        if std::mem::take(&mut self.shown) {
            self.broadcast_idle();
        }
    }
    fn broadcast_idle(&self) {
        let mut payload = serde_json::Map::new();
        payload.insert("phase".into(), RecoveryPhase::Idle.as_str().into());
        self.runtime.sessions.broadcast_to_session(
            self.session,
            MessageType::API_RECOVERY_STATUS,
            payload,
            None,
        );
    }
    fn status(&mut self, phase: RecoveryPhase, retry: &Retry, retry_at: Option<i64>) {
        self.shown = true;
        let status = RecoveryStatus {
            phase,
            attempt: retry.attempt,
            retry_at,
            kind: Some(retry.kind),
            max_attempts: None,
        };
        self.runtime.sessions.broadcast_to_session(
            self.session,
            MessageType::API_RECOVERY_STATUS,
            status.to_payload(),
            None,
        );
    }
    /// Records and shows the wait, then sleeps it. Stop ends the wait, and so does a change to the
    /// turn's MCP authority, exactly as during a provider request. A steer ends the wait too: the
    /// next attempt gives way to it at once.
    pub(super) async fn wait(
        &mut self,
        retry: &Retry,
        error: &str,
        message_id: Option<&str>,
        purpose: &str,
        run: &Run,
    ) -> Result<(), String> {
        let retry_at = crate::time::now_millis() + retry.delay.as_millis() as i64;
        // A wait may repeat for days: the log names the first tries and then every doubling. The
        // error holds no address and no key, only the provider's own words with the key taken out.
        if retry.attempt <= 3 || retry.attempt.is_power_of_two() {
            tracing::warn!(
                session = self.session,
                purpose,
                kind = retry.kind.as_str(),
                attempt = retry.attempt,
                delay_ms = retry.delay.as_millis() as u64,
                error,
                "a provider request failed; the turn waits and asks again"
            );
        }
        self.runtime.emit(
            &run.journal,
            &run.id,
            json!({"type":"provider_recovery","phase":"waiting","purpose":purpose,"messageId":message_id,"kind":retry.kind.as_str(),"attempt":retry.attempt,"delaySeconds":(retry.delay.as_millis() as u64).div_ceil(1000),"retryAt":retry_at,"message":error,"cause":provider::connection_cause(error)}),
            None,
        )?;
        self.status(RecoveryPhase::Waiting, retry, Some(retry_at));
        let simulation = self.runtime.config.simulation();
        let pause = async {
            match &simulation {
                Some(simulation) => simulation.wait(retry.delay).await,
                None => tokio::time::sleep(retry.delay).await,
            }
        };
        tokio::select! {
            _ = pause => {}
            _ = run.given_way() => {}
            // An MCP server that changes during the wait is closed at the next step, not the turn.
            _ = provider::cancelled(&run.cancel) => return Err("Cancelled".into()),
        }
        if run.cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        self.status(RecoveryPhase::Continuing, retry, None);
        Ok(())
    }
}
impl Drop for TurnRecovery<'_> {
    fn drop(&mut self) {
        self.clear_status();
    }
}

/// A chat with a working goal already waits out an outage, without holding the chat's queue slot and
/// with its own timer, so its turns end on the first outage as they did. A broken reply has no such
/// timer, so it goes again here.
pub(super) fn goal_waits(journal: &Mutex<store::Journal>, run: &Run, error: &str) -> bool {
    provider::outage(error)
        && run.child.is_none()
        && goal::current(&lock(journal).records)
            .filter(goal::Goal::working)
            .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_run_with_max_wait_does_not_sit_out_a_longer_wait() {
        let asked =
            "Provider asked to retry after 1800 seconds; wait before sending another message.";
        let minute = Some(Duration::from_secs(60));
        assert!(waits_too_long(minute, asked));
        // As long as the run allows, a short 429 or an outage with no wait asked: waited out.
        assert!(!waits_too_long(Some(Duration::from_secs(1800)), asked));
        assert!(!waits_too_long(minute, "Provider returned HTTP 429."));
        assert!(!waits_too_long(minute, "Provider returned HTTP 503."));
        // Without --max-wait every wait is sat out, as a chat's turn does.
        assert!(!waits_too_long(None, asked));
    }

    #[test]
    fn provider_errors_map_to_the_cli_failure_kinds() {
        for (error, kind) in [
            (
                "Provider connection failed (URL and credentials redacted).",
                ApiFailureKind::Network,
            ),
            (
                "Provider did not return a response.",
                ApiFailureKind::Network,
            ),
            ("Provider stream was interrupted.", ApiFailureKind::Network),
            (
                "Provider stream ended before a completed message.",
                ApiFailureKind::Network,
            ),
            ("Provider returned HTTP 408.", ApiFailureKind::Network),
            ("Provider returned HTTP 429.", ApiFailureKind::Rate),
            (
                "Provider asked to retry after 120 seconds; wait before sending another message.",
                ApiFailureKind::Rate,
            ),
            ("Provider returned HTTP 503.", ApiFailureKind::Server),
            ("Provider returned HTTP 529.", ApiFailureKind::Server),
            (
                "Provider is overloaded (details retained in raw event).",
                ApiFailureKind::Server,
            ),
            (
                "Provider reported an error (details retained in raw event).",
                ApiFailureKind::Server,
            ),
            ("Provider returned HTTP 402.", ApiFailureKind::Server),
            ("Provider returned HTTP 403.", ApiFailureKind::Server),
            (
                "Provider stopped before a complete assistant/tool message.",
                ApiFailureKind::Network,
            ),
        ] {
            assert_eq!(classify(error).unwrap().kind, kind, "{error}");
        }
        for refused in [
            "Provider returned HTTP 400.",
            "Provider returned HTTP 401.",
            "Provider returned HTTP 404.",
            "Provider returned HTTP 422.",
            "Provider rejected the request because it exceeds the model context window.",
            "Provider refused the request: The model does not exist.",
            "Cancelled",
        ] {
            assert!(classify(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn a_status_is_read_past_the_detail_the_error_now_carries() {
        for (error, kind) in [
            (
                "Provider returned HTTP 429. Your balance is used up.",
                ApiFailureKind::Rate,
            ),
            (
                "Provider returned HTTP 503. upstream connect error",
                ApiFailureKind::Server,
            ),
        ] {
            assert_eq!(classify(error).unwrap().kind, kind, "{error}");
        }
        assert!(classify("Provider returned HTTP 400. The model does not exist.").is_none());
    }

    #[test]
    fn a_requested_wait_is_never_shortened() {
        let failure = classify(
            "Provider asked to retry after 120 seconds; wait before sending another message.",
        )
        .unwrap();
        assert_eq!(failure.retry_ms, 120_000);
        assert_eq!(transient_retry_delay(&failure, 1), 120_000);
    }
}
