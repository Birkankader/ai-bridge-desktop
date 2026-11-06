//! The messages waiting in a built-in chat's queue, kept on disk so that a restart does not lose
//! them: `<chat folder>/queue.json`.
//!
//! ```json
//! { "version": 1,
//!   "waiting": [ { "userMessageId": "..", "prompt": { "content": "..", "attachments": [..], "inputMode": "..", "model": ".." },
//!                  "goal": "..", "queuedAt": "2026-11-06T10:00:00.000Z" } ],
//!   "held":    [ { ...the same, "heldAt": "2026-11-06T11:00:00.000Z" } ] }
//! ```
//!
//! `waiting` is written only by the running app, from the limiter's own list, and mirrors the queue.
//! When the app starts again, every `waiting` entry becomes `held`: the turn it waited behind was cut
//! off and the permission mode may have changed, so **nothing is sent by itself**. A held message
//! comes back in the queue bar and is sent, edited or removed only by the user. The `prompt` is the
//! [`QueuedPrompt`] exactly as the window sent it: attachments are never re-modelled.
//!
//! # Not under the limiter's lock
//!
//! The limiter reports every change of the queue while it holds its lock, so the hook it is given
//! ([`QueueSignal::changed`]) only sets a flag and wakes the writer. The writer asks the limiter for
//! the waiting messages itself, outside the hook, and writes only when the bytes differ from the last
//! write of that chat, so the many changes that are not about a waiting message cost nothing.
//!
//! # Not lost on the way out
//!
//! [`QueueKeeper::flush_and_close`] writes every chat's waiting list synchronously before the limiter
//! is shut down (which cancels what waits and reports it), and then writes nothing more.
//! [`QueueKeeper::hold_all`] moves the waiting messages to `held` before a restart of the core
//! cancels them.
//!
//! # Kept until the journal has it
//!
//! A turn's message leaves the file once its `turn_started` record is on disk. While the disk refuses
//! that record it waits in the journal's memory, and the keeper keeps its own copy in `waiting`
//! ([`QueueKeeper::keep_until_saved`]) until the journal says where the record went
//! ([`QueueKeeper::saved`]), whatever happens to the turn meanwhile: Stop does not take the copy away,
//! and a restart of the core does not hold the message, because the conversation already has it.
//! A crash before then leaves the copy in the file, and the next start holds it unless the journal
//! or the records it set aside have it.
//!
//! A file that cannot be read is kept as `queue.json.bad` and the chat has no held messages. A
//! message of more than [`MAX_ENTRY_BYTES`] (large images) is not kept, and the file stops growing at
//! [`MAX_DOCUMENT_BYTES`]; both are logged by chat id, never by content.

use super::store::{valid_id, Store};
use crate::paths::Paths;
use crate::protocol::MessageType;
use crate::sessions::LiveSessions;
use crate::settings::atomic_json::atomic_write_bytes;
use crate::tasks::{QueuedPrompt, TaskLimiter};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, OnceCell};

/// The file next to a chat's journal.
pub const QUEUE_FILE: &str = "queue.json";
const BAD_FILE: &str = "queue.json.bad";
const VERSION: u64 = 1;
/// One waiting message past this many serialized bytes is not kept.
pub const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;
/// The file as a whole stops taking messages past this many bytes.
pub const MAX_DOCUMENT_BYTES: usize = 64 * 1024 * 1024;
/// What is remembered of a message that is not (or not yet) seen waiting is forgotten after this long.
const SEEN_KEPT: Duration = Duration::from_secs(120);
/// Changes that arrive within this are written together.
const COALESCE: Duration = Duration::from_millis(25);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// What the limiter's change hook touches: a flag and a wake-up, nothing that could lock the
/// limiter again.
#[derive(Default)]
pub struct QueueSignal {
    dirty: AtomicBool,
    wake: Notify,
}

impl QueueSignal {
    /// The queue changed. Safe under the limiter's lock.
    pub fn changed(&self) {
        self.dirty.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }
}

/// One chat the keeper knows: where its folder is, what it holds back and what it remembers about
/// the messages that wait.
struct Chat {
    dir: PathBuf,
    /// The limiter's waiting list is read for this chat (a send was admitted and nothing has taken
    /// the chat out of the keeper's hands since).
    tracking: bool,
    /// Counts `track` calls: a chat is dropped only when none came in while it was written.
    generation: u64,
    /// What is known about each message of this chat that was sent and may still wait, by message id.
    seen: HashMap<String, Seen>,
    /// Held messages in the shape they have in the file.
    held: Vec<Value>,
    /// Messages whose `turn_started` record waits in the journal's memory for the disk, in the shape of
    /// a waiting entry. Written with the waiting ones until the record is on disk.
    unsaved: Vec<Value>,
    /// Digest of the bytes last written (or of the absence of the file).
    digest: Option<[u8; 32]>,
}

/// What the keeper learned when a send was admitted.
struct Seen {
    goal: Option<String>,
    queued_at: String,
    at: Instant,
}

impl Chat {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            tracking: false,
            generation: 0,
            seen: HashMap::new(),
            held: Vec::new(),
            unsaved: Vec::new(),
            digest: None,
        }
    }
}

/// The queue files of the built-in chats. One per [`crate::Services`].
pub struct QueueKeeper {
    store: Store,
    limiter: TaskLimiter,
    sessions: Arc<LiveSessions>,
    signal: Arc<QueueSignal>,
    chats: Mutex<HashMap<String, Chat>>,
    /// One snapshot-and-write at a time, so an older snapshot never lands after a newer one.
    writing: Mutex<()>,
    closed: AtomicBool,
    ready: OnceCell<()>,
}

/// A parsed `queue.json`.
struct Document {
    waiting: Vec<Value>,
    held: Vec<Value>,
}

fn valid_entry(entry: &Value) -> bool {
    entry["userMessageId"]
        .as_str()
        .is_some_and(|id| !id.is_empty())
        && entry["prompt"].is_object()
        && entry["prompt"]["content"].is_string()
}

fn parse(bytes: &[u8]) -> Option<Document> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value["version"] != json!(VERSION) {
        return None;
    }
    let list = |key: &str| -> Option<Vec<Value>> {
        let all = value.get(key)?.as_array()?;
        all.iter().all(valid_entry).then(|| all.clone())
    };
    Some(Document {
        waiting: list("waiting")?,
        held: list("held")?,
    })
}

fn digest_of(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// What the file holds for no messages at all.
fn absent_digest() -> [u8; 32] {
    digest_of(b"")
}

/// The file's bytes for these lists, leaving out what the caps refuse. `None` when both lists are
/// empty: the file is then removed instead.
fn serialize(session: &str, waiting: &[Value], held: &[Value]) -> Option<Vec<u8>> {
    let mut budget = MAX_DOCUMENT_BYTES.saturating_sub(256);
    let mut keep = |entries: &[Value]| -> Vec<Value> {
        let mut kept = Vec::new();
        for entry in entries {
            let size = serde_json::to_vec(entry).map_or(usize::MAX, |bytes| bytes.len());
            if size > MAX_ENTRY_BYTES {
                tracing::warn!(
                    session,
                    "a waiting message is too large to keep across a restart"
                );
                continue;
            }
            if size > budget {
                tracing::warn!(
                    session,
                    "the queue file is full; later messages are not kept"
                );
                break;
            }
            budget -= size;
            kept.push(entry.clone());
        }
        kept
    };
    let held = keep(held);
    let waiting = keep(waiting);
    if waiting.is_empty() && held.is_empty() {
        return None;
    }
    serde_json::to_vec(&json!({ "version": VERSION, "waiting": waiting, "held": held })).ok()
}

/// Writes the file, or removes it when there is nothing to keep. The digest of what is on disk
/// afterwards.
fn write_bytes(dir: &Path, bytes: Option<Vec<u8>>) -> std::io::Result<[u8; 32]> {
    let path = dir.join(QUEUE_FILE);
    match bytes {
        Some(bytes) => {
            atomic_write_bytes(&path, &bytes, true)?;
            Ok(digest_of(&bytes))
        }
        None => {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            Ok(absent_digest())
        }
    }
}

/// The ids of these entries that a `turn_started` record of the chat already holds, in the journal or
/// in the records a closing journal set aside (`journal.held.jsonl`, which the next open takes
/// back). Read only, and only for a chat that had a queue file; a line that does not parse is
/// passed over. A message whose turn is not on disk stays held: it is never sent by itself.
fn journaled_messages(dir: &Path, entries: &[Value]) -> std::collections::HashSet<String> {
    let mut wanted: std::collections::HashSet<&str> = entries
        .iter()
        .filter_map(|entry| entry["userMessageId"].as_str())
        .collect();
    let mut found = std::collections::HashSet::new();
    for name in ["journal.jsonl", "journal.held.jsonl"] {
        if wanted.is_empty() {
            break;
        }
        let Ok(bytes) = std::fs::read(dir.join(name)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines() {
            if !line.contains("\"turn_started\"") || !wanted.iter().any(|id| line.contains(id)) {
                continue;
            }
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if record["event"]["type"] != "turn_started" {
                continue;
            }
            if let Some(id) = record["event"]["messageId"].as_str() {
                if wanted.remove(id) {
                    found.insert(id.to_owned());
                }
            }
        }
    }
    found
}

/// Sets the time a message was held on an entry that has none.
fn held_now(mut entry: Value) -> Value {
    if let Some(object) = entry.as_object_mut() {
        object.insert("heldAt".into(), Value::from(crate::time::iso_now()));
    }
    entry
}

impl QueueKeeper {
    /// Must be called inside a Tokio runtime: it starts the writer.
    pub fn new(
        paths: &Paths,
        limiter: TaskLimiter,
        sessions: Arc<LiveSessions>,
        signal: Arc<QueueSignal>,
    ) -> Arc<Self> {
        let keeper = Arc::new(Self {
            store: Store::new(paths),
            limiter,
            sessions,
            signal: Arc::clone(&signal),
            chats: Mutex::new(HashMap::new()),
            writing: Mutex::new(()),
            closed: AtomicBool::new(false),
            ready: OnceCell::new(),
        });
        let weak: Weak<Self> = Arc::downgrade(&keeper);
        tokio::spawn(async move {
            loop {
                signal.wake.notified().await;
                tokio::time::sleep(COALESCE).await;
                let Some(keeper) = weak.upgrade() else { break };
                if keeper.closed.load(Ordering::SeqCst) {
                    break;
                }
                keeper.ready().await;
                if signal.dirty.swap(false, Ordering::SeqCst) {
                    let worker = Arc::clone(&keeper);
                    let _ = tokio::task::spawn_blocking(move || worker.flush()).await;
                }
            }
        });
        keeper
    }

    /// Resolves once the files of the last run have been read. Nothing is written before.
    pub async fn ready(self: &Arc<Self>) {
        self.ready
            .get_or_init(|| async {
                let keeper = Arc::clone(self);
                if tokio::task::spawn_blocking(move || keeper.load_at_start())
                    .await
                    .is_err()
                {
                    tracing::warn!("the queue files of the last run could not be read");
                }
            })
            .await;
    }

    /// Scans `native-sessions/*/*/queue.json`: what waited when the app last ran is held now.
    fn load_at_start(&self) {
        for folder in self.store.project_directories().unwrap_or_default() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let dir = entry.path();
                let file = dir.join(QUEUE_FILE);
                if !file.is_file() {
                    continue;
                }
                let session = entry.file_name().to_string_lossy().into_owned();
                if valid_id(&session) {
                    self.load_one(&session, dir, &file);
                }
            }
        }
    }

    fn load_one(&self, session: &str, dir: PathBuf, file: &Path) {
        let Some(document) = std::fs::read(file).ok().and_then(|bytes| parse(&bytes)) else {
            tracing::warn!(
                session,
                "queue.json could not be read; it is kept as queue.json.bad"
            );
            let bad = dir.join(BAD_FILE);
            let _ = std::fs::remove_file(&bad);
            if let Err(error) = std::fs::rename(file, &bad) {
                tracing::warn!(session, %error, "queue.json could not be set aside");
            }
            return;
        };
        let mut held = document.held;
        held.extend(document.waiting.into_iter().map(held_now));
        // The app stopped after a turn's `turn_started` reached the disk and before the queue let go
        // of the same message: the chat's history has it, so it is not held a second time.
        let journaled = journaled_messages(&dir, &held);
        if !journaled.is_empty() {
            held.retain(|entry| {
                !entry["userMessageId"]
                    .as_str()
                    .is_some_and(|id| journaled.contains(id))
            });
        }
        // `writing` before `chats`, as everywhere else.
        let _writing = lock(&self.writing);
        let mut chats = lock(&self.chats);
        let chat = chats
            .entry(session.to_owned())
            .or_insert_with(|| Chat::new(dir.clone()));
        chat.held.extend(held);
        match write_bytes(&chat.dir, serialize(session, &[], &chat.held)) {
            Ok(digest) => chat.digest = Some(digest),
            Err(error) => tracing::warn!(session, %error, "queue.json could not be rewritten"),
        }
    }

    /// A send to a built-in chat was admitted: its waiting list is the keeper's from now on. `goal`
    /// is what the send carried. Call after the message was enqueued, not before: a writer pass
    /// between a `track` and the enqueue finds nothing waiting and lets go of the chat. Call after
    /// [`Self::ready`].
    pub fn track(&self, cwd: &str, session: &str, user_message_id: &str, goal: Option<&str>) {
        let Ok(dir) = self.store.directory(cwd, session) else {
            return;
        };
        {
            let mut chats = lock(&self.chats);
            let chat = chats
                .entry(session.to_owned())
                .or_insert_with(|| Chat::new(dir));
            chat.tracking = true;
            chat.generation += 1;
            chat.seen.insert(
                user_message_id.to_owned(),
                Seen {
                    goal: goal.map(str::to_owned),
                    queued_at: crate::time::iso_now(),
                    at: Instant::now(),
                },
            );
        }
        self.signal.changed();
    }

    /// The messages a chat holds from before a restart, each with its prompt flattened the way a
    /// queued message is listed, plus `sessionId`, `userMessageId`, `goal`, `queuedAt`, `heldAt`.
    pub fn held_messages(&self, session: &str) -> Vec<Value> {
        let chats = lock(&self.chats);
        chats
            .get(session)
            .map(|chat| {
                chat.held
                    .iter()
                    .map(|entry| listed(session, entry))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Takes one held message out: it was sent again, or the user removed it. `true` when it was
    /// held. The views of the chat are told.
    pub fn release_held(&self, session: &str, user_message_id: &str) -> bool {
        let released = {
            let mut chats = lock(&self.chats);
            let Some(chat) = chats.get_mut(session) else {
                return false;
            };
            let before = chat.held.len();
            chat.held
                .retain(|entry| entry["userMessageId"] != json!(user_message_id));
            chat.held.len() != before
        };
        if released {
            self.flush_session(session);
            self.push_held(session);
        }
        released
    }

    fn push_held(&self, session: &str) {
        let mut payload = Map::new();
        payload.insert("sessionId".into(), Value::from(session));
        payload.insert(
            "heldMessages".into(),
            Value::Array(self.held_messages(session)),
        );
        self.sessions.broadcast_to_session(
            session,
            MessageType::NATIVE_HELD_MESSAGES,
            payload,
            None,
        );
    }

    /// Before the core restarts and cancels every queue: what waits becomes held, so the
    /// cancellations that follow erase nothing.
    pub fn hold_all(&self) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let tracked: Vec<String> = lock(&self.chats)
            .iter()
            .filter(|(_, chat)| chat.tracking)
            .map(|(id, _)| id.clone())
            .collect();
        for session in tracked {
            let waiting = self.limiter.waiting_messages(&session);
            {
                let mut chats = lock(&self.chats);
                let Some(chat) = chats.get_mut(&session) else {
                    continue;
                };
                // A message the conversation already has is not held: its turn started.
                let entries: Vec<Value> = waiting
                    .iter()
                    .filter(|(id, _)| !is_listed(&chat.unsaved, id))
                    .map(|(id, prompt)| held_now(entry_of(chat, id, prompt)))
                    .collect();
                chat.held.extend(entries);
                chat.tracking = false;
                chat.generation += 1;
            }
            self.flush_session(&session);
            self.push_held(&session);
        }
    }

    /// The turn of a message that waited wrote its `turn_started` record, and the disk refuses it: the
    /// record waits in the journal's memory. The keeper keeps the message's copy from here on, until
    /// [`Self::saved`] says where the record went, so that a Stop or a restart of the core that ends the
    /// turn neither removes the copy nor holds the message. Call while the limiter still lists the
    /// message as waiting, then let the limiter go of it. `false` when the limiter does not list it or
    /// the keeper is closed; the limiter then keeps it.
    pub fn keep_until_saved(&self, cwd: &str, session: &str, user_message_id: &str) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        let Ok(dir) = self.store.directory(cwd, session) else {
            return false;
        };
        // The limiter is asked with no keeper lock held.
        let Some((_, prompt)) = self
            .limiter
            .waiting_messages(session)
            .into_iter()
            .find(|(id, _)| id == user_message_id)
        else {
            return false;
        };
        let mut chats = lock(&self.chats);
        let chat = chats
            .entry(session.to_owned())
            .or_insert_with(|| Chat::new(dir));
        if !is_listed(&chat.unsaved, user_message_id) {
            let entry = entry_of(chat, user_message_id, &prompt);
            chat.unsaved.push(entry);
        }
        true
    }

    /// Where the record of a message [`Self::keep_until_saved`] kept went. On disk: the copy goes. Lost
    /// with the journal handle that held it: the conversation does not have the message, so it is held
    /// like one a restart cut off, to be sent again only when the user chooses. Called with a journal
    /// locked, so it takes no lock a journal is ever held under; the writer writes the file.
    pub fn saved(&self, session: &str, user_message_id: &str, on_disk: bool) {
        let lost = {
            let mut chats = lock(&self.chats);
            let Some(chat) = chats.get_mut(session) else {
                return;
            };
            let Some(at) = chat
                .unsaved
                .iter()
                .position(|entry| entry["userMessageId"] == json!(user_message_id))
            else {
                return;
            };
            let entry = chat.unsaved.remove(at);
            if !on_disk {
                tracing::warn!(
                    session,
                    "a message's turn could not be saved; it is held to be sent again"
                );
                chat.held.push(held_now(entry));
            }
            !on_disk
        };
        self.signal.changed();
        if lost {
            self.push_held(session);
        }
    }

    /// The app is quitting: writes every chat's current waiting list now and then writes nothing
    /// more, so the cancellations of the shutdown erase nothing. Call before the limiter's
    /// shutdown.
    pub fn flush_and_close(&self) {
        let _writing = lock(&self.writing);
        self.flush_locked();
        self.closed.store(true, Ordering::SeqCst);
    }

    /// The chat was deleted; its folder goes with it.
    pub fn forget(&self, session: &str) {
        // Behind `writing`, so no pass for this chat is in flight and none can bring the folder
        // back; call it before the folder is removed.
        let _writing = lock(&self.writing);
        lock(&self.chats).remove(session);
    }

    /// Writes every chat whose file differs from what the queue says now.
    pub fn flush(&self) {
        let _writing = lock(&self.writing);
        self.flush_locked();
    }

    fn flush_session(&self, session: &str) {
        let _writing = lock(&self.writing);
        let _ = self.write_chat(session);
    }

    /// A send was admitted and tracked: its chat's file is written now, so the send is not
    /// acknowledged before a copy of the message is on disk. The limiter still lists the message
    /// (it waits, or its turn has not written `turn_started` to disk yet). An error means the file
    /// could not be written and the send must be refused.
    pub fn save_admitted(&self, session: &str) -> Result<(), String> {
        let _writing = lock(&self.writing);
        self.write_chat(session)
            .map_err(|error| format!("The message could not be saved: {error}"))
    }

    fn flush_locked(&self) {
        let sessions: Vec<String> = lock(&self.chats).keys().cloned().collect();
        for session in sessions {
            let _ = self.write_chat(&session);
        }
    }

    /// One snapshot and write of one chat. The caller holds `writing`. An error when the file could
    /// not be written (or the keeper is closed); the digest then stays, so the next change retries.
    fn write_chat(&self, session: &str) -> Result<(), String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err("the app is closing".into());
        }
        let (dir, tracking, generation, held, unsaved, digest) = {
            let chats = lock(&self.chats);
            let Some(chat) = chats.get(session) else {
                return Ok(());
            };
            (
                chat.dir.clone(),
                chat.tracking,
                chat.generation,
                chat.held.clone(),
                chat.unsaved.clone(),
                chat.digest,
            )
        };
        // The limiter is asked with no keeper lock held.
        let waiting_now = if tracking {
            self.limiter.waiting_messages(session)
        } else {
            Vec::new()
        };
        let waiting: Vec<Value> = {
            let mut chats = lock(&self.chats);
            let Some(chat) = chats.get_mut(session) else {
                return Ok(());
            };
            let now = Instant::now();
            let ids: Vec<&String> = waiting_now.iter().map(|(id, _)| id).collect();
            chat.seen
                .retain(|id, seen| ids.contains(&id) || now.duration_since(seen.at) < SEEN_KEPT);
            waiting_now
                .iter()
                .filter(|(id, _)| !is_listed(&unsaved, id))
                .map(|(id, prompt)| entry_of(chat, id, prompt))
                .collect()
        };
        // What the journal does not have on disk yet came first.
        let from_limiter = waiting.len();
        let waiting = [unsaved, waiting].concat();
        let bytes = serialize(session, &waiting, &held);
        let wanted = bytes.as_deref().map_or_else(absent_digest, digest_of);
        if digest != Some(wanted) {
            match write_bytes(&dir, bytes) {
                Ok(written) => {
                    if let Some(chat) = lock(&self.chats).get_mut(session) {
                        chat.digest = Some(written);
                    }
                }
                Err(error) => {
                    // The digest stays as it was, so the next change tries again.
                    tracing::warn!(session, %error, "the message queue could not be saved");
                    return Err(error.to_string());
                }
            }
        }
        let mut chats = lock(&self.chats);
        let Some(chat) = chats.get_mut(session) else {
            return Ok(());
        };
        if from_limiter == 0 && chat.generation == generation {
            chat.tracking = false;
            if chat.held.is_empty() && chat.unsaved.is_empty() {
                chats.remove(session);
            }
        }
        Ok(())
    }
}

/// Whether one of these entries is this message.
fn is_listed(entries: &[Value], user_message_id: &str) -> bool {
    entries
        .iter()
        .any(|entry| entry["userMessageId"] == json!(user_message_id))
}

/// A waiting message as it is written.
fn entry_of(chat: &Chat, user_message_id: &str, prompt: &QueuedPrompt) -> Value {
    let mut entry = Map::new();
    entry.insert("userMessageId".into(), Value::from(user_message_id));
    entry.insert(
        "prompt".into(),
        serde_json::to_value(prompt).unwrap_or(Value::Null),
    );
    let seen = chat.seen.get(user_message_id);
    if let Some(goal) = seen.and_then(|seen| seen.goal.as_deref()) {
        entry.insert("goal".into(), Value::from(goal));
    }
    entry.insert(
        "queuedAt".into(),
        Value::from(
            seen.map(|seen| seen.queued_at.clone())
                .unwrap_or_else(crate::time::iso_now),
        ),
    );
    Value::Object(entry)
}

/// A held entry as `GET_RUNTIME_TASKS` lists it: the prompt's fields at the top, like a queued
/// message, then the rest.
fn listed(session: &str, entry: &Value) -> Value {
    let mut item = entry["prompt"].as_object().cloned().unwrap_or_default();
    item.insert("sessionId".into(), Value::from(session));
    for key in ["userMessageId", "goal", "queuedAt", "heldAt"] {
        if let Some(value) = entry.get(key) {
            item.insert(key.into(), value.clone());
        }
    }
    Value::Object(item)
}

#[cfg(test)]
#[path = "queue_file_tests.rs"]
mod tests;
