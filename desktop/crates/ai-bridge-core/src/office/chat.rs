//! The office's chat from this app's side (docs/desktop/OFFICE.md, "Chat"): a line the user types
//! goes to the office server (`SEND_OFFICE_CHAT`), and the lines everyone says come back through the
//! server's long poll and go to every window (`OFFICE_CHAT`), where they become speech bubbles and
//! lines of the page's chat history. Nothing of it is written to disk, and its text is never logged.
//!
//! One loop for the whole app asks the server for new lines while the office is on and connected,
//! whether or not a window shows the Office page, from the app's start to its end. Its first wait at
//! a server asks for the lines the server still keeps (`recent`), so the history starts with what was
//! said in the last half hour; they go to the windows marked `recent`, as history and not as news.
//! The newest [`HISTORY`] lines stay in memory for the page (`GET_OFFICE_CHAT`), each for [`KEEP_MS`]
//! after it was said (on the server's clock, as the presence measured it), as long as the server
//! keeps it, and none once the office is turned off or moves to another server or install. An app
//! left open overnight shows no line of yesterday.
//!
//! A window that shows the Office page holds a lease (`WATCH_OFFICE_CHAT`): `watching: true` when the
//! page opens and again every ~20 seconds while it is in view; a lease lapses [`LEASE`] after its last
//! renewal, or at once with `watching: false`. While no lease is alive, a line someone else says is
//! unread (the view's `chatUnread`, which the rail's Office row shows), and one that names the user
//! with `@` (their login or display name, or its first word) is also an OS notification. A lease that
//! starts or is renewed marks every line read.
//!
//! The same log carries what figures do in the room (`INTERACT_IN_OFFICE`): the user's figure walks
//! to a window, the cooler or a plant and does something there. The server takes `{ kind, target }`
//! and puts the interaction, with its id and the moment the walk starts, in the log beside the lines
//! said; it comes back to every window as an entry of `OFFICE_CHAT` without `text`.

use super::{
    client, refusal_text, send, Inner, Office, Phase, Refused, MAX_BODY, PROTOCOL, WRONG_ANSWER,
};
use crate::protocol::{now_ms, MessageType};
use crate::services::Services;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::time::Instant;

/// How long a window's lease lasts without being renewed.
pub const LEASE: Duration = Duration::from_secs(45);
/// The most characters of one line, after trimming; the server's limit.
pub const MAX_TEXT_CHARS: usize = 280;
/// The most lines kept for the page's history: as many as the server keeps.
pub const HISTORY: usize = 300;
/// How long a line stays in the history after it was said: as long as the server keeps it.
pub const KEEP_MS: u64 = 30 * 60 * 1000;
/// The code of a refusal from a server that has no chat (it answers 404).
pub const NO_CHAT: &str = "noChat";
/// The code of a refusal from a server older than interactions (it answers 404).
pub const NO_INTERACTIONS: &str = "noInteractions";
/// The most characters of an interaction's kind and target; the server's limits.
pub const MAX_KIND_CHARS: usize = 24;
pub const MAX_TARGET_CHARS: usize = 48;
/// The server holds a wait 25 seconds; this leaves room for a slow network.
const WAIT_TIMEOUT: Duration = Duration::from_secs(40);
/// How often a running wait checks that it is still wanted, and the loop looks for a connection.
const CHECK_EVERY: Duration = Duration::from_secs(2);
/// The first wait after a failure; it doubles up to [`MAX_BACKOFF`].
const FIRST_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// How long a server without chat is left before it is asked again (it may have been updated).
const NO_CHAT_AGAIN: Duration = Duration::from_secs(60);
const NOT_CONNECTED: &str = "The office is not connected, so nothing can be said now.";
const NO_CHAT_REASON: &str = "This office server has no chat.";
const NOT_CONNECTED_TO_ACT: &str =
    "The office is not connected, so your figure cannot go anywhere now.";
const NO_INTERACTIONS_REASON: &str =
    "This office server is older than interactions, so nobody else would see it.";

/// What the server at an address said about chat, as the page shows it (`view.chat`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Support {
    /// Not asked yet.
    #[default]
    Unknown,
    Available,
    /// It answered 404: it is older than chat.
    Unsupported,
}

impl Support {
    fn name(self) -> &'static str {
        match self {
            Support::Unknown => "unknown",
            Support::Available => "available",
            Support::Unsupported => "unsupported",
        }
    }
}

/// Where chat goes: the office's address and who this install is there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    url: String,
    user: String,
    install: String,
}

/// The lines heard from one server, oldest first, each as the server sent it.
struct History {
    target: Target,
    lines: VecDeque<Value>,
    /// The lines someone else said there while no lease was alive.
    unread: u64,
    /// The ids of the lines that named the user and that nobody has looked at yet: a line leaves when
    /// the recent lines are open in a window that has the focus, or once the user answers.
    mentions: Vec<u64>,
}

/// One window's Office page while it is in view.
struct Lease {
    until: Instant,
    /// The window has the focus: someone sees what comes, so no notification is needed.
    focused: bool,
    /// The window has the focus and its recent lines are open: what comes is read.
    reading: bool,
}

impl History {
    /// Forgets the lines said more than [`KEEP_MS`] before `now` (the server's clock, in
    /// milliseconds); a line without a time stays. The unread lines are the newest lines someone
    /// else said, so there are never more of them than such lines kept.
    fn prune(&mut self, now: u64) {
        self.lines.retain(|line| {
            line["at"]
                .as_u64()
                .is_none_or(|at| now.saturating_sub(at) <= KEEP_MS)
        });
        let others = self
            .lines
            .iter()
            .filter(|line| line["user"].as_str() != Some(self.target.user.as_str()))
            .count() as u64;
        self.unread = self.unread.min(others);
        let lines = &self.lines;
        self.mentions
            .retain(|id| lines.iter().any(|line| line["id"].as_u64() == Some(*id)));
    }
}

#[derive(Default)]
struct State {
    /// The leases, per connection.
    leases: HashMap<String, Lease>,
    /// Whether the loop runs. Once started it runs until the app ends.
    running: bool,
    /// What the server said about chat, for the address and install it was asked as.
    support: Option<(Target, Support)>,
    history: Option<History>,
}

impl State {
    fn alive(&self) -> bool {
        self.any_lease(|_| true)
    }

    /// Whether a lease that has not lapsed is `so`.
    fn any_lease(&self, so: impl Fn(&Lease) -> bool) -> bool {
        let now = Instant::now();
        self.leases
            .values()
            .any(|lease| lease.until > now && so(lease))
    }

    /// The history of `target`, a new one when the history was another server's.
    fn history_of(&mut self, target: &Target) -> &mut History {
        if self.history.as_ref().map(|history| &history.target) != Some(target) {
            self.history = None;
        }
        self.history.get_or_insert_with(|| History {
            target: target.clone(),
            lines: VecDeque::new(),
            unread: 0,
            mentions: Vec::new(),
        })
    }

    fn history_for(&self, target: Option<&Target>) -> Option<&History> {
        self.history
            .as_ref()
            .filter(|history| Some(&history.target) == target)
    }
}

/// The leases, what the server said about chat and the lines heard. Held by [`Office`].
#[derive(Default)]
pub struct Chat {
    state: Mutex<State>,
}

impl Chat {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Starts or renews `connection`'s lease: `focused` while its window has the focus, `history_open`
    /// while its recent lines are open. True when no loop runs and the caller must start one.
    pub fn renew(&self, connection: &str, focused: bool, history_open: bool) -> bool {
        let mut state = self.lock();
        let lease = Lease {
            until: Instant::now() + LEASE,
            focused,
            reading: focused && history_open,
        };
        state.leases.insert(connection.to_owned(), lease);
        !std::mem::replace(&mut state.running, true)
    }

    /// Marks the loop started. True when it was not and the caller must start it.
    fn start(&self) -> bool {
        !std::mem::replace(&mut self.lock().running, true)
    }

    /// Whether a window with the Office page has the focus.
    pub(super) fn focused(&self) -> bool {
        self.lock().any_lease(|lease| lease.focused)
    }

    /// Ends `connection`'s lease at once.
    pub fn end(&self, connection: &str) {
        self.lock().leases.remove(connection);
    }

    /// Marks every line read. True when some were unread.
    fn mark_read(&self) -> bool {
        match self.lock().history.as_mut() {
            Some(history) if history.unread > 0 => {
                history.unread = 0;
                true
            }
            _ => false,
        }
    }

    /// Marks the lines that named the user read. True when some were not.
    fn mark_mentions_read(&self) -> bool {
        self.lock()
            .history
            .as_mut()
            .is_some_and(|history| !std::mem::take(&mut history.mentions).is_empty())
    }

    /// Counts `ids`, lines heard at `target` that name the user, until they are read; not while a
    /// window has them in front of the user. True when no window with the Office page has the focus,
    /// so the user has to be told.
    fn note_mentions(&self, target: &Target, ids: impl IntoIterator<Item = u64>) -> bool {
        let mut state = self.lock();
        let reading = state.any_lease(|lease| lease.reading);
        let focused = state.any_lease(|lease| lease.focused);
        if !reading {
            state.history_of(target).mentions.extend(ids);
        }
        !focused
    }

    /// Forgets what was heard unless it was heard at `target`. True when something was forgotten.
    fn keep_history_for(&self, target: Option<&Target>) -> bool {
        let mut state = self.lock();
        if state.history_for(target).is_some() {
            return false;
        }
        state
            .history
            .take()
            .is_some_and(|history| !history.lines.is_empty() || history.unread > 0)
    }

    /// Keeps the lines of `entries` (an entry without `text` is an interaction and is not kept) that
    /// were not heard before and were said less than [`KEEP_MS`] before `now` (the server's clock),
    /// newest [`HISTORY`] at most. `live` is false for the lines the server still kept from before and
    /// for the user's own. Returns the lines someone other than `me` said that came `live`; they are
    /// unread now when no lease was alive.
    fn hear(
        &self,
        target: &Target,
        entries: &[Value],
        me: &str,
        live: bool,
        now: u64,
    ) -> Vec<Value> {
        let mut state = self.lock();
        let watched = state.alive();
        let history = state.history_of(target);
        history.prune(now);
        let mut news = Vec::new();
        for entry in entries {
            let (Some(id), Some(_), Some(user)) = (
                entry["id"].as_u64(),
                entry["text"].as_str(),
                entry["user"].as_str(),
            ) else {
                continue;
            };
            if entry["at"]
                .as_u64()
                .is_some_and(|at| now.saturating_sub(at) > KEEP_MS)
            {
                continue;
            }
            if history
                .lines
                .iter()
                .any(|line| line["id"].as_u64() == Some(id))
            {
                continue;
            }
            history.lines.push_back(entry.clone());
            if history.lines.len() > HISTORY {
                history.lines.pop_front();
            }
            if live && user != me {
                news.push(entry.clone());
            }
        }
        if !watched {
            history.unread = history.unread.saturating_add(news.len() as u64);
        }
        news
    }

    /// The lines heard at `target` that are still kept at `now` (the server's clock), oldest first.
    fn history(&self, target: Option<&Target>, now: u64) -> Vec<Value> {
        self.with_kept(target, now, |history| {
            history.lines.iter().cloned().collect()
        })
        .unwrap_or_default()
    }

    /// How many of the lines still kept at `now` (the server's clock) are unread.
    fn unread(&self, target: Option<&Target>, now: u64) -> u64 {
        self.with_kept(target, now, |history| history.unread)
            .unwrap_or(0)
    }

    /// How many of the lines still kept at `now` named the user and were not read.
    fn mentions(&self, target: Option<&Target>, now: u64) -> u64 {
        self.with_kept(target, now, |history| history.mentions.len() as u64)
            .unwrap_or(0)
    }

    /// `read` of the history of `target`, the lines said more than [`KEEP_MS`] before `now` forgotten
    /// first; `None` when there is no history of `target`.
    fn with_kept<T>(
        &self,
        target: Option<&Target>,
        now: u64,
        read: impl FnOnce(&History) -> T,
    ) -> Option<T> {
        let mut state = self.lock();
        let history = state
            .history
            .as_mut()
            .filter(|history| Some(&history.target) == target)?;
        history.prune(now);
        Some(read(history))
    }

    /// Keeps what the server at `target` said. True when that changed.
    fn set_support(&self, target: &Target, support: Support) -> bool {
        let mut state = self.lock();
        let before = state
            .support
            .as_ref()
            .filter(|(known, _)| known == target)
            .map(|(_, support)| *support);
        state.support = Some((target.clone(), support));
        before != Some(support)
    }

    fn support_for(&self, target: Option<&Target>) -> Support {
        let state = self.lock();
        match (&state.support, target) {
            (Some((known, support)), Some(target)) if known == target => *support,
            _ => Support::Unknown,
        }
    }
}

/// The server's clock now, in milliseconds: this computer's moved by the offset the last presence
/// measured, or this computer's own until a server answered.
fn server_clock(inner: &Inner) -> u64 {
    let offset = inner.clock_offset.unwrap_or(0);
    let now = i128::from(now_ms()) + i128::from(offset);
    u64::try_from(now.max(0)).unwrap_or(u64::MAX)
}

/// Sleeps `duration`, or less when the office was turned off or moved to another server meanwhile.
async fn pause(office: &Office, target: &Target, duration: Duration) {
    let until = Instant::now() + duration;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || office.chat_target().as_ref() != Some(target) {
            return;
        }
        tokio::time::sleep(left.min(CHECK_EVERY)).await;
    }
}

impl Office {
    /// Where chat goes while the office is on with an address and an install id, connected or not.
    fn chat_target_of(&self, inner: &Inner) -> Option<Target> {
        let config = inner.config.as_ref().ok().filter(|config| config.on())?;
        let url = config.effective_url();
        let install = config.install.clone()?;
        (!url.is_empty() && !self.id.is_empty()).then(|| Target {
            url,
            user: self.id.clone(),
            install,
        })
    }

    fn chat_target(&self) -> Option<Target> {
        self.chat_target_of(&self.lock())
    }

    /// Where chat goes, only while the last presence was answered.
    fn connected_chat_target(&self) -> Option<Target> {
        let inner = self.lock();
        if inner.phase != Phase::Connected {
            return None;
        }
        self.chat_target_of(&inner)
    }

    /// Starts the chat loop unless it runs already; once started it runs until the app ends.
    pub fn start_chat(&self, services: &Arc<Services>) {
        if self.chat.start() {
            tokio::spawn(run(Arc::clone(services)));
        }
    }

    /// A window shows the Office page: starts or renews its lease, marks every line read, and starts
    /// the chat loop when none runs. The lines that named the user are read only once the window has
    /// the focus with its recent lines open.
    pub fn watch_chat(
        &self,
        services: &Arc<Services>,
        connection: &str,
        focused: bool,
        history_open: bool,
    ) {
        let start = self.chat.renew(connection, focused, history_open);
        let read = self.chat.mark_read();
        let mentions_read = focused && history_open && self.chat.mark_mentions_read();
        if read || mentions_read {
            self.push_if_changed(services);
        }
        if start {
            tokio::spawn(run(Arc::clone(services)));
        }
    }

    /// A window left the Office page: its lease ends at once.
    pub fn unwatch_chat(&self, connection: &str) {
        self.chat.end(connection);
    }

    /// `view.chat`: `unknown`, `available` or `unsupported`, for the server the office is on now.
    pub(super) fn chat_view(&self, inner: &Inner) -> &'static str {
        let target = self.chat_target_of(inner);
        self.chat.support_for(target.as_ref()).name()
    }

    /// `view.chatUnread`: how many lines someone else said at the server the office is on now while
    /// no Office page was in view.
    pub(super) fn chat_unread(&self, inner: &Inner) -> u64 {
        let target = self.chat_target_of(inner);
        self.chat.unread(target.as_ref(), server_clock(inner))
    }

    /// `view.chatMentions`: how many lines at the server the office is on now named the user and were
    /// not read.
    pub(super) fn chat_mentions(&self, inner: &Inner) -> u64 {
        let target = self.chat_target_of(inner);
        self.chat.mentions(target.as_ref(), server_clock(inner))
    }

    /// The user said something in the office: they have seen who named them.
    pub fn answered_mentions(&self, services: &Services) {
        if self.chat.mark_mentions_read() {
            self.push_if_changed(services);
        }
    }

    /// The lines heard at the server the office is on now and said in the last [`KEEP_MS`], oldest
    /// first, each as the server sent it (`GET_OFFICE_CHAT`). Empty while the office is off.
    pub fn chat_history(&self) -> Vec<Value> {
        let (target, now) = {
            let inner = self.lock();
            (self.chat_target_of(&inner), server_clock(&inner))
        };
        self.chat.history(target.as_ref(), now)
    }

    /// The server's clock now, in milliseconds, as the last presence measured it against this
    /// computer's; this computer's own until a server answered.
    fn server_clock(&self) -> u64 {
        server_clock(&self.lock())
    }

    /// Whether `text` names the user with `@`: their login, display name, or its first word. A name of
    /// someone else in the room that starts the same way and is longer is theirs, not the user's.
    fn mentioned_in(&self, text: &str) -> bool {
        let (name, others) = {
            let inner = self.lock();
            let others: Vec<String> = inner
                .people
                .as_array()
                .into_iter()
                .flatten()
                .filter(|person| person["id"].as_str() != Some(self.id.as_str()))
                .flat_map(|person| [&person["id"], &person["name"]])
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect();
            (inner.name.clone(), others)
        };
        let first = name
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        mentions(
            text,
            &[self.id.as_str(), name.as_str(), first.as_str()],
            &others,
        )
    }

    /// The name the room shows for the person `id`, or the id when the room does not list them.
    pub(super) fn name_of(&self, id: &str) -> String {
        let inner = self.lock();
        inner
            .people
            .as_array()
            .and_then(|people| people.iter().find(|person| person["id"] == id))
            .and_then(|person| person["name"].as_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(id)
            .to_owned()
    }

    /// The lines of `news` that name the user: counted until they are read, and the newest is an OS
    /// notification unless a window with the Office page has the focus.
    async fn hear_mentions(&self, services: &Services, target: &Target, news: &[Value]) {
        let named: Vec<&Value> = news
            .iter()
            .filter(|line| self.mentioned_in(line["text"].as_str().unwrap_or_default()))
            .collect();
        let Some(line) = named.last() else {
            return;
        };
        let ids = named.iter().filter_map(|line| line["id"].as_u64());
        let tell = self.chat.note_mentions(target, ids);
        self.push_if_changed(services);
        if !tell {
            return;
        }
        let speaker = self.name_of(line["user"].as_str().unwrap_or_default());
        let title = if english(services).await {
            format!("@ {speaker} tagged you in the office")
        } else {
            format!("@ {speaker} sizi ofiste etiketledi")
        };
        let body = line["text"].as_str().unwrap_or_default();
        // Never the text in a log.
        if let Err(error) = services.host.show_notification(&title, body, None).await {
            tracing::debug!(%error, "could not tell of a mention in the office");
        }
    }

    /// Says `text` in the office, already checked by the caller. `Ok(Ok(_))` with the message as the
    /// server keeps it, `Ok(Err(_))` when the server said no (`noChat` when it has no chat), an error
    /// when it could not be asked.
    pub async fn say(&self, text: &str) -> Result<Result<Value, Refused>, String> {
        let target = self
            .connected_chat_target()
            .ok_or_else(|| NOT_CONNECTED.to_owned())?;
        let body = json!({
            "protocol": PROTOCOL,
            "user": target.user,
            "install": target.install,
            "text": text,
        });
        let (status, answer) = send(&target.url, "/v1/chat", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            self.chat.set_support(&target, Support::Unsupported);
            return Ok(Err(Refused {
                code: NO_CHAT.to_owned(),
                reason: NO_CHAT_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return match answer["code"].as_str() {
                Some(code) => Ok(Err(Refused {
                    code: code.to_owned(),
                    reason: answer["error"].as_str().unwrap_or_default().to_owned(),
                })),
                None => Err(refusal_text(status, &answer)),
            };
        }
        let message = answer
            .get("message")
            .filter(|message| message.is_object())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        self.chat.set_support(&target, Support::Available);
        // In the history at once; the wait brings it again and it is kept once.
        let now = self.server_clock();
        self.chat.hear(
            &target,
            std::slice::from_ref(&message),
            &self.id,
            false,
            now,
        );
        Ok(Ok(message))
    }

    /// Sends the user's figure to `target` to do `kind` there, both already checked by the caller.
    /// `Ok(Ok(_))` with the interaction as the server keeps it, `Ok(Err(_))` when the server said no
    /// (`noInteractions` when it is older than interactions), an error when it could not be asked.
    pub async fn interact(
        &self,
        kind: &str,
        target: &str,
    ) -> Result<Result<Value, Refused>, String> {
        let to = self
            .connected_chat_target()
            .ok_or_else(|| NOT_CONNECTED_TO_ACT.to_owned())?;
        let body = json!({
            "protocol": PROTOCOL,
            "user": to.user,
            "install": to.install,
            "kind": kind,
            "target": target,
        });
        let (status, answer) = send(&to.url, "/v1/interact", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_INTERACTIONS.to_owned(),
                reason: NO_INTERACTIONS_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return match answer["code"].as_str() {
                Some(code) => Ok(Err(Refused {
                    code: code.to_owned(),
                    reason: answer["error"].as_str().unwrap_or_default().to_owned(),
                })),
                None => Err(refusal_text(status, &answer)),
            };
        }
        answer
            .get("interaction")
            .filter(|interaction| interaction.is_object())
            .cloned()
            .map(Ok)
            .ok_or_else(|| WRONG_ANSWER.to_owned())
    }
}

/// What one wait answered: the server's messages, as it sent them, and its newest id.
#[derive(Debug)]
struct Heard {
    messages: Vec<Value>,
    newest: u64,
    /// The room changed (a song was put on): the presence answer tells what. Absent from an older
    /// server, which leaves it to the next presence.
    room: bool,
}

#[derive(Debug)]
enum Failure {
    /// The server answered 404: it has no chat.
    NoChat,
    Other(String),
}

/// One long poll of `/v1/chat/wait`. With no `after` it asks for the lines the server still keeps
/// (`recent`); a server from before that answers none.
async fn wait_once(target: &Target, after: Option<u64>) -> Result<Heard, Failure> {
    let body = json!({
        "protocol": PROTOCOL,
        "user": target.user,
        "install": target.install,
        "after": after,
        "recent": after.is_none(),
    });
    let url = format!("{}/v1/chat/wait", target.url.trim_end_matches('/'));
    let failed = |error: reqwest::Error| {
        Failure::Other(if error.is_timeout() {
            "The office server's chat did not answer in time.".to_owned()
        } else {
            "The office server's chat could not be reached.".to_owned()
        })
    };
    let mut response = client()
        .post(&url)
        // The client's own timeout is for short requests; a wait is held on purpose.
        .timeout(WAIT_TIMEOUT)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(failed)?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(Failure::Other(
                "The office server's answer was too large.".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status == 404 && answer["code"].as_str().is_none() {
        return Err(Failure::NoChat);
    }
    if !(200..300).contains(&status) {
        return Err(Failure::Other(refusal_text(status, &answer)));
    }
    let wrong = || Failure::Other(WRONG_ANSWER.to_owned());
    if answer["protocol"].as_u64() != Some(PROTOCOL) {
        return Err(wrong());
    }
    let newest = answer["newest"].as_u64().ok_or_else(wrong)?;
    let messages = answer["messages"].as_array().cloned().ok_or_else(wrong)?;
    Ok(Heard {
        messages,
        newest,
        room: answer["room"] == true,
    })
}

/// Completes when the wait for `target` is no longer wanted: the office was turned off or moved to
/// another server or install.
async fn unwanted(office: &Office, target: &Target) {
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        if office.chat_target().as_ref() != Some(target) {
            return;
        }
    }
}

/// Whether `text` has `@` followed by one of `names` (case aside) and then no letter or digit, and no
/// longer one of `others` there: `@Can Demir` names Can Demir, not every Can.
fn mentions(text: &str, names: &[&str], others: &[String]) -> bool {
    let text = fold(text);
    let folded = |name: &str| Some(fold(name.trim())).filter(|name| !name.is_empty());
    let names: Vec<String> = names.iter().filter_map(|name| folded(name)).collect();
    let others: Vec<String> = others.iter().filter_map(|name| folded(name)).collect();
    text.match_indices('@').any(|(at, _)| {
        let rest = &text[at + 1..];
        let longest = |names: &[String]| {
            names
                .iter()
                .filter(|name| {
                    rest.strip_prefix(name.as_str())
                        .is_some_and(|after| !after.starts_with(char::is_alphanumeric))
                })
                .map(String::len)
                .max()
        };
        longest(&names).is_some_and(|mine| longest(&others).is_none_or(|theirs| theirs <= mine))
    })
}

/// `text` in lower case with the Turkish i's as one: `İ`, `I`, `ı` and `i` are the same letter here.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .replace('\u{307}', "")
        .replace('\u{131}', "i")
}

/// Whether the user chose English for the app; a notification is in Turkish otherwise, as the
/// review notifications are.
pub(super) async fn english(services: &Services) -> bool {
    services
        .settings
        .read_file()
        .await
        .get("uiLanguage")
        .and_then(Value::as_str)
        == Some("english")
}

fn backoff(failures: u32) -> Duration {
    FIRST_BACKOFF
        .saturating_mul(1 << failures.saturating_sub(1).min(4))
        .min(MAX_BACKOFF)
}

/// The chat loop, from the app's start to its end: while the office is on and connected, one long
/// poll after another to its server, each answer that has entries pushed to every window as
/// `OFFICE_CHAT` and its lines kept for the history. Started by the office's own loop, or by the
/// first lease (`WATCH_OFFICE_CHAT`) where that loop does not run.
pub async fn run(services: Arc<Services>) {
    let office = Arc::clone(&services.office);
    let mut after: Option<u64> = None;
    let mut aimed: Option<Target> = None;
    let mut failures: u32 = 0;
    loop {
        let current = office.chat_target();
        // Turned off or moved: what was heard at the server before is forgotten, unread included.
        if office.chat.keep_history_for(current.as_ref()) {
            office.push_if_changed(&services);
        }
        if current.is_none() {
            // Turned on again, it starts from what the server keeps, not from where it stopped.
            aimed = None;
        }
        let Some(target) = office.connected_chat_target() else {
            tokio::time::sleep(CHECK_EVERY).await;
            continue;
        };
        if aimed.as_ref() != Some(&target) {
            // Another server or install: start from what it still keeps, as history.
            after = None;
            failures = 0;
            aimed = Some(target.clone());
        }
        let heard = tokio::select! {
            heard = wait_once(&target, after) => heard,
            () = unwanted(&office, &target) => continue,
        };
        // The office may have been turned off or moved while the wait was out.
        if office.chat_target().as_ref() != Some(&target) {
            continue;
        }
        match heard {
            Ok(heard) => {
                failures = 0;
                // The first answer at a server is what it kept from before: history, not news.
                let live = after.is_some();
                after = Some(heard.newest);
                if heard.room {
                    office.wake();
                }
                if office.chat.set_support(&target, Support::Available) {
                    office.push_if_changed(&services);
                }
                if !heard.messages.is_empty() {
                    let now = office.server_clock();
                    let news = office
                        .chat
                        .hear(&target, &heard.messages, &office.id, live, now);
                    let mut payload = Map::new();
                    payload.insert("messages".into(), Value::Array(heard.messages));
                    if !live {
                        payload.insert("recent".into(), true.into());
                    }
                    services.broadcast(MessageType::OFFICE_CHAT, payload);
                    if !news.is_empty() {
                        office.push_if_changed(&services);
                        office.hear_mentions(&services, &target, &news).await;
                    }
                }
            }
            Err(Failure::NoChat) => {
                if office.chat.set_support(&target, Support::Unsupported) {
                    tracing::info!("the office server has no chat");
                    office.push_if_changed(&services);
                }
                pause(&office, &target, NO_CHAT_AGAIN).await;
            }
            Err(Failure::Other(error)) => {
                if failures == 0 {
                    tracing::info!(%error, "the office chat could not be read");
                }
                failures = failures.saturating_add(1);
                pause(&office, &target, backoff(failures)).await;
            }
        }
    }
}

/// The user's line as the server takes it: trimmed, 1 to [`MAX_TEXT_CHARS`] characters, one line,
/// no control characters. The error says what is wrong.
pub fn checked_text(text: &str) -> Result<&str, String> {
    let text = text.trim();
    let count = text.chars().count();
    if count == 0 {
        return Err("text must not be empty".to_owned());
    }
    if count > MAX_TEXT_CHARS {
        return Err(format!("text must be at most {MAX_TEXT_CHARS} characters"));
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("text must be one line without control characters".to_owned());
    }
    Ok(text)
}

/// An interaction as the server takes it: `kind` 1 to [`MAX_KIND_CHARS`] lower-case letters and
/// digits starting with a letter, `target` 1 to [`MAX_TARGET_CHARS`] lower-case letters, digits and
/// dots. The error says which is wrong.
pub fn checked_interaction(kind: &str, target: &str) -> Result<(), String> {
    let named = kind.len() <= MAX_KIND_CHARS
        && kind.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && kind
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !named {
        return Err(format!(
            "kind must be 1 to {MAX_KIND_CHARS} lower-case letters and digits, starting with a letter"
        ));
    }
    let aimed = !target.is_empty()
        && target.len() <= MAX_TARGET_CHARS
        && target
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.');
    if !aimed {
        return Err(format!(
            "target must be 1 to {MAX_TARGET_CHARS} lower-case letters, digits and dots"
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
