use super::*;
use crate::office::OfficeUpdate;
use crate::paths::Paths;
use crate::testing::TestRig;
use std::sync::Mutex as StdMutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A stand-in office server with a chat: a presence answers an empty room, `/v1/chat` keeps the line
/// (`fast` is refused as too fast), `/v1/chat/wait` answers what came after the client's id or holds
/// until something comes. With `chat` false it is a server from before chat: 404 for both.
pub(crate) struct FakeChat {
    pub(crate) url: String,
    state: Arc<StdMutex<FakeState>>,
    said: Arc<Notify>,
}

struct FakeState {
    next: u64,
    messages: Vec<Value>,
    seen: Vec<(String, Value)>,
}

impl FakeChat {
    pub(crate) async fn start(chat: bool) -> FakeChat {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(StdMutex::new(FakeState {
            next: 100,
            messages: Vec::new(),
            seen: Vec::new(),
        }));
        let said = Arc::new(Notify::new());
        let (serving, waking) = (Arc::clone(&state), Arc::clone(&said));
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (state, said) = (Arc::clone(&serving), Arc::clone(&waking));
                tokio::spawn(async move { answer(socket, chat, state, said).await });
            }
        });
        FakeChat { url, state, said }
    }

    /// Someone else says `text`, with a field this app does not know.
    pub(crate) fn someone_says(&self, text: &str) -> Value {
        let message = {
            let mut state = self.state.lock().unwrap();
            let message = json!({ "id": state.next, "user": "can", "text": text, "at": 5, "later": {"kept": true} });
            state.next += 1;
            state.messages.push(message.clone());
            message
        };
        self.said.notify_waiters();
        message
    }

    pub(crate) fn seen(&self, path: &str) -> Vec<Value> {
        let state = self.state.lock().unwrap();
        state
            .seen
            .iter()
            .filter(|(seen, _)| seen == path)
            .map(|(_, body)| body.clone())
            .collect()
    }
}

async fn answer(
    mut socket: TcpStream,
    chat: bool,
    state: Arc<StdMutex<FakeState>>,
    said: Arc<Notify>,
) {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];
    let (head_end, length) = loop {
        let n = socket.read(&mut buffer).await.unwrap_or(0);
        if n == 0 {
            return;
        }
        bytes.extend_from_slice(&buffer[..n]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            break (end + 4, length);
        }
    };
    while bytes.len() < head_end + length {
        let n = socket.read(&mut buffer).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
    let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
    let body: Value = serde_json::from_slice(&bytes[head_end..]).unwrap_or(Value::Null);
    state
        .lock()
        .unwrap()
        .seen
        .push((path.clone(), body.clone()));
    let (status, text) = match path.as_str() {
        "/v1/presence" => (
            200,
            json!({ "protocol": 1, "now": 1, "every": 20, "people": [], "leaderboard": {} }),
        ),
        "/v1/chat" | "/v1/chat/wait" if !chat => (404, json!({ "error": "not found" })),
        "/v1/chat" if body["text"] == "fast" => (
            429,
            json!({ "protocol": 1, "error": "at most 5 messages in 10 seconds", "code": "tooFast" }),
        ),
        "/v1/chat" => {
            let mut state = state.lock().unwrap();
            let message =
                json!({ "id": state.next, "user": body["user"], "text": body["text"], "at": 7 });
            state.next += 1;
            state.messages.push(message.clone());
            drop(state);
            said.notify_waiters();
            (200, json!({ "protocol": 1, "message": message }))
        }
        "/v1/chat/wait" => {
            let after = body["after"].as_u64();
            let until = tokio::time::Instant::now() + Duration::from_millis(500);
            loop {
                let woken = said.notified();
                let (messages, newest) = {
                    let state = state.lock().unwrap();
                    let messages: Vec<Value> = match after {
                        None => Vec::new(),
                        Some(after) => state
                            .messages
                            .iter()
                            .filter(|m| m["id"].as_u64().unwrap() > after)
                            .cloned()
                            .collect(),
                    };
                    (messages, state.next - 1)
                };
                if after.is_none()
                    || !messages.is_empty()
                    || tokio::time::timeout_at(until, woken).await.is_err()
                {
                    break (
                        200,
                        json!({ "protocol": 1, "messages": messages, "newest": newest }),
                    );
                }
            }
        }
        _ => (404, json!({ "error": "not found" })),
    };
    let text = text.to_string();
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = socket.write_all(reply.as_bytes()).await;
}

/// Points `office` at `url` and has its first presence answered.
pub(crate) async fn connect(office: &Office, url: &str) {
    office
        .update(OfficeUpdate {
            url: Some(url.to_owned()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
}

/// Waits up to five seconds for `found` to hold.
async fn eventually(what: &str, found: impl Fn() -> bool) {
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while !found() {
        assert!(std::time::Instant::now() < until, "{what} did not happen");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[test]
fn a_line_is_trimmed_and_one_line_of_at_most_280_characters() {
    assert_eq!(checked_text("  merhaba  "), Ok("merhaba"));
    assert!(checked_text(&"ş".repeat(280)).is_ok());
    for bad in [
        "",
        "   ",
        "two\nlines",
        "a\rb",
        "tab\there",
        "line\u{2028}break",
    ] {
        assert!(checked_text(bad).is_err(), "{bad:?} was taken");
    }
    assert!(checked_text(&"ş".repeat(281)).unwrap_err().contains("280"));
}

#[tokio::test]
async fn a_line_goes_to_the_server_and_a_refusal_comes_back_with_its_code() {
    let server = FakeChat::start(true).await;
    let dir = tempfile::tempdir().unwrap();
    let office = Office::new(&Paths::new(dir.path()), "9.9.9");
    // Before the office is connected nothing is sent.
    let early = office.say("hello").await.unwrap_err();
    assert!(early.contains("not connected"), "{early}");
    assert!(server.seen("/v1/chat").is_empty());
    assert_eq!(office.view()["chat"], "unknown");

    connect(&office, &server.url).await;
    let message = office.say("hello").await.unwrap().unwrap();
    assert_eq!(message["text"], "hello");
    assert_eq!(message["user"], json!(office.id));
    assert_eq!(office.view()["chat"], "available");
    // Only who says it and what: nothing about chats, files or models.
    let sent = &server.seen("/v1/chat")[0];
    let mut keys: Vec<&str> = sent
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "protocol", "text", "user"]);
    assert_eq!(sent["install"], server.seen("/v1/presence")[0]["install"]);

    let refused = office.say("fast").await.unwrap().unwrap_err();
    assert_eq!(refused.code, "tooFast");
    assert!(refused.reason.contains("at most"));
}

#[tokio::test]
async fn a_server_from_before_chat_is_said_as_such() {
    let server = FakeChat::start(false).await;
    let dir = tempfile::tempdir().unwrap();
    let office = Office::new(&Paths::new(dir.path()), "9.9.9");
    connect(&office, &server.url).await;
    let refused = office.say("hello").await.unwrap().unwrap_err();
    assert_eq!(refused.code, NO_CHAT);
    assert_eq!(office.view()["chat"], "unsupported");
    // Another address has not been asked yet.
    office
        .update(OfficeUpdate {
            url: Some("http://127.0.0.1:9".into()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["chat"], "unknown");
}

#[tokio::test(start_paused = true)]
async fn a_lease_lapses_without_renewal_and_ends_at_once_when_asked() {
    let chat = Chat::default();
    assert!(chat.renew("main"), "the first lease starts the loop");
    assert!(!chat.renew("phone"), "a running loop is not started twice");
    assert!(!chat.renew("main"));
    assert!(chat.keep_running());
    chat.end("phone");
    assert!(chat.keep_running(), "the window's lease is still alive");

    tokio::time::advance(LEASE - Duration::from_secs(1)).await;
    assert!(chat.keep_running());
    assert!(!chat.renew("main"), "a renewal while the loop runs");
    tokio::time::advance(LEASE - Duration::from_secs(1)).await;
    assert!(chat.keep_running(), "the renewal moved the lapse");
    tokio::time::advance(Duration::from_secs(2)).await;
    assert!(!chat.keep_running(), "lapsed");
    // The loop marked itself stopped, so the next lease starts one again.
    assert!(chat.renew("main"));
    chat.end("main");
    assert!(!chat.keep_running());
}

#[test]
fn a_failure_waits_longer_each_time_up_to_half_a_minute() {
    assert_eq!(backoff(1), Duration::from_secs(2));
    assert_eq!(backoff(2), Duration::from_secs(4));
    assert_eq!(backoff(4), Duration::from_secs(16));
    assert_eq!(backoff(5), MAX_BACKOFF);
    assert_eq!(backoff(50), MAX_BACKOFF);
}

#[tokio::test]
async fn while_a_window_watches_what_is_said_goes_to_every_window_as_the_server_sent_it() {
    let server = FakeChat::start(true).await;
    let rig = TestRig::new();
    let office = &rig.services.office;
    connect(office, &server.url).await;
    let before = server.someone_says("said before the page opened");

    office.watch_chat(&rig.services, "main");
    // The first wait names no id, so what was said before is not replayed.
    eventually("the first wait", || {
        !server.seen("/v1/chat/wait").is_empty()
    })
    .await;
    let first = &server.seen("/v1/chat/wait")[0];
    assert_eq!(first["after"], Value::Null);
    assert_eq!(first["user"], json!(office.id));
    eventually("the second wait", || {
        server.seen("/v1/chat/wait").len() >= 2
    })
    .await;
    assert_eq!(server.seen("/v1/chat/wait")[1]["after"], before["id"]);

    let said = server.someone_says("merhaba");
    let chat_pushes = || {
        rig.sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "OFFICE_CHAT")
            .collect::<Vec<_>>()
    };
    eventually("OFFICE_CHAT", || !chat_pushes().is_empty()).await;
    let pushed = chat_pushes();
    assert_eq!(pushed.len(), 1);
    assert_eq!(
        pushed[0].payload.as_ref().unwrap()["messages"],
        json!([said])
    );
    assert_eq!(office.view()["chat"], "available");

    // The last lease ends: the loop stops and no wait follows.
    office.unwatch_chat("main");
    eventually("the loop to stop", || !office.chat.lock().running).await;
    let waits = server.seen("/v1/chat/wait").len();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(server.seen("/v1/chat/wait").len(), waits);
}
