use super::*;
use crate::office::OfficeUpdate;
use crate::paths::Paths;
use crate::testing::TestRig;
use std::sync::Mutex as StdMutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

/// A stand-in office server with a chat: a presence answers an empty room, `/v1/chat` keeps the line
/// (`fast` is refused as too fast), `/v1/chat/wait` answers what came after the client's id (with no
/// id, the lines kept when it asks for `recent`) or holds until something comes. With `chat` false it
/// is a server from before chat: 404 for both.
pub(crate) struct FakeChat {
    pub(crate) url: String,
    state: Arc<StdMutex<FakeState>>,
    said: Arc<Notify>,
}

struct FakeState {
    next: u64,
    room: u64,
    messages: Vec<Value>,
    seen: Vec<(String, Value)>,
}

impl FakeChat {
    pub(crate) async fn start(chat: bool) -> FakeChat {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(StdMutex::new(FakeState {
            next: 100,
            room: 0,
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

    /// A song was put on: the waits held are told that the room changed.
    fn room_changes(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.room = state.next;
            state.next += 1;
        }
        self.said.notify_waiters();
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
        "/v1/interact" if chat && body["target"] == "busy" => (
            429,
            json!({ "protocol": 1, "error": "at most 4 interactions in 30 seconds", "code": "tooFast" }),
        ),
        "/v1/interact" if chat => {
            let mut state = state.lock().unwrap();
            let interaction = json!({
                "id": state.next, "user": body["user"], "kind": body["kind"],
                "target": body["target"], "at": 9, "later": "kept",
            });
            state.next += 1;
            state.messages.push(interaction.clone());
            drop(state);
            said.notify_waiters();
            (200, json!({ "protocol": 1, "interaction": interaction }))
        }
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
                let (messages, newest, room) = {
                    let state = state.lock().unwrap();
                    let messages: Vec<Value> = match after {
                        None if body["recent"] == true => state
                            .messages
                            .iter()
                            .filter(|m| m["text"].is_string())
                            .cloned()
                            .collect(),
                        None => Vec::new(),
                        Some(after) => state
                            .messages
                            .iter()
                            .filter(|m| m["id"].as_u64().unwrap() > after)
                            .cloned()
                            .collect(),
                    };
                    let room = after.is_some_and(|after| state.room > after);
                    (messages, state.next - 1, room)
                };
                if after.is_none()
                    || !messages.is_empty()
                    || room
                    || tokio::time::timeout_at(until, woken).await.is_err()
                {
                    break (
                        200,
                        json!({ "protocol": 1, "messages": messages, "newest": newest, "room": room }),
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

#[test]
fn an_interaction_names_a_kind_and_a_target_the_way_the_server_takes_them() {
    assert_eq!(checked_interaction("watch", "window.2"), Ok(()));
    assert_eq!(checked_interaction("water", "item.17"), Ok(()));
    for (kind, target) in [
        ("", "cooler"),
        ("Watch", "cooler"),
        ("2watch", "cooler"),
        ("watch.out", "cooler"),
        (&"w".repeat(25), "cooler"),
    ] {
        assert!(
            checked_interaction(kind, target)
                .unwrap_err()
                .starts_with("kind"),
            "{kind:?} was taken"
        );
    }
    for target in ["", "Window 2", "window-2", &"x".repeat(49)] {
        assert!(
            checked_interaction("drink", target)
                .unwrap_err()
                .starts_with("target"),
            "{target:?} was taken"
        );
    }
}

#[tokio::test]
async fn an_interaction_goes_to_the_server_and_comes_back_as_it_keeps_it() {
    let server = FakeChat::start(true).await;
    let dir = tempfile::tempdir().unwrap();
    let office = Office::new(&Paths::new(dir.path()), "9.9.9");
    let early = office.interact("drink", "cooler").await.unwrap_err();
    assert!(early.contains("not connected"), "{early}");
    assert!(server.seen("/v1/interact").is_empty());

    connect(&office, &server.url).await;
    let interaction = office.interact("drink", "cooler").await.unwrap().unwrap();
    assert_eq!(interaction["kind"], "drink");
    assert_eq!(interaction["target"], "cooler");
    assert_eq!(interaction["later"], "kept", "as the server sent it");
    // Only who and what: nothing about chats, files or models.
    let sent = &server.seen("/v1/interact")[0];
    let mut keys: Vec<&str> = sent
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "kind", "protocol", "target", "user"]);
    assert_eq!(sent["install"], server.seen("/v1/presence")[0]["install"]);

    let refused = office.interact("drink", "busy").await.unwrap().unwrap_err();
    assert_eq!(refused.code, "tooFast");

    let old = FakeChat::start(false).await;
    connect(&office, &old.url).await;
    let refused = office
        .interact("watch", "window.0")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, NO_INTERACTIONS);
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
    assert!(
        chat.renew("main", true, true),
        "the first lease starts the loop"
    );
    assert!(
        !chat.renew("phone", true, true),
        "a running loop is not started twice"
    );
    assert!(!chat.start(), "nor by the office's own loop");
    assert!(chat.lock().alive());
    chat.end("phone");
    assert!(chat.lock().alive(), "the window's lease is still alive");

    tokio::time::advance(LEASE - Duration::from_secs(1)).await;
    assert!(chat.lock().alive());
    chat.renew("main", true, true);
    tokio::time::advance(LEASE - Duration::from_secs(1)).await;
    assert!(chat.lock().alive(), "the renewal moved the lapse");
    tokio::time::advance(Duration::from_secs(2)).await;
    assert!(!chat.lock().alive(), "lapsed");
    chat.renew("main", true, true);
    chat.end("main");
    assert!(!chat.lock().alive(), "ended at once");
    // The loop runs on without a lease: it is never started again.
    assert!(!chat.renew("main", true, true));
}

#[tokio::test(start_paused = true)]
async fn lines_heard_while_no_page_is_in_view_are_unread_until_one_is() {
    const NOW: u64 = 1;
    let chat = Chat::default();
    let target = Target {
        url: "http://a".into(),
        user: "me".into(),
        install: "i".into(),
    };
    let line = |id: u64, user: &str| json!({ "id": id, "user": user, "text": "x", "at": 1 });
    // What the server kept from before is history, not news.
    assert!(chat
        .hear(&target, &[line(1, "can")], "me", false, NOW)
        .is_empty());
    assert_eq!(chat.unread(Some(&target), NOW), 0);
    let act = json!({ "id": 4, "user": "can", "kind": "drink", "target": "cooler", "at": 2 });
    let unseen = chat.hear(
        &target,
        &[line(1, "can"), line(2, "can"), line(3, "me"), act],
        "me",
        true,
        NOW,
    );
    // 1 was heard before, 3 is the user's own and 4 is an interaction, which is not kept.
    assert_eq!(unseen, vec![line(2, "can")]);
    assert_eq!(chat.unread(Some(&target), NOW), 1);
    assert_eq!(
        chat.history(Some(&target), NOW),
        vec![line(1, "can"), line(2, "can"), line(3, "me")]
    );

    // A page in view: read, and what comes now is not unread.
    chat.renew("main", true, true);
    assert!(chat.mark_read());
    assert!(!chat.mark_read());
    assert_eq!(
        chat.hear(&target, &[line(5, "can")], "me", true, NOW),
        vec![line(5, "can")]
    );
    assert_eq!(chat.unread(Some(&target), NOW), 0);
    // The lease lapses: unread again.
    tokio::time::advance(LEASE + Duration::from_secs(1)).await;
    assert_eq!(
        chat.hear(&target, &[line(6, "can")], "me", true, NOW).len(),
        1
    );

    // Another server knows nothing of this one, and moving there forgets it.
    let other = Target {
        url: "http://b".into(),
        ..target.clone()
    };
    assert_eq!(chat.unread(Some(&other), NOW), 0);
    assert!(chat.history(Some(&other), NOW).is_empty());
    assert!(!chat.keep_history_for(Some(&target)));
    assert!(chat.keep_history_for(Some(&other)));
    assert!(chat.history(Some(&target), NOW).is_empty());
    assert_eq!(chat.unread(Some(&target), NOW), 0);

    // At most HISTORY lines, the newest.
    let many: Vec<Value> = (100..100 + HISTORY as u64 + 5)
        .map(|id| line(id, "can"))
        .collect();
    chat.hear(&other, &many, "me", false, NOW);
    let kept = chat.history(Some(&other), NOW);
    assert_eq!(kept.len(), HISTORY);
    assert_eq!(kept[0]["id"], 105);
}

#[test]
fn a_line_leaves_the_history_half_an_hour_after_it_was_said_and_its_unread_with_it() {
    const SAID: u64 = 1_800_000_000_000;
    let chat = Chat::default();
    let target = Target {
        url: "http://a".into(),
        user: "me".into(),
        install: "i".into(),
    };
    let line =
        |id: u64, user: &str, at: u64| json!({ "id": id, "user": user, "text": "x", "at": at });
    // An app left open overnight: what was said yesterday is not heard as history today.
    assert!(chat
        .hear(
            &target,
            &[line(1, "can", SAID - KEEP_MS - 1)],
            "me",
            true,
            SAID
        )
        .is_empty());
    assert!(chat.history(Some(&target), SAID).is_empty());

    let first = line(2, "can", SAID);
    let mine = line(3, "me", SAID + 60_000);
    let second = line(4, "can", SAID + 120_000);
    let unseen = chat.hear(
        &target,
        &[first.clone(), mine.clone(), second.clone()],
        "me",
        true,
        SAID + 120_000,
    );
    assert_eq!(unseen, vec![first.clone(), second.clone()]);
    assert_eq!(chat.unread(Some(&target), SAID + 120_000), 2);

    // Kept for the whole half hour after it was said.
    assert_eq!(
        chat.history(Some(&target), SAID + KEEP_MS),
        vec![first, mine.clone(), second.clone()]
    );
    // Then gone, and no longer unread either.
    let later = SAID + KEEP_MS + 1;
    assert_eq!(chat.unread(Some(&target), later), 1);
    assert_eq!(chat.history(Some(&target), later), vec![mine, second]);
    // Everything gone by the next morning, the unread count with it.
    let morning = SAID + 12 * 60 * 60 * 1000;
    assert_eq!(chat.unread(Some(&target), morning), 0);
    assert!(chat.history(Some(&target), morning).is_empty());
}

#[test]
fn a_mention_is_an_at_sign_before_the_login_or_the_name() {
    let names = ["bkader", "Birkan Kader", "Birkan"];
    let mentions = |text: &str, names: &[&str]| super::mentions(text, names, &[]);
    assert!(mentions("@bkader bakar mısın", &names));
    assert!(mentions("selam @Birkan, toplantı başladı", &names));
    assert!(mentions("@birkan kader geldin mi", &names));
    assert!(mentions("bitti mi @BKADER?", &names));
    assert!(!mentions("birkan selam", &names), "no @");
    assert!(!mentions("@birkanx", &names), "another word");
    assert!(!mentions("@can", &names));
    assert!(!mentions("@", &names));
    // An empty name names nobody.
    assert!(!mentions("@ selam", &["", " ", ""]));
}

#[test]
fn a_longer_name_of_someone_else_is_theirs() {
    let me = ["can1", "Can Demir", "Can"];
    let others = ["can2".to_owned(), "Can Demirel".into(), "Can Ak".into()];
    assert!(mentions("@Can Demir gelir misin", &me, &others));
    assert!(mentions("@can gelir misin", &me, &others), "every Can");
    assert!(!mentions("@Can Ak gelir misin", &me, &others));
    assert!(!mentions("@Can Demirel", &me, &others));
    assert!(!mentions("@can2", &me, &others));
    assert!(mentions("@Can Ak ve @Can Demir", &me, &others));
    // The Turkish i's are one letter.
    assert!(mentions("@irem", &["İrem"], &[]));
    assert!(mentions("@İREM IŞIK", &["İrem Işık"], &[]));
}

#[tokio::test(start_paused = true)]
async fn a_mention_counts_until_it_is_read_and_is_told_while_no_office_page_has_the_focus() {
    const NOW: u64 = 1_800_000_000_000;
    let chat = Chat::default();
    let target = Target {
        url: "http://a".into(),
        user: "me".into(),
        install: "i".into(),
    };
    let count = |now: u64| chat.mentions(Some(&target), now);
    let hear = |id: u64| {
        let line = json!({ "id": id, "user": "can", "text": "@me", "at": NOW });
        chat.hear(&target, &[line], "me", true, NOW);
        chat.note_mentions(&target, [id])
    };
    assert!(hear(1), "no page at all");
    chat.renew("main", false, true);
    assert!(hear(2), "a page behind another window");
    assert_eq!(count(NOW), 2);
    chat.renew("main", true, false);
    assert!(!hear(3), "the room is in front of the user");
    assert_eq!(count(NOW), 3, "and counts until the lines are opened");
    assert!(chat.mark_mentions_read());
    assert!(!chat.mark_mentions_read());
    chat.renew("main", true, true);
    assert!(!hear(4));
    assert_eq!(count(NOW), 0, "read as it came");
    // It leaves with its line.
    chat.end("main");
    assert!(hear(5));
    assert_eq!(count(NOW), 1);
    assert_eq!(count(NOW + KEEP_MS + 1), 0);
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
async fn a_changed_room_is_asked_for_at_once() {
    let server = FakeChat::start(true).await;
    let rig = TestRig::new();
    connect(&rig.services.office, &server.url).await;
    let running = tokio::spawn(crate::office::run(Arc::clone(&rig.services)));
    eventually("a wait from the newest id", || {
        server.seen("/v1/chat/wait").len() >= 2
    })
    .await;
    let before = server.seen("/v1/presence").len();
    server.room_changes();
    // Well before the next presence, which is 15 seconds away.
    eventually("a presence", || server.seen("/v1/presence").len() > before).await;
    running.abort();
}

#[tokio::test]
async fn what_is_said_goes_to_every_window_as_the_server_sent_it_page_or_not() {
    let server = FakeChat::start(true).await;
    let rig = TestRig::new();
    let office = &rig.services.office;
    connect(office, &server.url).await;
    let before = server.someone_says("said before the app listened");

    // No window shows the Office page: the office's own loop listens all the same.
    office.start_chat(&rig.services);
    // The first wait names no id and asks for what the server still keeps, as history.
    eventually("the first wait", || {
        !server.seen("/v1/chat/wait").is_empty()
    })
    .await;
    let first = &server.seen("/v1/chat/wait")[0];
    assert_eq!(first["after"], Value::Null);
    assert_eq!(first["recent"], true);
    assert_eq!(first["user"], json!(office.id));
    eventually("the second wait", || {
        server.seen("/v1/chat/wait").len() >= 2
    })
    .await;
    let second = &server.seen("/v1/chat/wait")[1];
    assert_eq!(second["after"], before["id"]);
    assert_eq!(second["recent"], false);
    let chat_pushes = || {
        rig.sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "OFFICE_CHAT")
            .map(|e| e.payload.unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        chat_pushes(),
        vec![json!({ "messages": [before], "recent": true })]
    );
    assert_eq!(office.chat_history(), vec![before.clone()]);
    assert_eq!(office.view()["chatUnread"], 0, "history is not news");
    assert_eq!(office.view()["chat"], "available");

    // A line comes while no page is in view: every window gets it, and it is unread.
    let said = server.someone_says("merhaba");
    eventually("OFFICE_CHAT", || chat_pushes().len() == 2).await;
    assert_eq!(chat_pushes()[1], json!({ "messages": [said] }));
    eventually("unread", || office.view()["chatUnread"] == 1).await;
    let changed = |unread: u64| {
        rig.sink.broadcasts().iter().any(|e| {
            e.kind == "OFFICE_CHANGED" && e.payload.as_ref().unwrap()["chatUnread"] == unread
        })
    };
    assert!(changed(1), "every window learns of it");
    let notifications = || {
        rig.host
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                crate::testing::HostCall::ShowNotification(title, body, _) => Some((title, body)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(notifications().is_empty(), "no one named the user");

    // A line that names the user is also an OS notification, with who said it.
    let mention = format!("@{} toplantı başladı", office.id);
    server.someone_says(&mention);
    eventually("the mention", || !notifications().is_empty()).await;
    assert_eq!(
        notifications(),
        vec![("@ can sizi ofiste etiketledi".to_owned(), mention.clone())]
    );
    assert_eq!(office.view()["chatUnread"], 2);
    assert_eq!(office.view()["chatMentions"], 1);
    let badges = || {
        rig.host
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                crate::testing::HostCall::ShowBadge(count) => Some(count),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(badges(), [1], "on the app's icon too");

    // The page opens with its recent lines closed: everything is read but the line that tagged the
    // user. With them open that one is read too, and what comes then is no notification.
    office.watch_chat(&rig.services, "main", true, false);
    assert_eq!(office.view()["chatUnread"], 0);
    assert_eq!(office.view()["chatMentions"], 1);
    assert!(changed(0));
    office.watch_chat(&rig.services, "main", true, true);
    assert_eq!(office.view()["chatMentions"], 0);
    assert_eq!(badges(), [1, 0]);
    let again = server.someone_says(&format!("@{} hâlâ orada mısın", office.id));
    eventually("the line in view", || {
        office
            .chat_history()
            .iter()
            .any(|line| line["id"] == again["id"])
    })
    .await;
    assert_eq!(office.view()["chatUnread"], 0);
    assert_eq!(office.view()["chatMentions"], 0);
    assert_eq!(notifications().len(), 1);
    // The user's own line and an interaction: the line is kept once, the interaction not at all.
    office.say("geliyorum").await.unwrap().unwrap();
    office.interact("drink", "cooler").await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let history = office.chat_history();
    let texts: Vec<&str> = history
        .iter()
        .map(|line| line["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "said before the app listened",
            "merhaba",
            mention.as_str(),
            &format!("@{} hâlâ orada mısın", office.id),
            "geliyorum"
        ]
    );
    assert_eq!(history[0]["later"]["kept"], true, "as the server sent it");

    // The office is turned off: nothing is listened to and what was heard is forgotten.
    office.unwatch_chat("main");
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert!(office.chat_history().is_empty());
    eventually("the history to be forgotten", || {
        office.chat.lock().history.is_none()
    })
    .await;
    let waits = server.seen("/v1/chat/wait").len();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(server.seen("/v1/chat/wait").len(), waits);
}
