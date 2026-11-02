//! Keeps a native turn going through provider failures that time can fix, with the kinds, limits and
//! delays of the CLI path (`crate::recovery`), so the two runtimes cannot drift apart.
//!
//! The provider's own retries cover a request that never started. What is left for here is a failure
//! those retries gave up on, and a stream that broke off. A failed attempt ran no tool, because a
//! tool call only runs from a complete message, so the same request is simply sent again. Its partial
//! text is discarded: the journal keeps it, the provider view never had it, and the window drops it.
//!
//! The attempts count consecutive failures rather than one cycle per user message as on the CLI: a
//! native turn can make hundreds of requests, and a completed response shows the provider is back.
use super::{goal, lock, provider, store, NativeRuntime, Run};
use crate::protocol::MessageType;
use crate::recovery::api_recovery::MAX_TOTAL_TRANSIENT_ATTEMPTS;
use crate::recovery::{
    transient_retry_delay, ApiFailure, ApiFailureKind, RecoveryPhase, RecoveryStatus,
    MAX_OUTPUT_ATTEMPTS,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{atomic::Ordering, Mutex};
use std::time::Duration;

/// What a provider error is, when it is a failure time can fix. A refusal is not: the same request
/// would be refused however long it waited.
fn classify(error: &str) -> Option<ApiFailure> {
    if !provider::outage(error) {
        return None;
    }
    let status = error
        .strip_prefix("Provider returned HTTP ")
        .and_then(|rest| rest.trim_end_matches('.').parse::<u16>().ok());
    let asked = provider::retry_after(error);
    let kind = if asked.is_some() || status == Some(429) {
        ApiFailureKind::Rate
    } else if (status.is_some() && status != Some(408))
        || error.starts_with("Provider is overloaded")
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
pub(super) struct Retry {
    kind: ApiFailureKind,
    attempt: u32,
    max_attempts: u32,
    delay: Duration,
}
pub(super) enum Next {
    /// Waiting cannot help; the error ends the turn as it always did.
    Refused,
    Retry(Retry),
    /// The failure can heal but the attempts ran out.
    Exhausted(ApiFailureKind, u32),
}

/// One turn's recovery state. Dropping it, however the turn ended, takes the status off the window.
pub(super) struct TurnRecovery<'a> {
    runtime: &'a NativeRuntime,
    session: &'a str,
    attempts: HashMap<ApiFailureKind, u32>,
    total: u32,
    output: u32,
    shown: bool,
}
impl<'a> TurnRecovery<'a> {
    pub(super) fn new(runtime: &'a NativeRuntime, session: &'a str) -> Self {
        Self {
            runtime,
            session,
            attempts: HashMap::new(),
            total: 0,
            output: 0,
            shown: false,
        }
    }
    pub(super) fn next(&mut self, error: &str) -> Next {
        let Some(failure) = classify(error) else {
            return Next::Refused;
        };
        let Some(max_attempts) = failure.kind.max_attempts() else {
            return Next::Refused;
        };
        let attempt = self.attempts.entry(failure.kind).or_insert(0);
        *attempt += 1;
        let attempt = *attempt;
        if attempt > max_attempts || self.total >= MAX_TOTAL_TRANSIENT_ATTEMPTS {
            return Next::Exhausted(failure.kind, self.total);
        }
        self.total += 1;
        let delay = if cfg!(test) {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(transient_retry_delay(&failure, attempt).max(0) as u64)
        };
        Next::Retry(Retry {
            kind: failure.kind,
            attempt,
            max_attempts,
            delay,
        })
    }
    /// A complete response arrived: the provider is back, so the temporary failures start over.
    pub(super) fn completed(&mut self) {
        self.attempts.clear();
        self.total = 0;
        self.clear_status();
    }
    /// A reply that was not cut off: the output-limit attempts start over.
    pub(super) fn output_completed(&mut self) {
        self.output = 0;
    }
    /// The next output-limit attempt, while there is one.
    pub(super) fn output_attempt(&mut self) -> Option<u32> {
        (self.output < MAX_OUTPUT_ATTEMPTS).then(|| {
            self.output += 1;
            self.output
        })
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
            max_attempts: Some(retry.max_attempts),
        };
        self.runtime.sessions.broadcast_to_session(
            self.session,
            MessageType::API_RECOVERY_STATUS,
            status.to_payload(),
            None,
        );
    }
    /// Records and shows the wait, then sleeps it. Stop ends the wait, and so does a change to the
    /// turn's MCP authority, exactly as during a provider request.
    pub(super) async fn wait(
        &mut self,
        retry: &Retry,
        error: &str,
        message_id: Option<&str>,
        purpose: &str,
        run: &Run,
        invalidated: impl std::future::Future<Output = ()>,
    ) -> Result<(), String> {
        let retry_at = crate::time::now_millis() + retry.delay.as_millis() as i64;
        self.runtime.emit(
            &run.journal,
            &run.id,
            json!({"type":"provider_recovery","phase":"waiting","purpose":purpose,"messageId":message_id,"kind":retry.kind.as_str(),"attempt":retry.attempt,"maxAttempts":retry.max_attempts,"delaySeconds":(retry.delay.as_millis() as u64).div_ceil(1000),"retryAt":retry_at,"message":error}),
            None,
        )?;
        self.status(RecoveryPhase::Waiting, retry, Some(retry_at));
        tokio::select! {
            _ = tokio::time::sleep(retry.delay) => {}
            _ = provider::cancelled(&run.cancel) => return Err("Cancelled".into()),
            _ = invalidated => {
                return Err("Native MCP config/authorization changed during provider request".into());
            }
        }
        if run.cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        self.status(RecoveryPhase::Continuing, retry, None);
        Ok(())
    }
    /// The attempts ran out: the journal says how many there were and the window offers to continue.
    /// The error itself stays as the provider path wrote it.
    pub(super) fn stopped(
        &mut self,
        kind: ApiFailureKind,
        attempts: u32,
        error: &str,
        run: &Run,
    ) -> Result<(), String> {
        self.clear_status();
        self.runtime.emit(
            &run.journal,
            &run.id,
            json!({"type":"provider_recovery","phase":"stopped","kind":kind.as_str(),"attempts":attempts,"message":error}),
            None,
        )?;
        if run.child.is_none() {
            let mut payload = serde_json::Map::new();
            payload.insert(
                "error".into(),
                format!("Automatic recovery stopped after {attempts} attempts. {error}").into(),
            );
            payload.insert("errorCode".into(), "API_RECOVERY_STOPPED".into());
            payload.insert("kind".into(), kind.as_str().into());
            self.runtime.sessions.broadcast_to_session(
                self.session,
                MessageType::SERVICE_ERROR,
                payload,
                None,
            );
        }
        Ok(())
    }
}
impl Drop for TurnRecovery<'_> {
    fn drop(&mut self) {
        self.clear_status();
    }
}

/// A chat with a working goal already waits out an outage, without holding the chat's queue slot and
/// with its own timer, so its turns end on the first failure as they did.
pub(super) fn goal_waits(journal: &Mutex<store::Journal>, run: &Run) -> bool {
    run.child.is_none()
        && goal::current(&lock(journal).records)
            .filter(goal::Goal::working)
            .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        ] {
            assert_eq!(classify(error).unwrap().kind, kind, "{error}");
        }
        for refused in [
            "Provider returned HTTP 400.",
            "Provider returned HTTP 401.",
            "Provider reported an error (details retained in raw event).",
            "Provider rejected the request because it exceeds the model context window.",
            "Cancelled",
        ] {
            assert!(classify(refused).is_none(), "{refused}");
        }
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
