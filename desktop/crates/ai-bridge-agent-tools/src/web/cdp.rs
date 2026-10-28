//! One DevTools WebSocket: numbered commands and their answers, and events.
//!
//! Ports the `Cdp` class of `backend/src/agent-tools/web/browser.ts` over `tokio-tungstenite`
//! instead of `ws`. The protocol is the browser's own documented Chrome DevTools Protocol.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, Mutex as AsyncMutex};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// An event handler: the event's `params` and the `sessionId` it came on.
pub type Listener = Arc<dyn Fn(&Value, Option<&str>) + Send + Sync>;

type Sink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;

type Waiter = oneshot::Sender<Result<Value, String>>;

pub struct Cdp {
    sink: AsyncMutex<Sink>,
    next_id: AtomicU64,
    waiting: Mutex<HashMap<u64, Waiter>>,
    listeners: Mutex<Vec<(u64, String, Listener)>>,
    next_listener: AtomicU64,
    closed: Mutex<Option<String>>,
}

impl Cdp {
    /// Connects to the browser's DevTools WebSocket (`ws://127.0.0.1:<port>/devtools/browser/<id>`).
    pub async fn connect(endpoint: &str) -> Result<Arc<Cdp>, String> {
        // A full-page screenshot is a large message; the Node code allowed 512 MB.
        let config = WebSocketConfig::default()
            .max_message_size(Some(512 * 1024 * 1024))
            .max_frame_size(Some(512 * 1024 * 1024));
        let (stream, _) =
            tokio_tungstenite::connect_async_with_config(endpoint, Some(config), false)
                .await
                .map_err(|error| error.to_string())?;
        let (sink, mut reader) = stream.split();
        let cdp = Arc::new(Cdp {
            sink: AsyncMutex::new(sink),
            next_id: AtomicU64::new(0),
            waiting: Mutex::new(HashMap::new()),
            listeners: Mutex::new(Vec::new()),
            next_listener: AtomicU64::new(0),
            closed: Mutex::new(None),
        });
        let task = cdp.clone();
        tokio::spawn(async move {
            while let Some(message) = reader.next().await {
                match message {
                    Ok(Message::Text(text)) => task.receive(text.as_str()),
                    Ok(Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(error) => {
                        task.fail(error.to_string());
                        return;
                    }
                }
            }
            task.fail("The browser closed.".to_string());
        });
        Ok(cdp)
    }

    pub fn is_closed(&self) -> bool {
        self.closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    fn fail(&self, error: String) {
        let message = {
            let mut closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
            closed.get_or_insert(error).clone()
        };
        let waiting: Vec<Waiter> = self
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, w)| w)
            .collect();
        for waiter in waiting {
            let _ = waiter.send(Err(message.clone()));
        }
    }

    fn receive(&self, raw: &str) {
        let Ok(message) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        if let Some(id) = message.get("id").and_then(Value::as_u64) {
            let waiter = self
                .waiting
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            let Some(waiter) = waiter else { return };
            let answer = match message.get("error") {
                Some(error) if !error.is_null() => Err(error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()),
                _ => Ok(message
                    .get("result")
                    .filter(|r| !r.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}))),
            };
            let _ = waiter.send(answer);
            return;
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return;
        };
        let handlers: Vec<Listener> = self
            .listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, m, _)| m == method)
            .map(|(_, _, l)| l.clone())
            .collect();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let session = message.get("sessionId").and_then(Value::as_str);
        for handler in handlers {
            handler(&params, session);
        }
    }

    /// Take the next command number and wait for its answer. The connection is looked at after the
    /// waiter is in: [`Cdp::fail`] marks the connection closed and then answers every waiter, so a
    /// command registered before it is answered by it, and one registered after sees the mark here.
    /// Looking only before registering left a gap in which the answer never came and the command
    /// waited out its whole timeout.
    fn register(&self) -> Result<(u64, oneshot::Receiver<Result<Value, String>>), String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let closed = self
            .closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(error) = closed {
            self.waiting
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(error);
        }
        Ok((id, rx))
    }

    /// Sends a command and waits for its answer.
    pub async fn send(
        &self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<Value, String> {
        if let Some(error) = self
            .closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(error);
        }
        let (id, rx) = self.register()?;
        let mut command = Map::new();
        command.insert("id".to_string(), json!(id));
        command.insert("method".to_string(), json!(method));
        command.insert("params".to_string(), params);
        if let Some(session) = session_id {
            command.insert("sessionId".to_string(), json!(session));
        }
        let text = Value::Object(command).to_string();
        if let Err(error) = self.sink.lock().await.send(Message::text(text)).await {
            self.waiting
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(error.to_string());
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(self
                .closed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_else(|| "The browser closed.".to_string())),
            Err(_) => {
                self.waiting
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                Err(format!(
                    "{method} got no answer in {} s.",
                    (timeout.as_secs_f64()).round() as u64
                ))
            }
        }
    }

    /// Listens to an event until [`Cdp::off`] with the returned id.
    pub fn on(&self, method: &str, listener: Listener) -> u64 {
        let id = self.next_listener.fetch_add(1, Ordering::SeqCst) + 1;
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, method.to_string(), listener));
        id
    }

    pub fn off(&self, id: u64) {
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(l, _, _)| *l != id);
    }

    pub async fn close(&self) {
        let _ = self.sink.lock().await.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A WebSocket server standing in for the browser: answers `Test.echo` with its params, `Test.fail`
    /// with an error, `Test.silent` not at all, and sends an event for `Test.event`.
    async fn fake_browser() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let Ok(socket) = tokio_tungstenite::accept_async(stream).await else {
                        return;
                    };
                    let (mut sink, mut stream) = socket.split();
                    while let Some(Ok(Message::Text(text))) = stream.next().await {
                        let request: Value = serde_json::from_str(text.as_str()).unwrap();
                        let id = request["id"].clone();
                        let reply = match request["method"].as_str().unwrap() {
                            "Test.echo" => Some(
                                json!({"id": id, "result": {"echo": request["params"], "session": request["sessionId"]}}),
                            ),
                            "Test.empty" => Some(json!({"id": id})),
                            "Test.fail" => Some(
                                json!({"id": id, "error": {"code": -32000, "message": "No such thing"}}),
                            ),
                            "Test.event" => {
                                let event = json!({"method": "Test.happened", "params": {"n": 1}, "sessionId": "S1"});
                                sink.send(Message::text(event.to_string())).await.unwrap();
                                Some(json!({"id": id, "result": {}}))
                            }
                            "Test.hangup" => {
                                let _ = sink.close().await;
                                return;
                            }
                            _ => None,
                        };
                        if let Some(reply) = reply {
                            sink.send(Message::text(reply.to_string())).await.unwrap();
                        }
                    }
                });
            }
        });
        format!("ws://{address}/devtools/browser/test")
    }

    #[tokio::test]
    async fn sends_commands_and_matches_their_answers_by_id() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        let answer = cdp
            .send(
                "Test.echo",
                json!({"a": 1}),
                Some("S9"),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(answer, json!({"echo": {"a": 1}, "session": "S9"}));
        // An answer without a result is an empty object; an error answer is its message.
        assert_eq!(
            cdp.send("Test.empty", json!({}), None, Duration::from_secs(5))
                .await
                .unwrap(),
            json!({})
        );
        assert_eq!(
            cdp.send("Test.fail", json!({}), None, Duration::from_secs(5))
                .await
                .unwrap_err(),
            "No such thing"
        );
        // Several in flight at once.
        let (a, b) = tokio::join!(
            cdp.send("Test.echo", json!(1), None, Duration::from_secs(5)),
            cdp.send("Test.echo", json!(2), None, Duration::from_secs(5))
        );
        assert_eq!(a.unwrap()["echo"], 1);
        assert_eq!(b.unwrap()["echo"], 2);
    }

    #[tokio::test]
    async fn a_command_with_no_answer_times_out_with_the_nodes_wording() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        let error = cdp
            .send("Test.silent", json!({}), None, Duration::from_millis(50))
            .await
            .unwrap_err();
        assert_eq!(error, "Test.silent got no answer in 0 s.");
        let error = cdp
            .send("Test.silent", json!({}), None, Duration::from_millis(1500))
            .await
            .unwrap_err();
        assert_eq!(error, "Test.silent got no answer in 2 s.");
    }

    #[tokio::test]
    async fn delivers_events_to_listeners_until_they_are_removed() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        type Seen = Arc<Mutex<Vec<(Value, Option<String>)>>>;
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let id = cdp.on(
            "Test.happened",
            Arc::new(move |params, session| {
                sink.lock()
                    .unwrap()
                    .push((params.clone(), session.map(String::from)))
            }),
        );
        cdp.send("Test.event", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap();
        // The event was written before the answer, on the same connection.
        assert_eq!(
            *seen.lock().unwrap(),
            [(json!({"n": 1}), Some("S1".to_string()))]
        );
        cdp.off(id);
        cdp.send("Test.event", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_closed_connection_fails_what_is_waiting_and_everything_after() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        let error = cdp
            .send("Test.hangup", json!({}), None, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error, "The browser closed.");
        assert!(cdp.is_closed());
        assert_eq!(
            cdp.send("Test.echo", json!({}), None, Duration::from_secs(5))
                .await
                .unwrap_err(),
            "The browser closed."
        );
    }

    #[tokio::test]
    async fn connecting_to_nothing_is_an_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        assert!(Cdp::connect(&format!("ws://{address}/x")).await.is_err());
    }

    // `fail` marks the connection closed and then answers every waiter. A command that registered
    // after the answers were given used to wait for them for its whole timeout, though the
    // connection was long gone; it must be refused at once, with the connection's own error.
    #[tokio::test]
    async fn a_command_registered_after_the_connection_failed_is_refused_at_once() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        cdp.fail("The browser closed.".to_string());
        // `send` looks first; this is the step after it, taken by a command that got past the look
        // before the connection failed.
        let refused = cdp.register().unwrap_err();
        assert_eq!(refused, "The browser closed.");
        assert!(
            cdp.waiting.lock().unwrap().is_empty(),
            "the refused command left its waiter behind"
        );
        // And through `send`, which now answers without waiting for its timeout.
        let started = std::time::Instant::now();
        let error = cdp
            .send("Test.echo", json!({}), None, Duration::from_secs(30))
            .await
            .unwrap_err();
        assert_eq!(error, "The browser closed.");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_command_registered_before_the_connection_failed_is_answered_by_the_failure() {
        let cdp = Cdp::connect(&fake_browser().await).await.unwrap();
        let (_, answer) = cdp.register().unwrap();
        cdp.fail("The browser closed.".to_string());
        assert_eq!(answer.await.unwrap().unwrap_err(), "The browser closed.");
    }
}
