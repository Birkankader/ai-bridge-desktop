//! Mail: the app reads the user's new mail for them, sums each one up and says which ones wait for
//! an answer. Off until the user turns it on, because the text of a mail then goes to the model of
//! their provider profile. Global only.
//!
//! The mail is classic Outlook's inbox ([`outlook`]), read while Outlook runs and never changed:
//! the app answers nothing, sends nothing and marks nothing as read. The check itself, with the
//! request to the model and the notification, is `handlers/mail.rs`; this module is what it knows.
//!
//! `~/.ai-bridge/mail.json` holds the user's choices:
//!
//! ```json
//! { "enabled": true, "everyMinutes": 15, "since": 1767000000000 }
//! ```
//!
//! `since` is the time from which mail is read: a day before the user turned it on. A missing file
//! means off. A file that cannot be read means off with a notice, and it is not rewritten until the
//! user changes something, which first keeps the old bytes as `mail.json.bad`.
//!
//! `~/.ai-bridge/mail-digest.json` holds what was read, for [`KEEP`]: per mail its id in Outlook,
//! when it came, who sent it, its subject, the model's summary, whether it asks for an answer
//! (`needsReply`, `ask`, `due`), and what became of it (`answered` in Outlook, `done` by the user's
//! click, `gone` from the inbox). Never the text of a mail. Turning mail off deletes the file. One
//! that cannot be read is kept as `mail-digest.json.bad` and reading starts again.

pub mod outlook;

use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const FILE_NAME: &str = "mail.json";
pub const DIGEST_FILE_NAME: &str = "mail-digest.json";

const NOTICE: &str = "mail.json could not be read, so mail is off. The file is left as it is until you change something here.";

/// How often the inbox is read unless the user chose otherwise.
pub const DEFAULT_EVERY: u64 = 15;
/// The minutes between two reads a user may choose.
pub const EVERY_RANGE: std::ops::RangeInclusive<u64> = 5..=240;
/// How soon a closed Outlook is looked for again.
pub const CLOSED_RETRY: Duration = Duration::from_secs(2 * 60);
/// How far back the first read goes when the user turns mail on.
const FIRST_LOOK: i64 = 24 * 60 * 60 * 1000;
/// How long a mail stays in the digest, and how far back the inbox is read at most.
pub const KEEP: i64 = 14 * 24 * 60 * 60 * 1000;
/// How often a mail is given to the model before it is listed with no summary.
const MAX_TRIES: u8 = 3;

/// What a read of the inbox asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadRequest {
    /// Mail received from this time on, in milliseconds since the epoch.
    pub since: i64,
    /// The ids the app has already.
    pub known: Vec<String>,
    /// How many mails it does not have may come with their text.
    pub fresh: usize,
}

/// A mail of the inbox, known or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// The user replied to it, from any device.
    pub answered: bool,
}

/// A mail the app did not have. Its text is in memory only, until the model has read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Incoming {
    pub id: String,
    pub received: i64,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub body: String,
    /// Marked private or confidential, or restricted by its sender: its text was not read.
    pub private: bool,
}

/// What a read of the inbox found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inbox {
    /// Classic Outlook is not running.
    Closed,
    Read {
        /// The user's name in Outlook, empty when it did not say.
        me: String,
        listed: Vec<Listed>,
        fresh: Vec<Incoming>,
        /// Mails the app does not have were left for the next read.
        more: bool,
        /// The inbox holds more mail of this time than one read lists.
        cut: bool,
    },
}

/// Where the mail comes from; the tests put a stand-in in its place.
#[async_trait]
pub trait InboxReader: Send + Sync {
    /// Whether this computer can have such an inbox at all.
    fn supported(&self) -> bool;
    async fn read(&self, request: ReadRequest) -> Result<Inbox, String>;
    /// Show a mail in its own program; `false` when that is not running.
    async fn open(&self, id: &str) -> Result<bool, String>;
}

/// What the model said of one mail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    pub summary: String,
    pub needs_reply: bool,
    pub ask: String,
    pub due: String,
}

/// One mail as the digest keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub received: i64,
    pub from: String,
    pub subject: String,
    /// Absent for a private mail, and for one the model gave no summary of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub needs_reply: bool,
    /// What the sender wants to know or have done, in a few words.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ask: String,
    /// Until when, as the mail says it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub due: String,
    pub private: bool,
    pub answered: bool,
    pub done: bool,
    pub gone: bool,
}

impl Entry {
    /// Whether it still waits for the user's answer.
    pub fn waits(&self) -> bool {
        self.needs_reply && !self.answered && !self.done && !self.gone
    }
}

/// Where a check stands, or how the last one ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    /// Not checked yet since the app started or mail was turned on.
    #[default]
    Waiting,
    Checking,
    Ok,
    NoOutlook,
    /// The active provider profile cannot be used; the reason is the profile's own.
    NoModel(String),
    Failed(String),
}

impl Phase {
    fn name(&self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Checking => "checking",
            Phase::Ok => "ok",
            Phase::NoOutlook => "noOutlook",
            Phase::NoModel(_) => "noModel",
            Phase::Failed(_) => "failed",
        }
    }

    fn error(&self) -> Option<&str> {
        match self {
            Phase::NoModel(error) | Phase::Failed(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Config {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    every_minutes: Option<u64>,
    since: i64,
}

impl Config {
    fn every(&self) -> u64 {
        self.every_minutes
            .unwrap_or(DEFAULT_EVERY)
            .clamp(*EVERY_RANGE.start(), *EVERY_RANGE.end())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DigestFile {
    schema_version: u32,
    #[serde(default)]
    checked_at: Option<i64>,
    mails: Vec<Entry>,
}

struct Inner {
    /// `Err` while the file is there and cannot be read.
    config: Result<Config, ()>,
    /// Newest first.
    mails: Vec<Entry>,
    checked_at: Option<i64>,
    phase: Phase,
    /// How often each mail was given to the model without an answer about it.
    tries: HashMap<String, u8>,
    /// Changes each time mail is turned on or off, so a check that began before writes nothing.
    round: u64,
}

impl Inner {
    fn enabled(&self) -> bool {
        self.config.as_ref().is_ok_and(|config| config.enabled)
    }
}

/// What the user changed on the page.
#[derive(Debug, Clone, Default)]
pub struct MailUpdate {
    pub enabled: Option<bool>,
    pub every_minutes: Option<u64>,
}

pub struct Mail {
    dir: PathBuf,
    pub reader: Arc<dyn InboxReader>,
    inner: Mutex<Inner>,
    /// One check at a time.
    pub checking: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
}

impl Mail {
    pub fn new(paths: &Paths, reader: Arc<dyn InboxReader>) -> Self {
        let dir = paths.data_dir();
        let config = read_config(&dir.join(FILE_NAME));
        let digest = read_digest(&dir.join(DIGEST_FILE_NAME));
        Self {
            dir,
            reader,
            inner: Mutex::new(Inner {
                config,
                mails: digest.mails,
                checked_at: digest.checked_at,
                phase: Phase::default(),
                tries: HashMap::new(),
                round: 0,
            }),
            checking: tokio::sync::Mutex::new(()),
            wake: tokio::sync::Notify::new(),
        }
    }

    fn hold(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The round of the check that may begin now, or `None` while mail is off.
    pub fn begin(&self) -> Option<u64> {
        let inner = self.hold();
        inner.enabled().then_some(inner.round)
    }

    /// Ask the loop for a check now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Ends when a check was asked for.
    pub async fn asked(&self) {
        self.wake.notified().await;
    }

    /// How long until the next check, or `None` while mail is off.
    pub fn next_check(&self) -> Option<Duration> {
        let inner = self.hold();
        let config = inner.config.as_ref().ok().filter(|config| config.enabled)?;
        Some(if inner.phase == Phase::NoOutlook {
            CLOSED_RETRY
        } else {
            Duration::from_secs(config.every() * 60)
        })
    }

    /// What the page shows. `mails` is newest first.
    pub fn view(&self) -> Map<String, Value> {
        let inner = self.hold();
        let (enabled, every, notice) = match &inner.config {
            Ok(config) => (config.enabled, config.every(), None),
            Err(()) => (false, DEFAULT_EVERY, Some(NOTICE)),
        };
        // While mail is off, by the user or by a file that cannot be read, nothing of it is shown.
        let mails: &[Entry] = if enabled { &inner.mails } else { &[] };
        let view = json!({
            "supported": self.reader.supported(),
            "enabled": enabled,
            "everyMinutes": every,
            "notice": notice,
            "status": {
                "phase": if enabled { inner.phase.name() } else { "off" },
                "error": inner.phase.error(),
                "checkedAt": inner.checked_at,
            },
            "waiting": mails.iter().filter(|mail| mail.waits()).count(),
            "mails": mails,
        });
        match view {
            Value::Object(view) => view,
            _ => Map::new(),
        }
    }

    /// The user turned mail on or off, or chose how often it is read.
    pub fn update(&self, update: MailUpdate) -> Result<(), String> {
        if let Some(every) = update.every_minutes {
            if !EVERY_RANGE.contains(&every) {
                return Err(format!(
                    "everyMinutes must be between {} and {}",
                    EVERY_RANGE.start(),
                    EVERY_RANGE.end()
                ));
            }
        }
        let mut inner = self.hold();
        let unreadable = inner.config.is_err();
        let before = inner.config.clone().unwrap_or_default();
        let mut config = before.clone();
        if let Some(every) = update.every_minutes {
            config.every_minutes = Some(every);
        }
        let turned = update
            .enabled
            .filter(|enabled| unreadable || *enabled != before.enabled);
        if let Some(enabled) = turned {
            config.enabled = enabled;
            config.since = if enabled {
                crate::time::now_millis() - FIRST_LOOK
            } else {
                0
            };
        }
        if !unreadable && config == before {
            return Ok(());
        }
        let path = self.dir.join(FILE_NAME);
        if unreadable {
            // The old bytes are the user's: kept beside the file before it is replaced.
            let _ = std::fs::copy(&path, self.dir.join(format!("{FILE_NAME}.bad")));
        }
        write(&path, &config)?;
        inner.config = Ok(config);
        if turned.is_some() {
            inner.round += 1;
            inner.phase = Phase::Waiting;
            inner.checked_at = None;
            inner.mails.clear();
            inner.tries.clear();
            let digest = self.dir.join(DIGEST_FILE_NAME);
            if let Err(error) = std::fs::remove_file(&digest) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(format!("{DIGEST_FILE_NAME} could not be deleted: {error}"));
                }
            }
        }
        Ok(())
    }

    /// What the next read asks for, at most `fresh` mails with their text.
    pub fn request(&self, fresh: usize, now: i64) -> ReadRequest {
        let inner = self.hold();
        ReadRequest {
            since: window_start(&inner, now),
            known: inner.mails.iter().map(|mail| mail.id.clone()).collect(),
            fresh,
        }
    }

    /// Where the check of `round` stands. `checked_at` is set by one that ended well. The answer is
    /// whether the round still counts.
    pub fn set_phase(&self, round: u64, phase: Phase) -> bool {
        let mut inner = self.hold();
        if inner.round != round {
            return false;
        }
        if phase == Phase::Ok {
            inner.checked_at = Some(crate::time::now_millis());
            self.save(&inner);
        }
        inner.phase = phase;
        true
    }

    /// What Outlook lists now: a mail the user answered, or took out of the inbox, waits no longer,
    /// and one that is older than [`KEEP`] leaves the digest. `cut` is a list that does not reach
    /// back all the way, so a mail that is not on it may still be there.
    pub fn note_listed(&self, round: u64, listed: &[Listed], cut: bool, now: i64) {
        let mut inner = self.hold();
        if inner.round != round {
            return;
        }
        let there: HashMap<&str, bool> = listed
            .iter()
            .map(|mail| (mail.id.as_str(), mail.answered))
            .collect();
        let start = window_start(&inner, now);
        let before = inner.mails.clone();
        inner.mails.retain(|mail| mail.received >= start);
        for mail in &mut inner.mails {
            match there.get(mail.id.as_str()) {
                Some(answered) => {
                    mail.answered = *answered;
                    mail.gone = false;
                }
                None if !cut => mail.gone = true,
                None => {}
            }
        }
        if inner.mails != before {
            self.save(&inner);
        }
    }

    /// The mails of a read that are to be judged: the ones of the time that is read and not in the
    /// digest. The private ones go into the digest at once, with nothing of them given to a model.
    pub fn take_fresh(&self, round: u64, fresh: Vec<Incoming>, now: i64) -> Vec<Incoming> {
        let mut inner = self.hold();
        if inner.round != round {
            return Vec::new();
        }
        let start = window_start(&inner, now);
        let known: HashSet<String> = inner.mails.iter().map(|mail| mail.id.clone()).collect();
        let (private, open): (Vec<_>, Vec<_>) = fresh
            .into_iter()
            .filter(|mail| mail.received >= start && !known.contains(&mail.id))
            .partition(|mail| mail.private);
        if !private.is_empty() {
            for mail in &private {
                add(&mut inner, entry_of(mail, None, false));
            }
            self.save(&inner);
        }
        open
    }

    /// What the model said of `mails`, one answer each. A mail it said nothing of is asked about
    /// again at the next read, [`MAX_TRIES`] times, and then listed with no summary. `answered` are
    /// the ids the user replied to already. The answer is the mails that now wait for the user.
    pub fn record(
        &self,
        round: u64,
        mails: &[Incoming],
        judged: &[Option<Judged>],
        answered: &HashSet<String>,
    ) -> Vec<Entry> {
        let mut inner = self.hold();
        if inner.round != round {
            return Vec::new();
        }
        let mut waiting = Vec::new();
        for (index, mail) in mails.iter().enumerate() {
            let judged = judged.get(index).and_then(Option::as_ref);
            if judged.is_none() {
                let tries = inner.tries.entry(mail.id.clone()).or_default();
                *tries += 1;
                if *tries < MAX_TRIES {
                    continue;
                }
            }
            inner.tries.remove(&mail.id);
            let entry = entry_of(mail, judged, answered.contains(&mail.id));
            if entry.waits() {
                waiting.push(entry.clone());
            }
            add(&mut inner, entry);
        }
        self.save(&inner);
        waiting
    }

    /// The user said that a mail needs no answer any more, or took that back.
    pub fn set_done(&self, id: &str, done: bool) -> Result<(), String> {
        let mut inner = self.hold();
        let Some(mail) = inner.mails.iter_mut().find(|mail| mail.id == id) else {
            return Err("This mail is not in the list any more.".to_owned());
        };
        if mail.done != done {
            mail.done = done;
            self.save(&inner);
        }
        Ok(())
    }

    /// Whether the digest has this mail; only such a one is opened.
    pub fn has(&self, id: &str) -> bool {
        self.hold().mails.iter().any(|mail| mail.id == id)
    }

    /// The digest is a cache of what the model said: a disk that refuses it costs asking again.
    fn save(&self, inner: &Inner) {
        let file = DigestFile {
            schema_version: 1,
            checked_at: inner.checked_at,
            mails: inner.mails.clone(),
        };
        if let Err(error) = write(&self.dir.join(DIGEST_FILE_NAME), &file) {
            tracing::warn!(%error, "could not save the mail digest");
        }
    }
}

fn window_start(inner: &Inner, now: i64) -> i64 {
    let since = inner.config.as_ref().map_or(now, |config| config.since);
    since.max(now - KEEP)
}

/// Put a mail in its place, newest first; one that is there already is replaced.
fn add(inner: &mut Inner, entry: Entry) {
    inner.mails.retain(|mail| mail.id != entry.id);
    let at = inner
        .mails
        .partition_point(|mail| mail.received >= entry.received);
    inner.mails.insert(at, entry);
}

fn entry_of(mail: &Incoming, judged: Option<&Judged>, answered: bool) -> Entry {
    let judged_or_none = judged.cloned().unwrap_or_default();
    Entry {
        id: mail.id.clone(),
        received: mail.received,
        from: mail.from.clone(),
        subject: mail.subject.clone(),
        summary: judged.map(|judged| judged.summary.clone()),
        needs_reply: judged_or_none.needs_reply,
        ask: judged_or_none.ask,
        due: judged_or_none.due,
        private: mail.private,
        answered,
        done: false,
        gone: false,
    }
}

fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    atomic_write_bytes(path, &bytes, true).map_err(|error| error.to_string())
}

fn read_config(path: &Path) -> Result<Config, ()> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| ()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(_) => Err(()),
    }
}

fn read_digest(path: &Path) -> DigestFile {
    let nothing = DigestFile {
        schema_version: 1,
        checked_at: None,
        mails: Vec::new(),
    };
    let Ok(bytes) = std::fs::read(path) else {
        return nothing;
    };
    match serde_json::from_slice::<DigestFile>(&bytes) {
        Ok(digest) => digest,
        Err(_) => {
            let mut bad = path.to_owned().into_os_string();
            bad.push(".bad");
            if let Err(error) = std::fs::rename(path, PathBuf::from(bad)) {
                tracing::warn!(%error, "could not keep the unreadable mail digest aside");
            }
            nothing
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
