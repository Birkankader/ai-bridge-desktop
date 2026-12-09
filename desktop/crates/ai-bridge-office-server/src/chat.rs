//! The office's chat (docs/desktop/OFFICE.md, "Chat"): a line someone types shows as a speech bubble
//! over their figure for everyone in the room, and is gone a few seconds later.
//!
//! Chat lives in memory only. It is never written to `office.json` and its text is never logged: the
//! newest [`KEEP`] messages of the last [`KEEP_MS`] stay for the clients that come back for them, and
//! a restart forgets them all.
//!
//! `POST /v1/chat` takes one line. `POST /v1/chat/wait` is a long poll: it answers at once with what
//! came after the id the client names, or holds the request up to [`HOLD`] until something comes.
//! Every answer carries the newest id, so a client that starts with `after: null` learns where the
//! room is without being sent what was said before it came.
//!
//! The ids start at the server's start time in milliseconds and grow by one a message, so they keep
//! growing across a restart; an `after` beyond the newest id (a server whose clock went back) is
//! answered at once with the newest id, and the client goes on from there.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use hyper::StatusCode;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::watch;
use tracing::debug;

use crate::protocol::{self, PROTOCOL};
use crate::server::{error, json_answer, Answer, Now, Office};
use crate::state::Refusal;

/// The most characters of one message, after trimming.
pub const MAX_TEXT_CHARS: usize = 280;
/// The newest messages kept for clients that come back for them.
pub const KEEP: usize = 100;
/// No message older than this is kept or sent.
pub const KEEP_MS: u64 = 2 * 60 * 1000;
/// How many messages one person may send within [`RATE_WINDOW_MS`].
pub const RATE_COUNT: usize = 5;
pub const RATE_WINDOW_MS: u64 = 10_000;
/// How long a wait is held when nothing new comes. Well under a minute, so a proxy in between does
/// not cut it, and under the client's own timeout.
pub const HOLD: Duration = Duration::from_secs(25);
/// The most waits held at once. Each holds one of the server's connections; this leaves most of
/// them to presences and the shop, and is far more than an office of a few dozen people needs.
pub const MAX_WAITING: usize = 256;

/// One line someone said, as every client gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub id: u64,
    /// The person id the room uses.
    pub user: String,
    pub text: String,
    /// When the server took it, in milliseconds since the epoch.
    pub at: u64,
}

/// A checked `POST /v1/chat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Say {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// Trimmed, one line.
    pub text: String,
}

/// A checked `POST /v1/chat/wait`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// The newest id the client has; `None` when it has none yet.
    pub after: Option<u64>,
}

/// What a wait answers: the messages after the client's id, oldest first, and the newest id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub messages: Vec<Message>,
    pub newest: u64,
}

/// The person sent [`RATE_COUNT`] messages within the last [`RATE_WINDOW_MS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooFast;

/// Reads and checks the body of `POST /v1/chat`.
pub fn parse_say(body: &[u8]) -> Result<Say, String> {
    let map = protocol::object(body)?;
    Ok(Say {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        text: text(map.get("text"))?,
    })
}

/// Reads and checks the body of `POST /v1/chat/wait`.
pub fn parse_wait(body: &[u8]) -> Result<Wait, String> {
    let map = protocol::object(body)?;
    let after = match map.get("after") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .ok_or_else(|| "after: must be a message id or null".to_string())?,
        ),
    };
    Ok(Wait {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        after,
    })
}

/// One line of 1 to [`MAX_TEXT_CHARS`] characters after trimming, without control characters or
/// line and paragraph separators.
fn text(value: Option<&Value>) -> Result<String, String> {
    let text = match value {
        None | Some(Value::Null) => return Err("text: missing".to_string()),
        Some(Value::String(text)) => text.trim(),
        Some(_) => return Err("text: must be a string".to_string()),
    };
    let count = text.chars().count();
    if count == 0 || count > MAX_TEXT_CHARS {
        return Err(format!(
            "text: must be 1 to {MAX_TEXT_CHARS} characters after trimming"
        ));
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("text: one line, without control characters".to_string());
    }
    Ok(text.to_string())
}

struct Inner {
    /// The id the next message gets.
    next: u64,
    messages: VecDeque<Message>,
    /// Per person, when their messages of the last [`RATE_WINDOW_MS`] were taken, oldest first.
    sent: BTreeMap<String, VecDeque<u64>>,
}

impl Inner {
    /// Forgets the messages older than [`KEEP_MS`] and the sends older than the rate window.
    fn prune(&mut self, now: u64) {
        while self
            .messages
            .front()
            .is_some_and(|message| now.saturating_sub(message.at) > KEEP_MS)
        {
            self.messages.pop_front();
        }
        self.sent.retain(|_, times| {
            while times
                .front()
                .is_some_and(|at| now.saturating_sub(*at) >= RATE_WINDOW_MS)
            {
                times.pop_front();
            }
            !times.is_empty()
        });
    }

    fn newest(&self) -> u64 {
        self.next.saturating_sub(1)
    }
}

/// The chat of one running server.
pub struct Chat {
    inner: Mutex<Inner>,
    /// The newest id, for the waits held.
    newest: watch::Sender<u64>,
    hold: Duration,
    waiting: AtomicUsize,
}

impl Chat {
    /// A chat whose first id is `start_ms` (the server's start), holding waits up to `hold`.
    pub fn new(start_ms: u64, hold: Duration) -> Chat {
        let next = start_ms.max(1);
        let (newest, _) = watch::channel(next - 1);
        Chat {
            inner: Mutex::new(Inner {
                next,
                messages: VecDeque::new(),
                sent: BTreeMap::new(),
            }),
            newest,
            hold,
            waiting: AtomicUsize::new(0),
        }
    }

    /// A handler that panicked mid-change leaves the lock poisoned; chat goes on with what it has.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Takes one line of `user`'s, unless they sent [`RATE_COUNT`] within the rate window.
    pub fn say(&self, user: &str, text: String, now: u64) -> Result<Message, TooFast> {
        let message = {
            let mut inner = self.lock();
            inner.prune(now);
            let times = inner.sent.entry(user.to_string()).or_default();
            if times.len() >= RATE_COUNT {
                return Err(TooFast);
            }
            times.push_back(now);
            let message = Message {
                id: inner.next,
                user: user.to_string(),
                text,
                at: now,
            };
            inner.next += 1;
            inner.messages.push_back(message.clone());
            while inner.messages.len() > KEEP {
                inner.messages.pop_front();
            }
            message
        };
        self.newest.send_replace(message.id);
        Ok(message)
    }

    /// The messages after `after`, and the newest id. With no `after` there are none to send.
    pub fn after(&self, after: Option<u64>, now: u64) -> Found {
        let mut inner = self.lock();
        inner.prune(now);
        let newest = inner.newest();
        let messages = match after {
            None => Vec::new(),
            Some(after) => inner
                .messages
                .iter()
                .filter(|message| message.id > after)
                .cloned()
                .collect(),
        };
        Found { messages, newest }
    }

    /// Answers at once when there is something to say: messages after `after`, no `after` at all, or
    /// an `after` beyond the newest id. Else holds until a message comes or [`Chat::hold`] passes, and
    /// answers what there is then (usually nothing). `now` reads the clock.
    pub async fn wait(&self, after: Option<u64>, now: impl Fn() -> u64) -> Found {
        let deadline = tokio::time::Instant::now() + self.hold;
        // Subscribed before the first look, so a message that comes in between is not missed: the
        // receiver has seen the id of the moment it subscribed, and `changed` marks each newer one.
        let mut changes = self.newest.subscribe();
        loop {
            let found = self.after(after, now());
            let ready = match after {
                None => true,
                Some(after) => !found.messages.is_empty() || after > found.newest,
            };
            if ready {
                return found;
            }
            match tokio::time::timeout_at(deadline, changes.changed()).await {
                Ok(Ok(())) => continue,
                // The time is up (the sender lives as long as the chat).
                _ => return self.after(after, now()),
            }
        }
    }

    /// How long a wait is held.
    pub fn hold(&self) -> Duration {
        self.hold
    }

    /// A place among the waits held, or `None` when [`MAX_WAITING`] are held already.
    pub fn take_place(&self) -> Option<Place<'_>> {
        let taken = self
            .waiting
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
                (held < MAX_WAITING).then_some(held + 1)
            });
        // Made only when a place was taken: a `Place` gives one back when it is dropped.
        match taken {
            Ok(_) => Some(Place { chat: self }),
            Err(_) => None,
        }
    }

    /// How many waits are held now.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }
}

/// One wait held; its place is given back when it is dropped.
pub struct Place<'a> {
    chat: &'a Chat,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.chat.waiting.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `POST /v1/chat`: 200 with the message as everyone gets it, 403 `unknownInstall` for an install
/// not in the room, 429 `tooFast` past the rate.
pub(crate) fn say(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let say = match parse_say(body) {
        Ok(say) => say,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    if !office.state().knows(&say.user, &say.install) {
        return refused(StatusCode::FORBIDDEN, Refusal::UnknownInstall);
    }
    match office.chat().say(&say.user, say.text, Now::system().ms) {
        // Never the text: chat is not written anywhere, a log included.
        Ok(message) => {
            debug!(user = %say.user, id = message.id, %peer, "chat");
            json_answer(
                StatusCode::OK,
                &json!({ "protocol": PROTOCOL, "message": message }),
            )
        }
        Err(TooFast) => json_answer(
            StatusCode::TOO_MANY_REQUESTS,
            &json!({
                "protocol": PROTOCOL,
                "error": format!("at most {RATE_COUNT} messages in {} seconds", RATE_WINDOW_MS / 1000),
                "code": "tooFast",
            }),
        ),
    }
}

/// `POST /v1/chat/wait`: 200 with `messages` and `newest`, at once or after holding; 403
/// `unknownInstall` for an install not in the room; 503 `busy` while [`MAX_WAITING`] are held.
pub(crate) async fn wait(office: &Office, body: &[u8]) -> Answer {
    let wait = match parse_wait(body) {
        Ok(wait) => wait,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let known = office.state().knows(&wait.user, &wait.install);
    if !known {
        return refused(StatusCode::FORBIDDEN, Refusal::UnknownInstall);
    }
    let Some(_place) = office.chat().take_place() else {
        return json_answer(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({ "protocol": PROTOCOL, "error": "too many waits are held; try again shortly", "code": "busy" }),
        );
    };
    let found = office.chat().wait(wait.after, || Now::system().ms).await;
    json_answer(
        StatusCode::OK,
        &json!({ "protocol": PROTOCOL, "messages": found.messages, "newest": found.newest }),
    )
}

fn refused(status: StatusCode, refusal: Refusal) -> Answer {
    json_answer(
        status,
        &json!({ "protocol": PROTOCOL, "error": refusal.reason(), "code": refusal.code() }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const START: u64 = 1_765_190_000_000;

    fn chat() -> Chat {
        Chat::new(START, Duration::from_millis(200))
    }

    #[test]
    fn a_line_is_trimmed_counted_in_characters_and_kept_to_one_line() {
        let body = |text: Value| {
            json!({ "protocol": 1, "user": "Ayse", "install": "i-1", "text": text }).to_string()
        };
        let read = parse_say(body(json!("  merhaba  ")).as_bytes()).unwrap();
        assert_eq!(
            read,
            Say {
                user: "ayse".into(),
                install: "i-1".into(),
                text: "merhaba".into()
            }
        );
        // Characters, not bytes: 280 Turkish letters of two bytes each.
        assert!(parse_say(body(json!("ş".repeat(280))).as_bytes()).is_ok());
        for bad in [
            json!(""),
            json!("   "),
            json!("ş".repeat(281)),
            json!("two\nlines"),
            json!("a\rb"),
            json!("tab\there"),
            json!("bell\u{7}"),
            json!("line\u{2028}separator"),
            json!(5),
            Value::Null,
        ] {
            let error = parse_say(body(bad.clone()).as_bytes()).unwrap_err();
            assert!(error.starts_with("text:"), "{bad} gave {error}");
        }
        assert!(parse_say(br#"{"protocol":1,"install":"i","text":"hi"}"#)
            .unwrap_err()
            .starts_with("user:"));
        assert!(
            parse_say(br#"{"protocol":2,"user":"a","install":"i","text":"hi"}"#)
                .unwrap_err()
                .contains("newer")
        );
    }

    #[test]
    fn a_wait_names_an_id_or_nothing() {
        let wait = parse_wait(br#"{"protocol":1,"user":"a","install":"i","after":42}"#).unwrap();
        assert_eq!(wait.after, Some(42));
        for none in [
            r#"{"protocol":1,"user":"a","install":"i"}"#,
            r#"{"protocol":1,"user":"a","install":"i","after":null}"#,
        ] {
            assert_eq!(parse_wait(none.as_bytes()).unwrap().after, None);
        }
        for bad in [r#""5""#, "-1", "1.5", "[]"] {
            let body = format!(r#"{{"protocol":1,"user":"a","install":"i","after":{bad}}}"#);
            assert!(
                parse_wait(body.as_bytes())
                    .unwrap_err()
                    .starts_with("after:"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn ids_grow_from_the_start_time_and_the_newest_is_always_said() {
        let chat = chat();
        assert_eq!(chat.after(None, START).newest, START - 1);
        let first = chat.say("ayse", "a".into(), START).unwrap();
        let second = chat.say("can", "b".into(), START + 1).unwrap();
        assert_eq!(first.id, START);
        assert_eq!(second.id, START + 1);
        assert_eq!(first.user, "ayse");
        assert_eq!(first.at, START);
        // A client that starts gets the newest id and none of what was said before it came.
        let fresh = chat.after(None, START + 2);
        assert!(fresh.messages.is_empty());
        assert_eq!(fresh.newest, second.id);
        let since = chat.after(Some(first.id), START + 2);
        assert_eq!(since.messages, vec![second.clone()]);
        assert!(chat.after(Some(second.id), START + 2).messages.is_empty());
    }

    #[test]
    fn five_lines_in_ten_seconds_and_then_too_fast_per_person() {
        let chat = chat();
        for i in 0..RATE_COUNT as u64 {
            chat.say("ayse", format!("{i}"), START + i * 100).unwrap();
        }
        assert_eq!(chat.say("ayse", "x".into(), START + 1_000), Err(TooFast));
        // Someone else is not slowed down by it.
        assert!(chat.say("can", "y".into(), START + 1_000).is_ok());
        // Once the first falls out of the window, one more fits.
        assert!(chat.say("ayse", "z".into(), START + RATE_WINDOW_MS).is_ok());
        assert_eq!(
            chat.say("ayse", "w".into(), START + RATE_WINDOW_MS + 50),
            Err(TooFast)
        );
    }

    #[test]
    fn only_the_newest_hundred_of_the_last_two_minutes_are_kept() {
        let chat = chat();
        let mut ids = Vec::new();
        for i in 0..(KEEP as u64 + 20) {
            // A new person every message, so the rate limit stays out of it.
            let message = chat.say(&format!("p{i}"), "hi".into(), START + i).unwrap();
            ids.push(message.id);
        }
        let all = chat.after(Some(0), START + 200);
        assert_eq!(all.messages.len(), KEEP);
        assert_eq!(all.messages[0].id, ids[20]);
        assert_eq!(all.newest, *ids.last().unwrap());
        // Two minutes later they are gone, and the newest id stays.
        let later = chat.after(Some(0), START + 200 + KEEP_MS);
        assert!(later.messages.is_empty());
        assert_eq!(later.newest, *ids.last().unwrap());
    }

    #[tokio::test]
    async fn a_wait_answers_at_once_with_what_is_there_or_holds_until_something_comes() {
        let chat = Arc::new(chat());
        let clock = || START + 10;
        // No id yet: at once, empty, with the newest id.
        let fresh = chat.wait(None, clock).await;
        assert!(fresh.messages.is_empty());
        // An id ahead of the server (it started again with an earlier clock): at once.
        let ahead = chat.wait(Some(START + 1_000), clock).await;
        assert_eq!(ahead.newest, START - 1);
        // Something there already: at once.
        let said = chat.say("ayse", "first".into(), START).unwrap();
        let there = chat.wait(Some(fresh.newest), clock).await;
        assert_eq!(there.messages, vec![said.clone()]);

        // Nothing new: held until a message comes.
        let waiting = {
            let chat = Arc::clone(&chat);
            tokio::spawn(async move { chat.wait(Some(said.id), move || START + 20).await })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiting.is_finished(), "the wait was not held");
        let next = chat.say("can", "second".into(), START + 15).unwrap();
        let came = waiting.await.unwrap();
        assert_eq!(came.messages, vec![next.clone()]);
        assert_eq!(came.newest, next.id);

        // Nothing comes: answered empty when the hold is over.
        let started = std::time::Instant::now();
        let quiet = chat.wait(Some(next.id), clock).await;
        assert!(quiet.messages.is_empty());
        assert_eq!(quiet.newest, next.id);
        assert!(started.elapsed() >= chat.hold());
    }

    #[test]
    fn at_most_so_many_waits_are_held_and_a_place_is_given_back() {
        let chat = chat();
        let places: Vec<_> = (0..MAX_WAITING)
            .map(|_| chat.take_place().unwrap())
            .collect();
        assert_eq!(chat.waiting(), MAX_WAITING);
        assert!(chat.take_place().is_none());
        drop(places);
        assert_eq!(chat.waiting(), 0);
        assert!(chat.take_place().is_some());
    }
}
