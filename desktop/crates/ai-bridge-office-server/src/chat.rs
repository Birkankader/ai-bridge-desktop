//! The office's chat (docs/desktop/OFFICE.md, "Chat"): a line someone types shows as a speech bubble
//! over their figure for everyone in the room, and stays in the app's chat history for a while.
//!
//! Chat lives in memory only. It is never written to `office.json` and its text is never logged: the
//! newest [`KEEP`] messages of the last [`KEEP_MS`] stay for the clients that come back for them, and
//! a restart forgets them all.
//!
//! `POST /v1/chat` takes one line. `POST /v1/chat/wait` is a long poll: it answers at once with what
//! came after the id the client names, or holds the request up to [`HOLD`] until something comes.
//! Every answer carries the newest id, so a client that starts with `after: null` learns where the
//! room is without being sent what was said before it came; one that also asks for `recent: true`
//! gets the messages still kept, so its history starts with what was said while it was away. A
//! client from before `recent` never sends it and is answered as before.
//!
//! The ids start at the server's start time in milliseconds and grow by one a message, so they keep
//! growing across a restart; an `after` beyond the newest id (a server whose clock went back) is
//! answered at once with the newest id, and the client goes on from there.
//!
//! The same log carries the room's interactions (`POST /v1/interact`): someone's figure walks to a
//! window, the cooler or a plant and does something there. An interaction is an entry without `text`,
//! so a client from before them passes it by, and each person's newest one is told in the presence
//! answer for [`ACT_SHOWN_MS`], so a computer that opens the room in the middle of one shows it too.
//! An interaction stays in the log for [`ACT_KEEP_MS`] only and is never in a `recent` answer: a walk
//! that is over is not walked again.
//!
//! [`Chat::room_changed`] uses the same waits to say that something the presence answer tells is new: a
//! song was put on the music box. It takes an id of its own and answers the waits held with `room: true`
//! and no entry, so an app asks for the room at once instead of at its next presence, up to 15 seconds
//! later. A client from before it goes on from the new id.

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
/// The newest messages kept for clients that come back for them, and sent in a `recent` answer.
pub const KEEP: usize = 300;
/// No message older than this is kept or sent: half an hour, so someone who was away from the room
/// for a meeting finds what was said.
pub const KEEP_MS: u64 = 30 * 60 * 1000;
/// The newest interactions kept in the log, for the clients waiting on it.
pub const ACT_KEEP: usize = 100;
/// No interaction older than this is kept in the log or sent.
pub const ACT_KEEP_MS: u64 = 2 * 60 * 1000;
/// How many messages one person may send within [`RATE_WINDOW_MS`].
pub const RATE_COUNT: usize = 5;
pub const RATE_WINDOW_MS: u64 = 10_000;
/// How long a wait is held when nothing new comes. Well under a minute, so a proxy in between does
/// not cut it, and under the client's own timeout.
pub const HOLD: Duration = Duration::from_secs(25);
/// The most waits held at once. Each holds one of the server's connections; this leaves most of
/// them to presences and the shop, and is far more than an office of a few dozen people needs.
pub const MAX_WAITING: usize = 256;
/// How many interactions one person may start within [`ACT_WINDOW_MS`]. A walk there, the stay and
/// the walk back take about half a minute, so more would only be clicks.
pub const ACT_COUNT: usize = 4;
pub const ACT_WINDOW_MS: u64 = 30_000;
/// How long a person's newest interaction is told in the presence answer: longer than the longest
/// walk there, the stay and the walk back.
pub const ACT_SHOWN_MS: u64 = 90_000;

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

/// Something someone's figure did in the room, as every client gets it. The server knows none of the
/// kinds or targets; the app draws them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Interaction {
    pub id: u64,
    /// The person id the room uses.
    pub user: String,
    pub kind: String,
    pub target: String,
    /// When the server took it, in milliseconds since the epoch: the walk starts then.
    pub at: u64,
}

/// One entry of the room's live log: a line someone said or an interaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Entry {
    Message(Message),
    Interaction(Interaction),
}

impl Entry {
    pub fn id(&self) -> u64 {
        match self {
            Entry::Message(message) => message.id,
            Entry::Interaction(interaction) => interaction.id,
        }
    }

    fn at(&self) -> u64 {
        match self {
            Entry::Message(message) => message.at,
            Entry::Interaction(interaction) => interaction.at,
        }
    }

    fn is_message(&self) -> bool {
        matches!(self, Entry::Message(_))
    }

    /// Whether an entry taken at its time is still kept at `now`.
    fn kept(&self, now: u64) -> bool {
        let keep = if self.is_message() {
            KEEP_MS
        } else {
            ACT_KEEP_MS
        };
        now.saturating_sub(self.at()) <= keep
    }
}

impl From<Message> for Entry {
    fn from(message: Message) -> Entry {
        Entry::Message(message)
    }
}

impl From<Interaction> for Entry {
    fn from(interaction: Interaction) -> Entry {
        Entry::Interaction(interaction)
    }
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
    /// With no `after`: send the messages still kept (never the interactions), so the client's history
    /// starts with them.
    pub recent: bool,
}

/// What a wait answers: the entries after the client's id, oldest first, and the newest id. The field
/// keeps the name it had before interactions, which clients from then read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub messages: Vec<Entry>,
    pub newest: u64,
    /// The room changed since the client's id, in a way the presence answer tells.
    pub room: bool,
}

/// The person sent [`RATE_COUNT`] messages within the last [`RATE_WINDOW_MS`], or started
/// [`ACT_COUNT`] interactions within the last [`ACT_WINDOW_MS`].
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
    let recent = match map.get("recent") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(recent)) => *recent,
        Some(_) => return Err("recent: must be true or false".to_string()),
    };
    Ok(Wait {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        after,
        recent,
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
    /// The id the next entry gets.
    next: u64,
    entries: VecDeque<Entry>,
    /// The id the newest change of the room took; 0 before the first.
    room: u64,
    /// Per person, when their messages of the last [`RATE_WINDOW_MS`] were taken, oldest first.
    sent: BTreeMap<String, VecDeque<u64>>,
    /// Per person, when their interactions of the last [`ACT_WINDOW_MS`] were taken, oldest first.
    acted: BTreeMap<String, VecDeque<u64>>,
    /// Per person, their newest interaction of the last [`ACT_SHOWN_MS`].
    latest: BTreeMap<String, Interaction>,
}

impl Inner {
    /// Forgets the messages older than [`KEEP_MS`], the interactions older than [`ACT_KEEP_MS`], the
    /// sends older than their rate window and the interactions no longer told.
    fn prune(&mut self, now: u64) {
        self.entries.retain(|entry| entry.kept(now));
        forget_before(&mut self.sent, now, RATE_WINDOW_MS);
        forget_before(&mut self.acted, now, ACT_WINDOW_MS);
        self.latest
            .retain(|_, interaction| now.saturating_sub(interaction.at) < ACT_SHOWN_MS);
    }

    fn newest(&self) -> u64 {
        self.next.saturating_sub(1)
    }

    /// Takes one send of `user`'s into `times` unless they made `count` within its window already.
    fn take_turn(
        times: &mut BTreeMap<String, VecDeque<u64>>,
        user: &str,
        count: usize,
        now: u64,
    ) -> bool {
        let times = times.entry(user.to_string()).or_default();
        if times.len() >= count {
            return false;
        }
        times.push_back(now);
        true
    }

    /// Adds `entry` with the next id, keeping only the newest [`KEEP`] messages and [`ACT_KEEP`]
    /// interactions.
    fn push(&mut self, entry: Entry) {
        self.next += 1;
        let message = entry.is_message();
        self.entries.push_back(entry);
        let limit = if message { KEEP } else { ACT_KEEP };
        let mut count = self
            .entries
            .iter()
            .filter(|entry| entry.is_message() == message)
            .count();
        while count > limit {
            // The oldest of its kind: the log is in id order.
            let Some(oldest) = self
                .entries
                .iter()
                .position(|entry| entry.is_message() == message)
            else {
                break;
            };
            self.entries.remove(oldest);
            count -= 1;
        }
    }
}

/// Forgets the times older than `window` and the people left with none.
fn forget_before(times: &mut BTreeMap<String, VecDeque<u64>>, now: u64, window: u64) {
    times.retain(|_, times| {
        while times
            .front()
            .is_some_and(|at| now.saturating_sub(*at) >= window)
        {
            times.pop_front();
        }
        !times.is_empty()
    });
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
                entries: VecDeque::new(),
                room: 0,
                sent: BTreeMap::new(),
                acted: BTreeMap::new(),
                latest: BTreeMap::new(),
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
            if !Inner::take_turn(&mut inner.sent, user, RATE_COUNT, now) {
                return Err(TooFast);
            }
            let message = Message {
                id: inner.next,
                user: user.to_string(),
                text,
                at: now,
            };
            inner.push(message.clone().into());
            message
        };
        self.newest.send_replace(message.id);
        Ok(message)
    }

    /// Takes one interaction of `user`'s, unless they started [`ACT_COUNT`] within its window. It is
    /// their newest from now on, in place of any before it.
    pub fn interact(
        &self,
        user: &str,
        kind: String,
        target: String,
        now: u64,
    ) -> Result<Interaction, TooFast> {
        let interaction = {
            let mut inner = self.lock();
            inner.prune(now);
            if !Inner::take_turn(&mut inner.acted, user, ACT_COUNT, now) {
                return Err(TooFast);
            }
            let interaction = Interaction {
                id: inner.next,
                user: user.to_string(),
                kind,
                target,
                at: now,
            };
            inner.push(interaction.clone().into());
            inner.latest.insert(user.to_string(), interaction.clone());
            interaction
        };
        self.newest.send_replace(interaction.id);
        Ok(interaction)
    }

    /// Tells every client waiting to ask for the room now: a song was put on, or the box was turned off.
    pub fn room_changed(&self) {
        let id = {
            let mut inner = self.lock();
            inner.room = inner.next;
            inner.next += 1;
            inner.room
        };
        self.newest.send_replace(id);
    }

    /// Each person's newest interaction of the last [`ACT_SHOWN_MS`].
    pub fn latest(&self, now: u64) -> BTreeMap<String, Interaction> {
        let mut inner = self.lock();
        inner.prune(now);
        inner.latest.clone()
    }

    /// The entries after `after`, and the newest id. With no `after` there are none to send, unless
    /// `recent` asks for the messages still kept.
    pub fn after(&self, after: Option<u64>, recent: bool, now: u64) -> Found {
        let mut inner = self.lock();
        inner.prune(now);
        let newest = inner.newest();
        let messages = match after {
            None if recent => inner
                .entries
                .iter()
                .filter(|entry| entry.is_message())
                .cloned()
                .collect(),
            None => Vec::new(),
            Some(after) => inner
                .entries
                .iter()
                .filter(|entry| entry.id() > after)
                .cloned()
                .collect(),
        };
        Found {
            messages,
            newest,
            room: after.is_some_and(|after| inner.room > after),
        }
    }

    /// Answers at once when there is something to say: messages after `after`, no `after` at all (with
    /// the messages still kept when `recent` asks for them), a change of the room after it, or an
    /// `after` beyond the newest id. Else holds until one of them comes or [`Chat::hold`] passes, and answers what there is then (usually
    /// nothing). `now` reads the clock.
    pub async fn wait(&self, after: Option<u64>, recent: bool, now: impl Fn() -> u64) -> Found {
        let deadline = tokio::time::Instant::now() + self.hold;
        // Subscribed before the first look, so a message that comes in between is not missed: the
        // receiver has seen the id of the moment it subscribed, and `changed` marks each newer one.
        let mut changes = self.newest.subscribe();
        loop {
            let found = self.after(after, recent, now());
            let ready = match after {
                None => true,
                Some(after) => !found.messages.is_empty() || found.room || after > found.newest,
            };
            if ready {
                return found;
            }
            match tokio::time::timeout_at(deadline, changes.changed()).await {
                Ok(Ok(())) => continue,
                // The time is up (the sender lives as long as the chat).
                _ => return self.after(after, recent, now()),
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
/// not in the room, 403 `muted` for someone the admin took the voice of, 429 `tooFast` past the rate.
pub(crate) fn say(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let say = match parse_say(body) {
        Ok(say) => say,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let stopped = {
        let state = office.state();
        if !state.knows(&say.user, &say.install) {
            Some(Refusal::UnknownInstall)
        } else if state.is_muted(&say.user) {
            Some(Refusal::Muted)
        } else {
            None
        }
    };
    if let Some(refusal) = stopped {
        return refused(StatusCode::FORBIDDEN, refusal);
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

/// `POST /v1/interact`: 200 with the interaction as everyone gets it, 403 `unknownInstall` for an
/// install not in the room, 429 `tooFast` past the rate.
pub(crate) fn interact(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let interact = match protocol::parse_interact(body) {
        Ok(interact) => interact,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    if !office.state().knows(&interact.user, &interact.install) {
        return refused(StatusCode::FORBIDDEN, Refusal::UnknownInstall);
    }
    let taken = office.chat().interact(
        &interact.user,
        interact.kind.clone(),
        interact.target.clone(),
        Now::system().ms,
    );
    match taken {
        Ok(interaction) => {
            debug!(user = %interact.user, kind = %interact.kind, target = %interact.target, %peer, "interaction");
            let filled = office.state().fill_bowl(
                &interact.user,
                &interact.kind,
                &interact.target,
                interaction.at,
            );
            if filled {
                office.chat().room_changed();
            }
            json_answer(
                StatusCode::OK,
                &json!({ "protocol": PROTOCOL, "interaction": interaction }),
            )
        }
        Err(TooFast) => json_answer(
            StatusCode::TOO_MANY_REQUESTS,
            &json!({
                "protocol": PROTOCOL,
                "error": format!("at most {ACT_COUNT} interactions in {} seconds", ACT_WINDOW_MS / 1000),
                "code": "tooFast",
            }),
        ),
    }
}

/// `POST /v1/chat/wait`: 200 with `messages` and `newest`, at once or after holding (with `after`
/// null and `recent` true, the messages still kept); 403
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
    let found = office
        .chat()
        .wait(wait.after, wait.recent, || Now::system().ms)
        .await;
    json_answer(
        StatusCode::OK,
        &json!({ "protocol": PROTOCOL, "messages": found.messages, "newest": found.newest, "room": found.room }),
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
        assert!(!wait.recent, "a client from before recent asks for none");
        let recent =
            parse_wait(br#"{"protocol":1,"user":"a","install":"i","after":null,"recent":true}"#)
                .unwrap();
        assert!(recent.recent);
        assert!(
            parse_wait(br#"{"protocol":1,"user":"a","install":"i","recent":"yes"}"#)
                .unwrap_err()
                .starts_with("recent:")
        );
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
        assert_eq!(chat.after(None, false, START).newest, START - 1);
        let first = chat.say("ayse", "a".into(), START).unwrap();
        let second = chat.say("can", "b".into(), START + 1).unwrap();
        assert_eq!(first.id, START);
        assert_eq!(second.id, START + 1);
        assert_eq!(first.user, "ayse");
        assert_eq!(first.at, START);
        // A client that starts gets the newest id and none of what was said before it came.
        let fresh = chat.after(None, false, START + 2);
        assert!(fresh.messages.is_empty());
        assert_eq!(fresh.newest, second.id);
        let since = chat.after(Some(first.id), false, START + 2);
        assert_eq!(since.messages, vec![Entry::from(second.clone())]);
        assert!(chat
            .after(Some(second.id), false, START + 2)
            .messages
            .is_empty());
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
    fn only_the_newest_messages_of_the_last_half_hour_are_kept() {
        let chat = chat();
        let mut ids = Vec::new();
        for i in 0..(KEEP as u64 + 20) {
            // A new person every message, so the rate limit stays out of it.
            let message = chat.say(&format!("p{i}"), "hi".into(), START + i).unwrap();
            ids.push(message.id);
        }
        let all = chat.after(Some(0), false, START + 400);
        assert_eq!(all.messages.len(), KEEP);
        assert_eq!(all.messages[0].id(), ids[20]);
        assert_eq!(all.newest, *ids.last().unwrap());
        // Still there a quarter of an hour later, for someone who was away.
        let away = chat.after(Some(0), false, START + 15 * 60 * 1000);
        assert_eq!(away.messages.len(), KEEP);
        // Half an hour after the last one they are gone, and the newest id stays.
        let later = chat.after(Some(0), false, START + 400 + KEEP_MS);
        assert!(later.messages.is_empty());
        assert_eq!(later.newest, *ids.last().unwrap());
    }

    #[test]
    fn a_recent_answer_has_the_messages_kept_and_never_an_interaction() {
        let chat = chat();
        let first = chat.say("ayse", "günaydın".into(), START).unwrap();
        chat.interact("ayse", "drink".into(), "cooler".into(), START + 1)
            .unwrap();
        let second = chat.say("can", "kahve?".into(), START + 2).unwrap();
        let recent = chat.after(None, true, START + 3);
        assert_eq!(
            recent.messages,
            vec![Entry::from(first.clone()), Entry::from(second.clone())]
        );
        assert_eq!(recent.newest, second.id);
        // Without asking, a fresh client still gets nothing but the newest id.
        assert!(chat.after(None, false, START + 3).messages.is_empty());
        // An interaction leaves the log after two minutes; a message stays.
        let after_acts = chat.after(Some(0), false, START + 1 + ACT_KEEP_MS + 1);
        assert_eq!(
            after_acts.messages,
            vec![Entry::from(first), Entry::from(second)]
        );
    }

    #[test]
    fn interactions_never_push_a_message_out_of_the_log() {
        let chat = chat();
        let said = chat.say("ayse", "selam".into(), START).unwrap();
        for i in 0..(ACT_KEEP as u64 + 10) {
            chat.interact(
                &format!("p{i}"),
                "watch".into(),
                "window.0".into(),
                START + 1 + i,
            )
            .unwrap();
        }
        let all = chat.after(Some(0), false, START + 500);
        assert_eq!(all.messages.len(), ACT_KEEP + 1);
        assert_eq!(all.messages[0], Entry::from(said));
    }

    #[tokio::test]
    async fn a_change_of_the_room_answers_a_wait_once_without_an_entry() {
        let chat = Arc::new(chat());
        let before = chat.after(None, false, START).newest;
        let waiting = {
            let chat = Arc::clone(&chat);
            tokio::spawn(async move { chat.wait(Some(before), false, || START).await })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        chat.room_changed();
        let told = waiting.await.unwrap();
        assert!(told.room && told.messages.is_empty());
        assert!(told.newest > before);
        // Told once: the next wait holds, and a client that only starts has the room already.
        assert!(!chat.wait(Some(told.newest), false, || START).await.room);
        assert!(!chat.wait(None, true, || START).await.room);
    }

    #[tokio::test]
    async fn a_recent_wait_answers_at_once() {
        let chat = chat();
        let said = chat.say("ayse", "selam".into(), START).unwrap();
        let started = std::time::Instant::now();
        let found = chat.wait(None, true, || START + 1).await;
        assert!(started.elapsed() < chat.hold());
        assert_eq!(found.messages, vec![Entry::from(said)]);
    }

    #[tokio::test]
    async fn a_wait_answers_at_once_with_what_is_there_or_holds_until_something_comes() {
        let chat = Arc::new(chat());
        let clock = || START + 10;
        // No id yet: at once, empty, with the newest id.
        let fresh = chat.wait(None, false, clock).await;
        assert!(fresh.messages.is_empty());
        // An id ahead of the server (it started again with an earlier clock): at once.
        let ahead = chat.wait(Some(START + 1_000), false, clock).await;
        assert_eq!(ahead.newest, START - 1);
        // Something there already: at once.
        let said = chat.say("ayse", "first".into(), START).unwrap();
        let there = chat.wait(Some(fresh.newest), false, clock).await;
        assert_eq!(there.messages, vec![Entry::from(said.clone())]);

        // Nothing new: held until a message comes.
        let waiting = {
            let chat = Arc::clone(&chat);
            tokio::spawn(async move { chat.wait(Some(said.id), false, move || START + 20).await })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiting.is_finished(), "the wait was not held");
        let next = chat.say("can", "second".into(), START + 15).unwrap();
        let came = waiting.await.unwrap();
        assert_eq!(came.messages, vec![Entry::from(next.clone())]);
        assert_eq!(came.newest, next.id);

        // Nothing comes: answered empty when the hold is over.
        let started = std::time::Instant::now();
        let quiet = chat.wait(Some(next.id), false, clock).await;
        assert!(quiet.messages.is_empty());
        assert_eq!(quiet.newest, next.id);
        assert!(started.elapsed() >= chat.hold());
    }

    #[test]
    fn an_interaction_goes_into_the_same_log_without_text() {
        let chat = chat();
        let said = chat.say("ayse", "su içeceğim".into(), START).unwrap();
        let act = chat
            .interact("ayse", "drink".into(), "cooler".into(), START + 1)
            .unwrap();
        assert_eq!(act.id, said.id + 1);
        let found = chat.after(Some(said.id - 1), false, START + 2);
        assert_eq!(
            found.messages,
            vec![Entry::from(said), Entry::from(act.clone())]
        );
        assert_eq!(found.newest, act.id);
        let json = serde_json::to_value(&found.messages[1]).unwrap();
        assert_eq!(
            json,
            json!({ "id": act.id, "user": "ayse", "kind": "drink", "target": "cooler", "at": START + 1 })
        );
        assert!(
            json.get("text").is_none(),
            "a client before interactions passes it by"
        );
    }

    #[test]
    fn each_persons_newest_interaction_is_told_for_a_while() {
        let chat = chat();
        chat.interact("ayse", "watch".into(), "window.1".into(), START)
            .unwrap();
        let newer = chat
            .interact("ayse", "water".into(), "plant.back".into(), START + 10)
            .unwrap();
        let can = chat
            .interact("can", "drink".into(), "cooler".into(), START + 20)
            .unwrap();
        let latest = chat.latest(START + 30);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest["ayse"], newer);
        assert_eq!(latest["can"], can);
        assert!(!chat.latest(START + 10 + ACT_SHOWN_MS).contains_key("ayse"));
        assert!(chat
            .latest(START + 20 + ACT_SHOWN_MS - 1)
            .contains_key("can"));
    }

    #[test]
    fn interactions_have_a_rate_of_their_own() {
        let chat = chat();
        for i in 0..ACT_COUNT as u64 {
            chat.interact("ayse", "watch".into(), "window.0".into(), START + i)
                .unwrap();
        }
        assert_eq!(
            chat.interact("ayse", "watch".into(), "window.0".into(), START + 100),
            Err(TooFast)
        );
        // Chat is not slowed down by it, nor is anyone else.
        assert!(chat.say("ayse", "hi".into(), START + 100).is_ok());
        assert!(chat
            .interact("can", "drink".into(), "cooler".into(), START + 100)
            .is_ok());
        assert!(chat
            .interact(
                "ayse",
                "watch".into(),
                "window.0".into(),
                START + ACT_WINDOW_MS
            )
            .is_ok());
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
