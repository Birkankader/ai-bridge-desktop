//! Await a CLI `control_response` from the backend.
//!
//! Ports `backend/src/core/control-response-waiter.ts` and its tests. A `control_request` written
//! to a live CLI's stdin is answered as an ordinary stdout event, which the stream handler forwards
//! to the window. That is enough when the window asked: it matches the reply by `request_id`
//! itself. It is not enough when the BACKEND asks, because nothing on this side listens for the
//! answer. This is that listener: a caller registers a `request_id` before writing to stdin, the
//! stream handler hands every `control_response` here on its way past, and the matching
//! registration resolves.
//!
//! The event is only READ here (`settle` takes a reference), and the caller keeps forwarding it
//! unchanged, so the window receives the same bytes it always did (original data preservation).
//!
//! One instance per app (it lives on [`super::CliRuntime`]) instead of a module-level map, so two
//! tests can never see each other's registrations.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::Instant;

/// Prefix that marks a request_id as backend-issued, to keep it clear in logs.
const BACKEND_REQUEST_PREFIX: &str = "backend";

/// Why a wait did not produce a reply. Every caller is expected to treat these as "ask the CLI the
/// official way instead" rather than as a failure to report, so the reasons are kept for the log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlResponseError {
    #[error("control_request id already in flight: {0}")]
    AlreadyInFlight(String),
    #[error("control_response timed out after {timeout_ms}ms ({request_id})")]
    TimedOut {
        request_id: String,
        timeout_ms: u128,
    },
    #[error("control_request cancelled before it was sent ({0})")]
    Cancelled(String),
    /// The CLI answered with a subtype other than `success`; the text is its `error`.
    #[error("{0}")]
    Failed(String),
}

type Reply = Result<Value, ControlResponseError>;

#[derive(Default)]
struct State {
    pending: HashMap<String, oneshot::Sender<Reply>>,
    counter: u64,
}

/// The registrations of backend-issued `control_request`s that wait for their `control_response`.
#[derive(Clone, Default)]
pub struct ControlResponseWaiters {
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

impl ControlResponseWaiters {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mint a `request_id` for a backend-issued `control_request`.
    ///
    /// Counter-based rather than time-based: two requests minted inside the same millisecond
    /// would otherwise collide, and a collision resolves the wrong caller with the wrong payload.
    pub fn next_request_id(&self, subtype: &str) -> String {
        let mut state = lock(&self.state);
        state.counter += 1;
        format!("{BACKEND_REQUEST_PREFIX}_{subtype}_{}", state.counter)
    }

    /// Register `request_id` and return the pending reply. Registration happens now, not when the
    /// reply is first polled, so the caller can write the request to stdin right after this call
    /// without a window in which the answer could be missed.
    ///
    /// The timeout counts from this call. A reply that is not awaited at all is forgotten when the
    /// returned [`ControlWait`] is dropped.
    pub fn wait_for(&self, request_id: &str, timeout: Duration) -> ControlWait {
        let mut state = lock(&self.state);
        if state.pending.contains_key(request_id) {
            return ControlWait {
                state: WaitState::Done(Err(ControlResponseError::AlreadyInFlight(
                    request_id.to_owned(),
                ))),
            };
        }
        let (tx, rx) = oneshot::channel();
        state.pending.insert(request_id.to_owned(), tx);
        ControlWait {
            state: WaitState::Waiting {
                rx,
                deadline: Instant::now() + timeout,
                timeout,
                request_id: request_id.to_owned(),
                waiters: self.clone(),
            },
        }
    }

    /// Drop a registration whose request could not be written to stdin after all. The waiter is
    /// rejected rather than forgotten, so whoever holds it stops waiting at once; callers that
    /// abandon the request ignore that rejection, which makes the abandonment deliberate.
    pub fn cancel(&self, request_id: &str) {
        let removed = lock(&self.state).pending.remove(request_id);
        if let Some(tx) = removed {
            let _ = tx.send(Err(ControlResponseError::Cancelled(request_id.to_owned())));
        }
    }

    /// Hand a stream event to whichever backend caller is waiting for it.
    ///
    /// Shape of the envelope the CLI replies with (measured against CLI 2.1.x):
    ///
    /// ```text
    /// {"type":"control_response",
    ///  "response":{"subtype":"success","request_id":"...","response":{...}}}
    /// ```
    ///
    /// A failure arrives with `subtype: "error"` and an `error` string in place of the payload.
    /// Both are read defensively (this is an undocumented envelope): anything that does not match
    /// is "not ours" and left alone. Safe to call for every event: anything that is not a
    /// `control_response`, or whose id nobody registered (the window's own requests, for one), is
    /// ignored.
    pub fn settle(&self, event: &Value) {
        if event.get("type").and_then(Value::as_str) != Some("control_response") {
            return;
        }
        let Some(inner) = event.get("response") else {
            return;
        };
        let Some(request_id) = inner.get("request_id").and_then(Value::as_str) else {
            return;
        };
        let Some(tx) = lock(&self.state).pending.remove(request_id) else {
            return;
        };
        let reply = if inner.get("subtype").and_then(Value::as_str) == Some("success") {
            Ok(inner.get("response").cloned().unwrap_or(Value::Null))
        } else {
            Err(ControlResponseError::Failed(
                inner
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("control_request failed ({request_id})")),
            ))
        };
        let _ = tx.send(reply);
    }

    /// Drop every registration (their waiters see a cancellation) and restart the id counter.
    pub fn clear(&self) {
        let mut state = lock(&self.state);
        let pending: Vec<_> = state.pending.drain().collect();
        state.counter = 0;
        drop(state);
        for (request_id, tx) in pending {
            let _ = tx.send(Err(ControlResponseError::Cancelled(request_id)));
        }
    }

    fn forget(&self, request_id: &str) {
        lock(&self.state).pending.remove(request_id);
    }
}

enum WaitState {
    Waiting {
        rx: oneshot::Receiver<Reply>,
        deadline: Instant,
        timeout: Duration,
        request_id: String,
        waiters: ControlResponseWaiters,
    },
    Done(Reply),
}

/// A registered request waiting for its reply: await [`ControlWait::recv`].
pub struct ControlWait {
    state: WaitState,
}

impl ControlWait {
    /// The reply payload (`response.response` of the CLI's envelope).
    pub async fn recv(mut self) -> Result<Value, ControlResponseError> {
        let state = std::mem::replace(&mut self.state, WaitState::Done(Ok(Value::Null)));
        match state {
            WaitState::Done(reply) => reply,
            WaitState::Waiting {
                rx,
                deadline,
                timeout,
                request_id,
                waiters,
            } => match tokio::time::timeout_at(deadline, rx).await {
                Ok(Ok(reply)) => reply,
                // The sender went away without answering: the registry was torn down.
                Ok(Err(_)) => Err(ControlResponseError::Cancelled(request_id)),
                Err(_) => {
                    waiters.forget(&request_id);
                    Err(ControlResponseError::TimedOut {
                        request_id,
                        timeout_ms: timeout.as_millis(),
                    })
                }
            },
        }
    }
}

impl Drop for ControlWait {
    fn drop(&mut self) {
        if let WaitState::Waiting {
            request_id,
            waiters,
            ..
        } = &self.state
        {
            waiters.forget(request_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The envelope the CLI actually sends, measured against CLI 2.1.x.
    fn success_event(request_id: &str, payload: Value) -> Value {
        json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": request_id, "response": payload }
        })
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[tokio::test]
    async fn resolves_the_waiter_whose_request_id_the_reply_carries() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", SECOND);
        waiters.settle(&success_event("req-1", json!({ "ok": true })));
        assert_eq!(waiting.recv().await.unwrap(), json!({ "ok": true }));
    }

    #[tokio::test]
    async fn resolves_each_waiter_with_its_own_reply_when_several_are_in_flight() {
        let waiters = ControlResponseWaiters::new();
        let first = waiters.wait_for("req-1", SECOND);
        let second = waiters.wait_for("req-2", SECOND);
        waiters.settle(&success_event("req-2", json!("second")));
        waiters.settle(&success_event("req-1", json!("first")));
        assert_eq!(first.recv().await.unwrap(), json!("first"));
        assert_eq!(second.recv().await.unwrap(), json!("second"));
    }

    #[tokio::test]
    async fn rejects_with_the_cli_reported_reason_on_an_error_subtype() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", SECOND);
        waiters.settle(&json!({
            "type": "control_response",
            "response": { "subtype": "error", "request_id": "req-1", "error": "unknown subtype" }
        }));
        let error = waiting.recv().await.unwrap_err();
        assert_eq!(error.to_string(), "unknown subtype");
    }

    #[tokio::test]
    async fn an_error_subtype_without_text_names_the_request() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", SECOND);
        waiters.settle(&json!({
            "type": "control_response",
            "response": { "subtype": "error", "request_id": "req-1" }
        }));
        assert_eq!(
            waiting.recv().await.unwrap_err().to_string(),
            "control_request failed (req-1)"
        );
    }

    #[tokio::test]
    async fn rejects_when_no_reply_arrives_so_a_caller_falls_back_instead_of_hanging() {
        let waiters = ControlResponseWaiters::new();
        let error = waiters
            .wait_for("req-1", Duration::from_millis(10))
            .recv()
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        // A timed-out id can be registered again.
        let again = waiters.wait_for("req-1", SECOND);
        waiters.settle(&success_event("req-1", json!(1)));
        assert_eq!(again.recv().await.unwrap(), json!(1));
    }

    #[tokio::test]
    async fn leaves_events_that_are_not_control_response_alone() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", Duration::from_millis(50));
        waiters.settle(&json!({ "type": "result", "request_id": "req-1" }));
        assert!(waiting
            .recv()
            .await
            .unwrap_err()
            .to_string()
            .contains("timed out"));
    }

    #[test]
    fn ignores_a_reply_nobody_registered_which_is_every_window_issued_request() {
        let waiters = ControlResponseWaiters::new();
        waiters.settle(&success_event("webview-owned", json!({ "a": 1 })));
        waiters.settle(&json!({ "type": "control_response" }));
        waiters.settle(&json!({ "type": "control_response", "response": { "request_id": 3 } }));
    }

    #[tokio::test]
    async fn settles_a_cancelled_waiter_at_once_instead_of_leaving_it_pending_forever() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", Duration::from_secs(30));
        waiters.cancel("req-1");
        // Rejecting on cancel is what keeps the timeout from being the only exit: a request that
        // was never written has nothing to wait for.
        assert!(waiting
            .recv()
            .await
            .unwrap_err()
            .to_string()
            .contains("cancelled"));
    }

    #[tokio::test]
    async fn does_not_resolve_a_cancelled_waiter_when_a_late_reply_turns_up() {
        let waiters = ControlResponseWaiters::new();
        let waiting = waiters.wait_for("req-1", Duration::from_secs(30));
        waiters.cancel("req-1");
        waiters.settle(&success_event("req-1", json!("late")));
        assert!(waiting
            .recv()
            .await
            .unwrap_err()
            .to_string()
            .contains("cancelled"));
    }

    #[tokio::test]
    async fn the_same_id_cannot_be_registered_twice() {
        let waiters = ControlResponseWaiters::new();
        let _first = waiters.wait_for("req-1", SECOND);
        let error = waiters.wait_for("req-1", SECOND).recv().await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "control_request id already in flight: req-1"
        );
    }

    #[tokio::test]
    async fn a_waiter_that_is_dropped_unawaited_frees_its_id() {
        let waiters = ControlResponseWaiters::new();
        drop(waiters.wait_for("req-1", SECOND));
        let again = waiters.wait_for("req-1", SECOND);
        waiters.settle(&success_event("req-1", json!("ok")));
        assert_eq!(again.recv().await.unwrap(), json!("ok"));
    }

    #[test]
    fn mints_ids_that_differ_even_when_minted_back_to_back() {
        // Time-based ids would collide inside one millisecond, and a collision here resolves the
        // wrong caller with the wrong payload.
        let waiters = ControlResponseWaiters::new();
        let ids: std::collections::HashSet<_> = (0..3)
            .map(|_| waiters.next_request_id("mcp_status"))
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains("backend_mcp_status_1"));
    }
}
