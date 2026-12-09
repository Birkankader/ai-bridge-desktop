//! The office's chat from this app's side (docs/desktop/OFFICE.md, "Chat"): a line the user types
//! goes to the office server (`SEND_OFFICE_CHAT`), and while an Office page is open the lines everyone
//! says come back through the server's long poll and go to every window (`OFFICE_CHAT`), where they
//! become speech bubbles. Nothing of it is written to disk, and its text is never logged.
//!
//! A window that shows the Office page holds a lease (`WATCH_OFFICE_CHAT`): `watching: true` when the
//! page opens and again every ~20 seconds while it is in view; a lease lapses [`LEASE`] after its last
//! renewal, or at once with `watching: false`. One loop for the whole app asks the server for new
//! lines while any lease is alive and the office is on and connected, and ends with the last lease.

use super::{
    client, refusal_text, send, Inner, Office, Phase, Refused, MAX_BODY, PROTOCOL, WRONG_ANSWER,
};
use crate::protocol::MessageType;
use crate::services::Services;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// How long a window's lease lasts without being renewed.
pub const LEASE: Duration = Duration::from_secs(45);
/// The most characters of one line, after trimming; the server's limit.
pub const MAX_TEXT_CHARS: usize = 280;
/// The code of a refusal from a server that has no chat (it answers 404).
pub const NO_CHAT: &str = "noChat";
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

#[derive(Default)]
struct State {
    /// Per connection, when its lease lapses.
    leases: HashMap<String, Instant>,
    /// Whether the loop runs.
    running: bool,
    /// What the server said about chat, for the address and install it was asked as.
    support: Option<(Target, Support)>,
}

/// The leases and what the server said about chat. Held by [`Office`].
#[derive(Default)]
pub struct Chat {
    state: Mutex<State>,
    /// Told when a lease ends, so the loop stops at once rather than at its next look.
    ended: Notify,
}

impl Chat {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Starts or renews `connection`'s lease. True when no loop runs and the caller must start one.
    pub fn renew(&self, connection: &str) -> bool {
        let mut state = self.lock();
        state
            .leases
            .insert(connection.to_owned(), Instant::now() + LEASE);
        !std::mem::replace(&mut state.running, true)
    }

    /// Ends `connection`'s lease at once.
    pub fn end(&self, connection: &str) {
        let ended = self.lock().leases.remove(connection).is_some();
        if ended {
            self.ended.notify_one();
        }
    }

    /// Whether a lease is alive.
    fn alive(&self) -> bool {
        let now = Instant::now();
        self.lock().leases.values().any(|until| *until > now)
    }

    /// Whether the loop goes on: a lease is alive. When none is, the loop is marked stopped in the
    /// same step, so a lease that starts right after starts a new loop.
    fn keep_running(&self) -> bool {
        let mut state = self.lock();
        let now = Instant::now();
        state.leases.retain(|_, until| *until > now);
        if state.leases.is_empty() {
            state.running = false;
        }
        state.running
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

    /// Sleeps `duration`, or less when every lease ended meanwhile.
    async fn pause(&self, duration: Duration) {
        let until = Instant::now() + duration;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || !self.alive() {
                return;
            }
            tokio::select! {
                () = tokio::time::sleep(left.min(CHECK_EVERY)) => {}
                () = self.ended.notified() => return,
            }
        }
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

    /// A window shows the Office page: starts or renews its lease, and the chat loop when none runs.
    pub fn watch_chat(&self, services: &Arc<Services>, connection: &str) {
        if self.chat.renew(connection) {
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
        Ok(Ok(message))
    }
}

/// What one wait answered: the server's messages, as it sent them, and its newest id.
#[derive(Debug)]
struct Heard {
    messages: Vec<Value>,
    newest: u64,
}

#[derive(Debug)]
enum Failure {
    /// The server answered 404: it has no chat.
    NoChat,
    Other(String),
}

/// One long poll of `/v1/chat/wait`.
async fn wait_once(target: &Target, after: Option<u64>) -> Result<Heard, Failure> {
    let body = json!({
        "protocol": PROTOCOL,
        "user": target.user,
        "install": target.install,
        "after": after,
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
    Ok(Heard { messages, newest })
}

/// Completes when the wait for `target` is no longer wanted: every lease lapsed, or the office was
/// turned off or moved to another server or install.
async fn unwanted(office: &Office, target: &Target) {
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        if !office.chat.alive() || office.chat_target().as_ref() != Some(target) {
            return;
        }
    }
}

fn backoff(failures: u32) -> Duration {
    FIRST_BACKOFF
        .saturating_mul(1 << failures.saturating_sub(1).min(4))
        .min(MAX_BACKOFF)
}

/// The chat loop: while a lease is alive, one long poll after another to the office the app is
/// connected to, each answer that has messages pushed to every window as `OFFICE_CHAT`. Started by
/// the first lease (`WATCH_OFFICE_CHAT`) and ended by the last.
pub async fn run(services: Arc<Services>) {
    let office = Arc::clone(&services.office);
    let mut after: Option<u64> = None;
    let mut aimed: Option<Target> = None;
    let mut failures: u32 = 0;
    while office.chat.keep_running() {
        let Some(target) = office.connected_chat_target() else {
            office.chat.pause(CHECK_EVERY).await;
            continue;
        };
        if aimed.as_ref() != Some(&target) {
            // Another server or install: start from its newest line, not from what was said before.
            after = None;
            failures = 0;
            aimed = Some(target.clone());
        }
        let heard = tokio::select! {
            heard = wait_once(&target, after) => heard,
            () = office.chat.ended.notified() => continue,
            () = unwanted(&office, &target) => continue,
        };
        // The office may have been turned off or moved while the wait was out.
        if office.chat_target().as_ref() != Some(&target) {
            continue;
        }
        match heard {
            Ok(heard) => {
                failures = 0;
                after = Some(heard.newest);
                if office.chat.set_support(&target, Support::Available) {
                    office.push_if_changed(&services);
                }
                if !heard.messages.is_empty() {
                    let mut payload = Map::new();
                    payload.insert("messages".into(), Value::Array(heard.messages));
                    services.broadcast(MessageType::OFFICE_CHAT, payload);
                }
            }
            Err(Failure::NoChat) => {
                if office.chat.set_support(&target, Support::Unsupported) {
                    tracing::info!("the office server has no chat");
                    office.push_if_changed(&services);
                }
                office.chat.pause(NO_CHAT_AGAIN).await;
            }
            Err(Failure::Other(error)) => {
                if failures == 0 {
                    tracing::info!(%error, "the office chat could not be read");
                }
                failures = failures.saturating_add(1);
                office.chat.pause(backoff(failures)).await;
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

#[cfg(test)]
pub(crate) mod tests;
