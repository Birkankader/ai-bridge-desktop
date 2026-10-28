//! A minimal JSON-RPC 2.0 peer over newline-delimited stdio, which is the whole transport the Agent
//! Client Protocol defines.
//!
//! Ports `backend/src/agent-tools/acp/json-rpc.ts`. Hand-written on purpose: the protocol is a
//! public spec, and the bridge must not depend on any agent vendor's SDK (CLAUDE.md principle 2).
//!
//! The peer reads parsed messages from a channel (the transport turns lines into values and skips
//! the ones that are not JSON: agents may print banners or logs on stdout, and they are not
//! protocol) and writes lines to another. Writing never waits, so a notification can be sent while
//! the bridge's state is locked; the order of the lines is the order of the calls.

use super::translate::RpcError;
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{mpsc, oneshot};

/// `METHOD_NOT_FOUND`
pub const METHOD_NOT_FOUND: i64 = -32601;
/// The code of an error the bridge itself raised while answering.
const INTERNAL_ERROR: i64 = -32603;

/// Why a request got no result.
#[derive(Debug, Clone, PartialEq)]
pub enum RpcFailure {
    /// The agent answered with an error (`RpcRequestError`).
    Rpc(RpcError),
    /// There is no agent to answer: it closed its output or never ran.
    Closed(String),
}

impl RpcFailure {
    /// `describe(error)`: the message.
    pub fn message(&self) -> String {
        match self {
            RpcFailure::Rpc(error) => error.message.clone(),
            RpcFailure::Closed(reason) => reason.clone(),
        }
    }
}

impl std::fmt::Display for RpcFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// What the peer's owner does with what the agent sends.
#[async_trait]
pub trait PeerHandler: Send + Sync + 'static {
    /// A request from the agent. The answer, or the error to send back.
    async fn on_request(&self, method: &str, params: Value) -> Result<Value, RpcFailure>;
    /// A notification from the agent. Handled in the order it arrived, before the next message is
    /// read.
    fn on_notification(&self, method: &str, params: &Value);
}

type Waiter = oneshot::Sender<Result<Value, RpcFailure>>;

struct Inner {
    next_id: AtomicU64,
    pending: Mutex<HashMap<String, Waiter>>,
    closed: AtomicBool,
    /// The agent's output ended (a dying agent closes it before it exits).
    output_closed: AtomicBool,
    out: mpsc::UnboundedSender<String>,
    log: Arc<dyn Fn(&str) + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// One end of the conversation with an agent. Cheap to clone.
#[derive(Clone)]
pub struct JsonRpcPeer {
    inner: Arc<Inner>,
}

impl JsonRpcPeer {
    /// Start reading `messages` and answering through `handler`; lines to the agent go to `out`.
    /// When `messages` ends, everything still waiting fails with "The agent closed its output."
    pub fn start(
        mut messages: mpsc::Receiver<Value>,
        out: mpsc::UnboundedSender<String>,
        handler: Arc<dyn PeerHandler>,
        log: Arc<dyn Fn(&str) + Send + Sync>,
    ) -> JsonRpcPeer {
        let inner = Arc::new(Inner {
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
            output_closed: AtomicBool::new(false),
            out,
            log,
        });
        let peer = JsonRpcPeer { inner };
        let reader = peer.clone();
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                reader.dispatch(message, &handler);
            }
            reader.inner.output_closed.store(true, Ordering::SeqCst);
            reader.close("The agent closed its output.");
        });
        peer
    }

    /// Send a request and wait for its answer.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, RpcFailure> {
        let waiting = self.send_request(method, params)?;
        match waiting.await {
            Ok(result) => result,
            Err(_) => Err(RpcFailure::Closed("The agent is not running.".to_owned())),
        }
    }

    /// Send a request without waiting here: the line is written (in order with every other call)
    /// before this returns; the answer is what the receiver gives.
    pub fn send_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<oneshot::Receiver<Result<Value, RpcFailure>>, RpcFailure> {
        if self.inner.closed.load(Ordering::SeqCst) {
            return Err(RpcFailure::Closed("The agent is not running.".to_owned()));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (waiter, waiting) = oneshot::channel();
        lock(&self.inner.pending).insert(json!(id).to_string(), waiter);
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        Ok(waiting)
    }

    pub fn notify(&self, method: &str, params: Value) {
        if !self.inner.closed.load(Ordering::SeqCst) {
            self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
        }
    }

    /// Fail everything still waiting, e.g. when the agent process exits.
    pub fn close(&self, reason: &str) {
        if self.inner.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let waiting: Vec<Waiter> = lock(&self.inner.pending).drain().map(|(_, w)| w).collect();
        for waiter in waiting {
            let _ = waiter.send(Err(RpcFailure::Closed(reason.to_owned())));
        }
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::SeqCst)
    }

    /// Whether the agent's output has ended.
    pub fn output_closed(&self) -> bool {
        self.inner.output_closed.load(Ordering::SeqCst)
    }

    fn write(&self, message: &Value) {
        if self.inner.out.send(message.to_string()).is_err() {
            (self.inner.log)("write failed: the agent's input is closed");
        }
    }

    fn dispatch(&self, message: Value, handler: &Arc<dyn PeerHandler>) {
        let Value::Object(message) = message else {
            return;
        };
        let id = message.get("id").filter(|id| !id.is_null()).cloned();
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(method) = method else {
            // A response to one of our requests.
            let Some(id) = id else { return };
            let Some(waiter) = lock(&self.inner.pending).remove(&id.to_string()) else {
                return;
            };
            let answer = match message.get("error").filter(|e| truthy(e)) {
                Some(error) => Err(RpcFailure::Rpc(RpcError::from_json(error))),
                None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
            };
            let _ = waiter.send(answer);
            return;
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            handler.on_notification(&method, &params);
            return;
        };
        // A request: answered from a task of its own, so a slow answer (the user's permission
        // prompt) never holds up what the agent says next.
        let (peer, handler) = (self.clone(), Arc::clone(handler));
        tokio::spawn(async move {
            let mut response = Map::new();
            response.insert("jsonrpc".into(), json!("2.0"));
            response.insert("id".into(), id);
            match handler.on_request(&method, params).await {
                Ok(result) => response.insert("result".into(), result),
                Err(failure) => {
                    let error = match failure {
                        RpcFailure::Rpc(error) => error,
                        other => RpcError {
                            code: INTERNAL_ERROR,
                            message: other.message(),
                            data: None,
                        },
                    };
                    response.insert("error".into(), error.to_json())
                }
            };
            peer.write(&Value::Object(response));
        });
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Echo {
        seen: Mutex<Vec<(String, Value)>>,
        notifications: AtomicUsize,
    }

    #[async_trait]
    impl PeerHandler for Echo {
        async fn on_request(&self, method: &str, params: Value) -> Result<Value, RpcFailure> {
            lock(&self.seen).push((method.to_owned(), params.clone()));
            match method {
                "fail" => Err(RpcFailure::Rpc(RpcError {
                    code: METHOD_NOT_FOUND,
                    message: "no such method".into(),
                    data: None,
                })),
                "boom" => Err(RpcFailure::Closed("exploded".into())),
                "nothing" => Ok(Value::Null),
                _ => Ok(params),
            }
        }

        fn on_notification(&self, _: &str, _: &Value) {
            self.notifications.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Rig {
        peer: JsonRpcPeer,
        from_agent: mpsc::Sender<Value>,
        to_agent: mpsc::UnboundedReceiver<String>,
        handler: Arc<Echo>,
    }

    fn rig() -> Rig {
        let (from_agent, messages) = mpsc::channel(16);
        let (out, to_agent) = mpsc::unbounded_channel();
        let handler = Arc::new(Echo {
            seen: Mutex::new(Vec::new()),
            notifications: AtomicUsize::new(0),
        });
        let peer = JsonRpcPeer::start(messages, out, handler.clone(), Arc::new(|_| {}));
        Rig {
            peer,
            from_agent,
            to_agent,
            handler,
        }
    }

    async fn next_line(rig: &mut Rig) -> Value {
        let line = tokio::time::timeout(std::time::Duration::from_secs(5), rig.to_agent.recv())
            .await
            .expect("a line in time")
            .expect("a line");
        serde_json::from_str(&line).unwrap()
    }

    #[tokio::test]
    async fn a_request_goes_out_with_a_fresh_id_and_resolves_with_the_result() {
        let mut rig = rig();
        let peer = rig.peer.clone();
        let first =
            tokio::spawn(async move { peer.request("initialize", json!({ "v": 1 })).await });
        let sent = next_line(&mut rig).await;
        assert_eq!(
            sent,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "v": 1 } })
        );
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 1, "result": { "ok": true } }))
            .await
            .unwrap();
        assert_eq!(first.await.unwrap(), Ok(json!({ "ok": true })));

        let peer = rig.peer.clone();
        let second = tokio::spawn(async move { peer.request("again", json!({})).await });
        assert_eq!(next_line(&mut rig).await["id"], 2);
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32000, "message": "bad", "data": { "d": 1 } } }))
            .await
            .unwrap();
        assert_eq!(
            second.await.unwrap(),
            Err(RpcFailure::Rpc(RpcError {
                code: -32000,
                message: "bad".into(),
                data: Some(json!({ "d": 1 }))
            }))
        );
    }

    #[tokio::test]
    async fn a_notification_has_no_id_and_is_not_sent_once_closed() {
        let mut rig = rig();
        rig.peer
            .notify("session/cancel", json!({ "sessionId": "s" }));
        assert_eq!(
            next_line(&mut rig).await,
            json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": "s" } })
        );
        rig.peer.close("gone");
        rig.peer.notify("late", json!({}));
        assert!(rig.to_agent.try_recv().is_err());
        assert_eq!(
            rig.peer.request("x", json!({})).await,
            Err(RpcFailure::Closed("The agent is not running.".into()))
        );
    }

    #[tokio::test]
    async fn the_agents_requests_are_answered_with_a_result_or_an_error() {
        let mut rig = rig();
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": "a-1", "method": "echo", "params": { "x": 1 } }))
            .await
            .unwrap();
        assert_eq!(
            next_line(&mut rig).await,
            json!({ "jsonrpc": "2.0", "id": "a-1", "result": { "x": 1 } })
        );
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 7, "method": "nothing" }))
            .await
            .unwrap();
        assert_eq!(
            next_line(&mut rig).await,
            json!({ "jsonrpc": "2.0", "id": 7, "result": null })
        );
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 8, "method": "fail" }))
            .await
            .unwrap();
        assert_eq!(
            next_line(&mut rig).await,
            json!({ "jsonrpc": "2.0", "id": 8, "error": { "code": METHOD_NOT_FOUND, "message": "no such method" } })
        );
        // An error that is not the agent's own is an internal error with its message.
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 9, "method": "boom" }))
            .await
            .unwrap();
        assert_eq!(
            next_line(&mut rig).await,
            json!({ "jsonrpc": "2.0", "id": 9, "error": { "code": -32603, "message": "exploded" } })
        );
        assert_eq!(lock(&rig.handler.seen).len(), 4);
    }

    #[tokio::test]
    async fn notifications_reach_the_handler_and_what_is_not_a_message_is_ignored() {
        let rig = rig();
        for message in [
            json!({ "jsonrpc": "2.0", "method": "session/update", "params": {} }),
            json!(42),
            json!("a banner"),
            json!({ "jsonrpc": "2.0", "id": 99, "result": 1 }), // nobody asked
            json!({ "jsonrpc": "2.0" }),
        ] {
            rig.from_agent.send(message).await.unwrap();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rig.handler.notifications.load(Ordering::SeqCst) < 1 {
            assert!(std::time::Instant::now() < deadline);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(rig.handler.notifications.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_agent_closing_its_output_fails_every_waiting_request() {
        let rig = rig();
        let (a, b) = (rig.peer.clone(), rig.peer.clone());
        let first = tokio::spawn(async move { a.request("one", json!({})).await });
        let second = tokio::spawn(async move { b.request("two", json!({})).await });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        drop(rig.from_agent);
        let closed = Err(RpcFailure::Closed("The agent closed its output.".into()));
        assert_eq!(first.await.unwrap(), closed);
        assert_eq!(second.await.unwrap(), closed);
        assert!(rig.peer.is_closed());
    }

    #[tokio::test]
    async fn a_response_with_a_null_error_is_a_result() {
        let mut rig = rig();
        let peer = rig.peer.clone();
        let waiting = tokio::spawn(async move { peer.request("x", json!({})).await });
        next_line(&mut rig).await;
        rig.from_agent
            .send(json!({ "jsonrpc": "2.0", "id": 1, "error": null, "result": 5 }))
            .await
            .unwrap();
        assert_eq!(waiting.await.unwrap(), Ok(json!(5)));
    }
}
