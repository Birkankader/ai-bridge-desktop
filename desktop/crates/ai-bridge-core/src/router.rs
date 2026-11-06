//! `MessageType -> handler` dispatch, the push [`Sink`] and the per-connection request flow.
//!
//! Ported from `backend/src/core/handlers/index.ts` (the `switch` and its `default` branch),
//! `backend/src/ws/ws-server.ts:308-335` (the handler error boundary) and
//! `backend/src/ws/request-flow.ts` (bounded concurrency with control messages that bypass it).
//!
//! Contract kept from the Node backend:
//!
//! * a request (it carries a `requestId`) always gets an answer: the handler's own ACK, or an
//!   `ERROR` `{ requestId, error }` when the handler fails or the type is not handled here;
//! * a type that is unknown - or not ported yet - is answered exactly like the Node backend answers
//!   an unknown type: `ERROR` with `Unknown message type: <TYPE>`. Fire-and-forget messages only log;
//! * per window, at most [`CONCURRENCY_PER_CONNECTION`] handlers run at once and the rest start in
//!   arrival order as slots free up (`WebSocketRequestFlow.drain`); the control messages skip that
//!   queue;
//! * when a window goes away its queued, not-yet-started work is discarded (`dispose`), and nothing
//!   of that window starts afterwards - a handler that did start is left to finish.
//!
//! Arrival order is the order of the [`Router::receive`] calls, so the transport has to make those
//! calls in the order the window sent its messages (the app's `ipc_message` command is a plain
//! synchronous command for that reason). Everything after that point - the queue, the slots, the
//! spawns - preserves that order.

use crate::connections::{ConnectionId, Connections};
use crate::protocol::{Envelope, MessageType};
use crate::services::Services;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

/// Handlers running at once per connection; the rest wait their turn (`request-flow.ts`).
pub const CONCURRENCY_PER_CONNECTION: usize = 16;

/// Messages that often answer a handler that is still running (a tool permission, an MCP sign-in
/// callback). They must not queue behind full slots and keep that handler waiting forever. The
/// list is `ws-server.ts:329-331`.
const CONTROL_MESSAGES: &[MessageType] = &[
    MessageType::CANCEL_NATIVE_TASK,
    MessageType::ANSWER_NATIVE_TASK_PERMISSION,
    MessageType::CANCEL_NATIVE_MCP_DISCOVERY,
    MessageType::TOOL_RESPONSE,
    MessageType::STOP_SESSION,
    // Stops the running turn of a chat to start a waiting message: it must not wait behind full
    // handler slots while the turn it is meant to end runs on.
    MessageType::INTERRUPT_WITH_QUEUED_TASK,
    MessageType::SUBMIT_MCP_OAUTH_CALLBACK_URL,
    MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
];

/// Whether a message of this wire `type` skips the queue.
fn is_control(kind: &str) -> bool {
    CONTROL_MESSAGES
        .iter()
        .any(|control| control.as_str() == kind)
}

/// Delivery of a push to the UI could not be completed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SinkError(pub String);

/// Where pushes go. The app crate emits Tauri events; tests record.
pub trait Sink: Send + Sync {
    /// One message for one window (`sendTo`).
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError>;
    /// One message for every window (`broadcastToAll`).
    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError>;
}

/// A handler failed. The text goes to the UI as `ERROR.payload.error`, like `err.message` did.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct HandlerError(pub String);

impl From<String> for HandlerError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for HandlerError {
    fn from(message: &str) -> Self {
        Self(message.to_owned())
    }
}

impl From<crate::host::HostError> for HandlerError {
    fn from(error: crate::host::HostError) -> Self {
        Self(error.to_string())
    }
}

pub type HandlerResult = Result<(), HandlerError>;

/// Everything a handler needs: who asked, and the shared services.
#[derive(Clone)]
pub struct Ctx {
    pub connection: ConnectionId,
    pub services: Arc<Services>,
    /// Where what is sent to `connection` goes when no window asked (see [`Ctx::detached`]).
    replies: Option<Replies>,
}

/// The answers of a request the core made itself, in the order they were sent.
pub type Replies = Arc<Mutex<Vec<Envelope>>>;

impl Ctx {
    /// A request the core makes itself, under a name no window has: what a handler sends to the
    /// connection (its ACK, its ERROR) is kept in the returned list instead of going to a window.
    /// The scheduled-message engine sends a due message to its chat this way, through the same
    /// handler a window's send goes through.
    pub(crate) fn detached(services: Arc<Services>, connection: &str) -> (Self, Replies) {
        let replies = Replies::default();
        let ctx = Self {
            connection: connection.to_owned(),
            services,
            replies: Some(Arc::clone(&replies)),
        };
        (ctx, replies)
    }

    /// `connections.sendTo(connectionId, type, payload)`
    pub fn send(&self, kind: MessageType, payload: Map<String, Value>) {
        self.deliver(Envelope::to_connection(kind, payload, None));
    }

    /// `connections.broadcastToAll(type, payload)`
    pub fn broadcast(&self, kind: MessageType, payload: Map<String, Value>) {
        self.services.broadcast(kind, payload);
    }

    /// `sendTo(connectionId, ACK, { requestId: message.requestId, ...fields })`
    ///
    /// `requestId` goes first and is left out when the request carried none, as
    /// `JSON.stringify` leaves out `undefined`.
    pub fn ack(&self, request: &Envelope, fields: Map<String, Value>) {
        self.send(MessageType::ACK, with_request_id(request, fields));
    }

    /// `sendTo(connectionId, ERROR, { requestId: message.requestId, error })`
    pub fn error(&self, request: &Envelope, message: impl std::fmt::Display) {
        let mut fields = Map::new();
        fields.insert("error".into(), Value::String(message.to_string()));
        self.send(MessageType::ERROR, with_request_id(request, fields));
    }

    fn deliver(&self, envelope: Envelope) {
        if let Some(replies) = &self.replies {
            lock(replies).push(envelope);
            return;
        }
        if let Err(error) = self.services.sink.send_to(&self.connection, envelope) {
            tracing::warn!(connection = %self.connection, %error, "could not deliver a message");
        }
    }
}

fn with_request_id(request: &Envelope, fields: Map<String, Value>) -> Map<String, Value> {
    let mut payload = Map::new();
    if let Some(id) = &request.request_id {
        payload.insert("requestId".into(), Value::String(id.clone()));
    }
    for (key, value) in fields {
        payload.insert(key, value);
    }
    payload
}

type BoxFuture = Pin<Box<dyn Future<Output = HandlerResult> + Send>>;
type HandlerFn = dyn Fn(Ctx, Envelope) -> BoxFuture + Send + Sync;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// One window's request flow: `WebSocketRequestFlow` of `request-flow.ts`, minus the socket
/// back-pressure (there is no socket to pause).
#[derive(Default)]
struct Flow {
    state: Mutex<FlowState>,
}

#[derive(Default)]
struct FlowState {
    /// Messages that came in while every slot was taken, oldest first.
    pending: VecDeque<Envelope>,
    /// Handlers holding a slot.
    active: usize,
    /// The window is gone: nothing more starts.
    disposed: bool,
    /// Some thread is in [`Router::pump`], handing waiting messages their slots. Only one at a
    /// time, so that messages are started in the order they are popped.
    draining: bool,
}

impl Flow {
    fn lock(&self) -> MutexGuard<'_, FlowState> {
        lock(&self.state)
    }

    /// `dispose()`: discard what has not started. A handler that already runs is not interrupted.
    fn dispose(&self) {
        let mut state = self.lock();
        state.disposed = true;
        state.pending.clear();
    }

    fn is_disposed(&self) -> bool {
        self.lock().disposed
    }
}

/// A handler's slot in its window's flow. Dropping it - the handler finished, panicked, or the
/// runtime dropped the task unstarted - frees the slot and starts the next waiting message.
struct Slot {
    router: Arc<Router>,
    flow: Arc<Flow>,
    connection: ConnectionId,
}

impl Drop for Slot {
    fn drop(&mut self) {
        {
            let mut state = self.flow.lock();
            state.active = state.active.saturating_sub(1);
        }
        // Not under the lock: starting the next message spawns a task, and a runtime that is shutting
        // down drops that task - this very kind of `Slot` - on the spot.
        self.router.pump(&self.flow, &self.connection);
    }
}

/// Clears [`FlowState::draining`] when [`Router::pump`] is left in any way other than finding
/// nothing left to do (a panic while spawning, say), so a window can never be stuck undrained.
struct Draining<'a> {
    flow: &'a Flow,
    done: bool,
}

impl Drop for Draining<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.flow.lock().draining = false;
        }
    }
}

/// The windows the router knows. Both sets change together, under one lock.
#[derive(Default)]
struct Registry {
    flows: HashMap<ConnectionId, Arc<Flow>>,
    /// Windows that went away. [`Router::handle`] does not bring one back; only a window's own
    /// message ([`Router::receive`]) does, which is how a reused label starts over.
    closed: HashSet<ConnectionId>,
}

pub struct Router {
    services: Arc<Services>,
    handlers: HashMap<MessageType, Arc<HandlerFn>>,
    registry: Mutex<Registry>,
    /// Where handler tasks run. Captured when the router is built so that [`Router::receive`] can
    /// be called from any thread, the app's main thread included.
    runtime: Option<tokio::runtime::Handle>,
}

impl Router {
    /// A router that runs its handlers on the Tokio runtime it is built in (when there is one;
    /// otherwise on whichever runtime calls [`Router::receive`]).
    pub fn new(services: Arc<Services>) -> Self {
        Self::with_runtime(services, tokio::runtime::Handle::try_current().ok())
    }

    /// A router that runs its handlers on `runtime`.
    pub fn with_runtime(services: Arc<Services>, runtime: Option<tokio::runtime::Handle>) -> Self {
        Self {
            services,
            handlers: HashMap::new(),
            registry: Mutex::new(Registry::default()),
            runtime,
        }
    }

    pub fn services(&self) -> &Arc<Services> {
        &self.services
    }

    /// Route `kind` to `handler`. A later registration replaces an earlier one.
    pub fn register<F, Fut>(&mut self, kind: MessageType, handler: F) -> &mut Self
    where
        F: Fn(Ctx, Envelope) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = HandlerResult> + Send + 'static,
    {
        self.handlers.insert(
            kind,
            Arc::new(move |ctx, envelope| Box::pin(handler(ctx, envelope))),
        );
        self
    }

    pub fn is_registered(&self, kind: MessageType) -> bool {
        self.handlers.contains_key(&kind)
    }

    pub fn registered(&self) -> Vec<MessageType> {
        let mut kinds: Vec<_> = self.handlers.keys().copied().collect();
        kinds.sort();
        kinds
    }

    /// Entry point for a window's inbound message: connects the window on its first message, then
    /// starts the handler - at once when a slot is free and nothing waits, otherwise after the
    /// messages that arrived before it. Returns at once; answers arrive through the [`Sink`].
    ///
    /// Call it in the order the window sent its messages. It may be called from any thread.
    pub fn receive(self: &Arc<Self>, connection: &str, envelope: Envelope) {
        let Some(flow) = self.attach(connection, true) else {
            return;
        };
        if is_control(&envelope.kind) {
            // Not counted against the slots, and not queued.
            if flow.is_disposed() {
                return;
            }
            let (router, connection) = (Arc::clone(self), connection.to_owned());
            self.spawn(async move { router.dispatch(&flow, &connection, envelope).await });
            return;
        }
        {
            let mut state = flow.lock();
            if state.disposed {
                return;
            }
            // Every message takes its place in line; a free slot is given to the oldest first.
            state.pending.push_back(envelope);
        }
        self.pump(&flow, connection);
    }

    /// Dispatch one message and wait for its handler, with the error boundary of the Node server:
    /// a handler that fails or panics answers a request with `ERROR` instead of leaving it waiting.
    ///
    /// This is the direct path (no slots, no queue) for callers that are not a window's transport.
    /// A window that has not been seen is connected by its first message here, as by
    /// [`Router::receive`]; one that has been [`Router::disconnect`]ed is not brought back, and the
    /// message is dropped.
    pub async fn handle(self: &Arc<Self>, connection: &str, envelope: Envelope) {
        let Some(flow) = self.attach(connection, false) else {
            tracing::debug!(connection, kind = %envelope.kind, "dropped: the window is gone");
            return;
        };
        self.dispatch(&flow, connection, envelope).await;
    }

    async fn dispatch(self: &Arc<Self>, flow: &Flow, connection: &str, envelope: Envelope) {
        // Queued behind a full window, or spawned just before the window closed: it never starts.
        // Past this point a handler may run while the window closes; whatever it registers for the
        // window is released by the disconnect hooks or refused by the services (`watch_project`).
        if flow.is_disposed() {
            tracing::debug!(connection, kind = %envelope.kind, "dropped: the window is gone");
            return;
        }
        tracing::debug!(connection, kind = %envelope.kind, "received");
        let ctx = Ctx {
            connection: connection.to_owned(),
            services: Arc::clone(&self.services),
            replies: None,
        };

        let handler = envelope
            .kind
            .parse::<MessageType>()
            .ok()
            .and_then(|kind| self.handlers.get(&kind).cloned());
        let Some(handler) = handler else {
            tracing::warn!(kind = %envelope.kind, "unknown message type");
            // Error-ACK contract: a request always gets an answer; fire-and-forget only logs.
            if envelope.request_id.is_some() {
                ctx.error(
                    &envelope,
                    format!("Unknown message type: {}", envelope.kind),
                );
            }
            return;
        };

        // Run on a task of its own so a panic is a JoinError here, not a dead request.
        let run = self.spawn_handle(handler(ctx.clone(), envelope.clone()));
        let failure = match run.await {
            Ok(Ok(())) => return,
            Ok(Err(error)) => error.to_string(),
            Err(join) if join.is_panic() => "handler panicked".to_owned(),
            Err(_) => return, // cancelled: the runtime is shutting down
        };
        tracing::error!(kind = %envelope.kind, error = %failure, "handler failed");
        if envelope.request_id.is_some() {
            ctx.error(&envelope, failure);
        }
    }

    /// The window is gone: discard its queued work, forget its state and run the disconnect hooks.
    pub fn disconnect(&self, connection: &str) {
        let flow = {
            let mut registry = lock(&self.registry);
            registry.closed.insert(connection.to_owned());
            registry.flows.remove(connection)
        };
        if let Some(flow) = flow {
            flow.dispose();
        }
        self.services.connections.remove(connection);
    }

    pub fn connections(&self) -> &Arc<Connections> {
        &self.services.connections
    }

    /// The live flow of `connection`, connecting the window when it has none. With `revive` false a
    /// window that was disconnected stays gone (`None`); with `revive` true it starts over.
    fn attach(&self, connection: &str, revive: bool) -> Option<Arc<Flow>> {
        let mut registry = lock(&self.registry);
        if let Some(flow) = registry.flows.get(connection) {
            return Some(Arc::clone(flow));
        }
        if !revive && registry.closed.contains(connection) {
            return None;
        }
        registry.closed.remove(connection);
        let flow = Arc::new(Flow::default());
        registry
            .flows
            .insert(connection.to_owned(), Arc::clone(&flow));
        // Under the registry lock, so a disconnect cannot slip in between and leave the window
        // connected with no flow.
        if self.services.connections.add(connection) {
            tracing::info!(connection, "window connected");
        }
        Some(flow)
    }

    /// Start the handler of a message that already holds a slot (`active` was raised by the caller).
    fn start(self: &Arc<Self>, flow: &Arc<Flow>, connection: &str, envelope: Envelope) {
        let slot = Slot {
            router: Arc::clone(self),
            flow: Arc::clone(flow),
            connection: connection.to_owned(),
        };
        let router = Arc::clone(self);
        let (flow, connection) = (Arc::clone(flow), connection.to_owned());
        self.spawn(async move {
            let _slot = slot;
            router.dispatch(&flow, &connection, envelope).await;
        });
    }

    /// `drain()`: while slots are free, start the oldest waiting message.
    ///
    /// One thread at a time pops and spawns (the `draining` flag); the others leave their work in the
    /// queue and return, and the thread that is draining finds it before it stops. That keeps the
    /// starts in arrival order however many threads receive, and lets the spawn happen outside the
    /// flow's lock.
    fn pump(self: &Arc<Self>, flow: &Arc<Flow>, connection: &str) {
        {
            let mut state = flow.lock();
            if state.draining {
                return;
            }
            state.draining = true;
        }
        let mut guard = Draining { flow, done: false };
        loop {
            let next = {
                let mut state = flow.lock();
                if state.disposed || state.active >= CONCURRENCY_PER_CONNECTION {
                    state.draining = false;
                    guard.done = true;
                    return;
                }
                let Some(next) = state.pending.pop_front() else {
                    state.draining = false;
                    guard.done = true;
                    return;
                };
                state.active += 1;
                next
            };
            self.start(flow, connection, next);
        }
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        match &self.runtime {
            Some(runtime) => {
                runtime.spawn(future);
            }
            None => {
                tokio::spawn(future);
            }
        }
    }

    fn spawn_handle(
        &self,
        future: impl Future<Output = HandlerResult> + Send + 'static,
    ) -> tokio::task::JoinHandle<HandlerResult> {
        match &self.runtime {
            Some(runtime) => runtime.spawn(future),
            None => tokio::spawn(future),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn router_with(rig: &TestRig) -> Router {
        Router::new(rig.services.clone())
    }

    async fn sleep_ms(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    /// Poll `condition` until it holds (5 s at most), so tests wait for what they need instead of
    /// for a fixed time.
    async fn wait_until(what: &str, condition: impl Fn() -> bool) {
        for _ in 0..500 {
            if condition() {
                return;
            }
            sleep_ms(10).await;
        }
        panic!("timed out waiting for: {what}");
    }

    /// A router with every real handler plus `GET_VERSION` replaced by a handler that records the
    /// `n` of its message when it starts and then waits for a permit from `gate`.
    struct Gated {
        router: Arc<Router>,
        gate: Arc<tokio::sync::Semaphore>,
        started: Arc<Mutex<Vec<u64>>>,
    }

    fn gated(rig: &TestRig) -> Gated {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let started = Arc::new(Mutex::new(Vec::new()));
        let mut router = Router::new(rig.services.clone());
        crate::handlers::register_all(&mut router);
        let (handler_gate, handler_started) = (gate.clone(), started.clone());
        router.register(MessageType::GET_VERSION, move |_ctx, env| {
            let (gate, started) = (handler_gate.clone(), handler_started.clone());
            async move {
                let n = env.payload_value("n").and_then(Value::as_u64).unwrap();
                started.lock().unwrap().push(n);
                gate.acquire().await.unwrap().forget();
                Ok(())
            }
        });
        Gated {
            router: Arc::new(router),
            gate,
            started,
        }
    }

    impl Gated {
        fn send(&self, connection: &str, n: u64) {
            self.router
                .receive(connection, envelope("GET_VERSION", None, json!({ "n": n })));
        }

        fn started(&self) -> Vec<u64> {
            self.started.lock().unwrap().clone()
        }
    }

    #[tokio::test]
    async fn an_unknown_type_with_a_request_id_gets_the_node_error_ack() {
        let rig = TestRig::new();
        let router = Arc::new(router_with(&rig));
        router
            .handle("main", envelope("NOT_A_TYPE", Some("req-1"), json!({})))
            .await;

        let sent = rig.sink.sent_to("main");
        let error = sent.iter().find(|e| e.kind == "ERROR").expect("an ERROR");
        assert_eq!(error.request_id.as_deref(), Some("req-1"));
        assert_eq!(
            error.payload,
            Some(json!({ "requestId": "req-1", "error": "Unknown message type: NOT_A_TYPE" }))
        );
    }

    #[tokio::test]
    async fn a_known_but_unported_type_is_answered_the_same_way() {
        let rig = TestRig::new();
        let router = Arc::new(router_with(&rig));
        router
            .handle("main", envelope("SEND_MESSAGE", Some("r2"), json!({})))
            .await;
        let sent = rig.sink.sent_to("main");
        let error = sent.iter().find(|e| e.kind == "ERROR").unwrap();
        assert_eq!(
            error.payload.as_ref().unwrap()["error"],
            "Unknown message type: SEND_MESSAGE"
        );
    }

    #[tokio::test]
    async fn a_fire_and_forget_unknown_type_only_logs() {
        let rig = TestRig::new();
        let router = Arc::new(router_with(&rig));
        router
            .handle("main", envelope("NOT_A_TYPE", None, json!({})))
            .await;
        assert!(rig.sink.sent_to("main").iter().all(|e| e.kind != "ERROR"));
    }

    #[tokio::test]
    async fn a_handler_error_becomes_an_error_for_the_request() {
        let rig = TestRig::new();
        let mut router = router_with(&rig);
        router.register(MessageType::GET_VERSION, |_ctx, _env| async {
            Err(HandlerError::from("boom"))
        });
        let router = Arc::new(router);
        router
            .handle("main", envelope("GET_VERSION", Some("r3"), json!({})))
            .await;
        let sent = rig.sink.sent_to("main");
        let error = sent.iter().find(|e| e.kind == "ERROR").unwrap();
        assert_eq!(
            error.payload,
            Some(json!({ "requestId": "r3", "error": "boom" }))
        );
    }

    #[tokio::test]
    async fn a_panicking_handler_still_answers_the_request() {
        let rig = TestRig::new();
        let mut router = router_with(&rig);
        router.register(MessageType::GET_VERSION, |_ctx, _env| async {
            panic!("kaboom");
        });
        let router = Arc::new(router);
        router
            .handle("main", envelope("GET_VERSION", Some("r4"), json!({})))
            .await;
        let sent = rig.sink.sent_to("main");
        assert!(sent
            .iter()
            .any(|e| e.kind == "ERROR" && e.request_id.as_deref() == Some("r4")));
    }

    // BRIDGE_READY was the WebSocket server's "you are connected" push; nothing subscribes to it in
    // the app (PARITY.md lists it as dropped), so a window's first message sends nothing back.
    #[tokio::test]
    async fn the_first_message_connects_the_window_and_sends_nothing_back() {
        let rig = TestRig::new();
        let mut router = router_with(&rig);
        router.register(MessageType::CLIENT_INFO, |_c, _e| async { Ok(()) });
        let router = Arc::new(router);
        router
            .handle("w1", envelope("CLIENT_INFO", None, json!({})))
            .await;
        router
            .handle("w1", envelope("CLIENT_INFO", None, json!({})))
            .await;

        assert!(rig.services.connections.contains("w1"));
        assert_eq!(rig.services.connections.count(), 1);
        assert!(rig.sink.sent_to("w1").is_empty());

        router.disconnect("w1");
        assert!(!rig.services.connections.contains("w1"));
    }

    #[tokio::test]
    async fn receive_connects_the_window_and_sends_nothing_back_either() {
        let rig = TestRig::new();
        let mut router = router_with(&rig);
        router.register(MessageType::CLIENT_INFO, |_c, _e| async { Ok(()) });
        let router = Arc::new(router);
        router.receive("w1", envelope("CLIENT_INFO", None, json!({})));
        assert!(rig.services.connections.contains("w1"));
        sleep_ms(100).await;
        assert!(rig.sink.sent_to("w1").is_empty());
    }

    #[tokio::test]
    async fn ack_helpers_put_the_request_id_first_and_drop_it_when_absent() {
        let rig = TestRig::new();
        let ctx = Ctx {
            connection: "main".into(),
            services: rig.services.clone(),
            replies: None,
        };
        let with_id = Envelope::from_value(json!({ "type": "X", "requestId": "abc" })).unwrap();
        let without = Envelope::from_value(json!({ "type": "X" })).unwrap();
        let mut fields = Map::new();
        fields.insert("status".into(), json!("ok"));
        ctx.ack(&with_id, fields.clone());
        ctx.ack(&without, fields);

        let sent = rig.sink.sent_to("main");
        assert_eq!(sent[0].kind, "ACK");
        assert_eq!(sent[0].request_id.as_deref(), Some("abc"));
        assert_eq!(
            serde_json::to_string(sent[0].payload.as_ref().unwrap()).unwrap(),
            r#"{"requestId":"abc","status":"ok"}"#
        );
        assert_eq!(sent[1].request_id, None);
        assert_eq!(sent[1].payload, Some(json!({ "status": "ok" })));
    }

    #[tokio::test]
    async fn receive_runs_handlers_on_their_own_tasks_and_control_messages_skip_the_queue() {
        let rig = TestRig::new();
        let started = Arc::new(AtomicUsize::new(0));
        let mut router = router_with(&rig);
        let blocking = started.clone();
        // Ordinary messages hold their slot until released.
        router.register(MessageType::GET_VERSION, move |_c, _e| {
            let blocking = blocking.clone();
            async move {
                blocking.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(600)).await;
                Ok(())
            }
        });
        let control = started.clone();
        router.register(MessageType::TOOL_RESPONSE, move |_c, _e| {
            let control = control.clone();
            async move {
                control.fetch_add(1000, Ordering::SeqCst);
                Ok(())
            }
        });
        let router = Arc::new(router);
        for _ in 0..CONCURRENCY_PER_CONNECTION + 4 {
            router.receive("w", envelope("GET_VERSION", None, json!({})));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        // Only the first CONCURRENCY_PER_CONNECTION have started.
        assert_eq!(started.load(Ordering::SeqCst), CONCURRENCY_PER_CONNECTION);
        // A control message is not stuck behind the full slots.
        router.receive("w", envelope("TOOL_RESPONSE", None, json!({})));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            started.load(Ordering::SeqCst),
            CONCURRENCY_PER_CONNECTION + 1000
        );
        // The queued ones run once slots free up.
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(
            started.load(Ordering::SeqCst),
            CONCURRENCY_PER_CONNECTION + 4 + 1000
        );
    }

    // `request-flow.test.ts`: "bounds active work and drains already-read requests in order". The
    // 16 that start at once may begin in any order on a multi-threaded runtime; the ones that waited
    // are handed their slots strictly first-in, first-out, one per slot that frees up.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn waiting_messages_start_first_in_first_out_as_slots_free_up() {
        let rig = TestRig::new();
        let g = gated(&rig);
        let total = CONCURRENCY_PER_CONNECTION as u64 + 8;
        for n in 0..total {
            g.send("w", n);
        }
        wait_until("the first slots to fill", || {
            g.started().len() == CONCURRENCY_PER_CONNECTION
        })
        .await;
        let mut first = g.started();
        first.sort_unstable();
        assert_eq!(
            first,
            (0..CONCURRENCY_PER_CONNECTION as u64).collect::<Vec<_>>()
        );

        for (i, expected) in (CONCURRENCY_PER_CONNECTION as u64..total).enumerate() {
            g.gate.add_permits(1);
            let want = CONCURRENCY_PER_CONNECTION + i + 1;
            wait_until("the next waiting message to start", || {
                g.started().len() == want
            })
            .await;
            assert_eq!(*g.started().last().unwrap(), expected, "slot {i}");
        }
        assert_eq!(
            g.started()[CONCURRENCY_PER_CONNECTION..].to_vec(),
            (CONCURRENCY_PER_CONNECTION as u64..total).collect::<Vec<_>>()
        );
    }

    // A message that arrives while others wait keeps its place behind them, even at the moment a
    // slot is about to free up. (Current-thread runtime: nothing runs between the calls below, so
    // the order is exact, first 16 included.)
    #[tokio::test]
    async fn a_new_message_queues_behind_the_ones_already_waiting() {
        let rig = TestRig::new();
        let g = gated(&rig);
        let full = CONCURRENCY_PER_CONNECTION as u64;
        for n in 0..full + 1 {
            g.send("w", n); // the last one waits for a slot
        }
        wait_until("slots to fill", || g.started().len() == full as usize).await;
        assert_eq!(g.started(), (0..full).collect::<Vec<_>>());

        g.gate.add_permits(1);
        g.send("w", full + 1); // arrives before the freed slot is noticed
        wait_until("the waiting message to take the slot", || {
            g.started().len() == full as usize + 1
        })
        .await;
        sleep_ms(100).await;
        assert_eq!(g.started().last(), Some(&full), "{:?}", g.started());
        assert_eq!(g.started().len(), full as usize + 1);

        g.gate.add_permits(1);
        wait_until("the newcomer to start", || {
            g.started().len() == full as usize + 2
        })
        .await;
        assert_eq!(g.started().last(), Some(&(full + 1)));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn each_window_has_its_own_slots() {
        let rig = TestRig::new();
        let g = gated(&rig);
        for n in 0..CONCURRENCY_PER_CONNECTION as u64 + 3 {
            g.send("a", n);
        }
        g.send("b", 1000);
        wait_until("b to start beside a full a", || g.started().contains(&1000)).await;
        assert_eq!(g.started().len(), CONCURRENCY_PER_CONNECTION + 1);
    }

    // `dispose()`: "discards queued work only on connection disposal".
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn disconnecting_discards_the_windows_queued_work() {
        let rig = TestRig::new();
        let g = gated(&rig);
        let full = CONCURRENCY_PER_CONNECTION as u64;
        for n in 0..full + 5 {
            g.send("w", n);
        }
        g.send("other", 500);
        wait_until("slots to fill", || {
            g.started().len() == CONCURRENCY_PER_CONNECTION + 1
        })
        .await;

        g.router.disconnect("w");
        g.gate.add_permits(64); // let everything that holds a slot finish and free it
        sleep_ms(300).await;

        let started = g.started();
        assert_eq!(
            started.iter().filter(|n| **n < 100).count(),
            CONCURRENCY_PER_CONNECTION,
            "only the handlers that had started: {started:?}"
        );
        assert!(!started.iter().any(|n| (full..full + 5).contains(n)));
        // The other window was not touched.
        assert!(rig.services.connections.contains("other"));
        assert!(!rig.services.connections.contains("w"));
    }

    // A message that arrives after the window went away starts nothing - and a window that
    // disconnected is not connected again by it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn handle_does_not_bring_back_a_connection_that_has_disconnected() {
        let rig = TestRig::new();
        let mut router = router_with(&rig);
        router.register(MessageType::CLIENT_INFO, |_c, _e| async { Ok(()) });
        let router = Arc::new(router);
        router
            .handle("w", envelope("CLIENT_INFO", None, json!({})))
            .await;
        assert!(rig.services.connections.contains("w"));
        router.disconnect("w");
        assert!(!rig.services.connections.contains("w"));

        router
            .handle("w", envelope("CLIENT_INFO", None, json!({})))
            .await;
        assert!(
            !rig.services.connections.contains("w"),
            "the window is gone for good"
        );
        // ... and a request to it is not answered into the void either.
        router
            .handle("w", envelope("NOT_A_TYPE", Some("r"), json!({})))
            .await;
        assert!(rig.sink.sent_to("w").is_empty());
    }

    // The same label can belong to a new window later: its own first message starts it over.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_new_window_with_the_same_label_starts_over() {
        let rig = TestRig::new();
        let g = gated(&rig);
        g.send("w", 1);
        wait_until("the first window's handler", || g.started() == vec![1]).await;
        g.router.disconnect("w");
        assert!(!rig.services.connections.contains("w"));

        g.send("w", 2);
        assert!(rig.services.connections.contains("w"));
        wait_until("the new window's handler", || g.started() == vec![1, 2]).await;
    }

    // The scenario the review named: a handler that would register project watches, queued behind a
    // full window, must not start once the window is gone.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_handler_that_would_start_after_its_window_is_gone_registers_no_watches() {
        let rig = TestRig::new();
        let project = rig.project_dir("p1");
        let g = gated(&rig);
        for n in 0..CONCURRENCY_PER_CONNECTION as u64 {
            g.send("w", n);
        }
        wait_until("slots to fill", || {
            g.started().len() == CONCURRENCY_PER_CONNECTION
        })
        .await;
        // GET_SETTINGS with a project registers that project's watches - when it runs.
        g.router.receive(
            "w",
            envelope("GET_SETTINGS", Some("r"), json!({ "workingDir": project })),
        );

        g.router.disconnect("w");
        g.gate.add_permits(64);
        sleep_ms(300).await;

        assert_eq!(rig.services.watcher.watch_count(), 0);
        assert!(!rig.services.connections.contains("w"));
        assert!(
            rig.sink.sent_to("w").iter().all(|e| e.kind != "ACK"),
            "the discarded request is not answered"
        );
    }

    // The window can also go away while a handler is already running; what that handler registers
    // afterwards is refused rather than left behind.
    #[tokio::test]
    async fn watching_a_project_for_a_window_that_is_gone_registers_nothing() {
        let rig = TestRig::new();
        let project = rig.project_dir("p1");

        rig.services.watch_project("never-connected", &project);
        assert_eq!(rig.services.watcher.watch_count(), 0);

        let router = rig.router();
        router
            .handle("w", envelope("CLIENT_INFO", None, json!({})))
            .await;
        rig.services.watch_project("w", &project);
        assert!(rig.services.watcher.watch_count() > 0);
        router.disconnect("w");
        assert_eq!(rig.services.watcher.watch_count(), 0);
        rig.services.watch_project("w", &project);
        assert_eq!(rig.services.watcher.watch_count(), 0);
    }

    // Dropping a runtime drops the tasks it still holds, handlers that wait on a full window
    // included. Releasing a slot starts the next waiting message, and a runtime that is shutting
    // down drops that new task on the spot, which releases its slot in turn. That chain used to
    // re-lock the window's state on the same thread and hang the shutdown.
    #[test]
    fn dropping_the_runtime_with_work_in_flight_and_waiting_does_not_deadlock() {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let rig = TestRig::new();
                let g = gated(&rig);
                for n in 0..CONCURRENCY_PER_CONNECTION as u64 + 5 {
                    g.send("w", n);
                }
                wait_until("slots to fill", || {
                    g.started().len() == CONCURRENCY_PER_CONNECTION
                })
                .await;
            });
            drop(runtime);
            let _ = done.send(());
        });
        finished
            .recv_timeout(Duration::from_secs(30))
            .expect("the runtime shut down");
    }

    #[test]
    fn the_messages_that_skip_the_queue_are_named_by_their_message_type() {
        let expected = [
            MessageType::CANCEL_NATIVE_TASK,
            MessageType::ANSWER_NATIVE_TASK_PERMISSION,
            MessageType::CANCEL_NATIVE_MCP_DISCOVERY,
            MessageType::TOOL_RESPONSE,
            MessageType::STOP_SESSION,
            MessageType::INTERRUPT_WITH_QUEUED_TASK,
            MessageType::SUBMIT_MCP_OAUTH_CALLBACK_URL,
            MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
        ];
        for kind in expected {
            assert!(is_control(kind.as_str()), "{kind}");
        }
        assert!(!is_control("GET_SETTINGS"));
        assert!(!is_control("tool_response"));
        assert_eq!(CONTROL_MESSAGES, expected.as_slice());
    }
}
