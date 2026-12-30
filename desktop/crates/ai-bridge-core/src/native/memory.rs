//! Memory of the built-in agent: what the user keeps for every chat, and what each project folder
//! has learned.
//!
//! Two stores, both under `~/.ai-bridge` and never in a project folder or `~/.claude`, so
//! repository text cannot become a lasting instruction by being read.
//!
//! - **For every chat**: `native-memory.json`, short facts and preferences. The agent changes it
//!   only with `set_memory` and `delete_memory` behind an approval card that no mode, grant or rule
//!   skips, because it reaches every project.
//! - **Per project folder**: `memory/projects/<folder id>/` ([`store`]), rules and notes. A folder is
//!   known by its Git remote, else its path ([`folder`]); an environment reads the memory of each of
//!   its folders and no other. The agent saves there without a card (the chat shows the save with
//!   Undo) unless the turn has read something from outside the project, and the app itself learns
//!   notes from commands that failed and were fixed ([`capture`]) and, after a turn that showed a
//!   correction or a struggle, from one side request that says what the turn taught ([`curate`]).
//!
//! Memory is on unless the user turned it off: a missing file, or one that does not say, means on.
//! A `native-memory.json` that cannot be read means memory is off with a notice, and it is never
//! rewritten until the user changes memory in Settings; that save first keeps the old bytes as
//! `native-memory.json.bad`. The same file keeps the switches (`capture`, `refine`, `curate`,
//! `promptBytes`).
//!
//! Memory has no size limit on disk (the user's decision, 2026-11-12). What a request carries has
//! ceilings instead ([`prefix`], [`recall`]), so its cost does not grow with the store.
//!
//! Entries for every chat are kept as the JSON objects the file holds, so a field this version does
//! not know about survives an edit.
pub(crate) mod capture;
pub(crate) mod curate;
pub mod folder;
pub mod prefix;
pub(crate) mod recall;
pub mod store;
pub(crate) mod topics;

use crate::settings::TextLanguage;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "native-memory.json";
const SCHEMA_VERSION: u64 = 1;
const MAX_KEY: usize = 64;
const UNREADABLE: &str = "The memory could not be read, so it is off. Changing memory in Settings replaces the file and keeps the old one as native-memory.json.bad.";
const NOT_VALID: &str = "The memory is not valid, so it is off. Changing memory in Settings replaces the file and keeps the old one as native-memory.json.bad.";
const STALE: &str = "Memory changed after this was shown, so nothing was saved. Call set_memory again if it is still right.";
const STALE_REMOVE: &str = "Memory changed after this was shown, so nothing was removed. Call delete_memory again if it is still right.";
/// An entry never delivered for this long is marked unused in Settings.
pub const UNUSED_DAYS: i64 = 30;

/// The Settings handlers and a tool's execution write the same file; one write at a time.
static WRITE: Mutex<()> = Mutex::new(());

pub struct Memory {
    file: PathBuf,
    /// The folder of the chats without a project: a chat there has no project memory.
    chat_dir: PathBuf,
    pub(crate) store: store::Store,
    /// The vectors of project entries, for recall by topic.
    pub(crate) topics: topics::Topics,
}

struct State {
    enabled: bool,
    entries: Vec<Value>,
    /// What the file holds besides the three fields this version reads, kept on rewrite. The
    /// switches live here.
    top: Map<String, Value>,
}

/// The switches of memory, from the same file as the entries for every chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// The ceiling of the memory message in a chat's prompt prefix.
    pub prompt_bytes: usize,
    /// Learn notes from commands that failed and were fixed.
    pub capture: bool,
    /// Let one side request word such a note.
    pub refine: bool,
    /// After a turn that showed a correction or a struggle, let one side request say what it taught.
    pub curate: bool,
}

impl State {
    fn options(&self) -> Options {
        let switch = |name: &str, default: bool| {
            self.top
                .get(name)
                .and_then(Value::as_bool)
                .unwrap_or(default)
        };
        Options {
            prompt_bytes: self
                .top
                .get("promptBytes")
                .and_then(Value::as_u64)
                .map(|bytes| {
                    (bytes as usize).clamp(prefix::MIN_PROMPT_BYTES, prefix::MAX_PROMPT_BYTES)
                })
                .unwrap_or(prefix::DEFAULT_PROMPT_BYTES),
            capture: switch("capture", true),
            // A loopback test scripts every request of its gateway; one that wants this request
            // says so.
            refine: switch("refine", !cfg!(test)),
            curate: switch("curate", !cfg!(test)),
        }
    }
}

/// The folders whose memory a chat reads and writes. None for a chat without a project.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub folders: Vec<folder::Folder>,
}

impl Scope {
    pub fn is_chat(&self) -> bool {
        self.folders.is_empty()
    }
}

/// What curation may use of the embedding model: the embedder, the turn message's vector when it
/// came, and the source the stored vectors must be of.
pub(crate) struct Curating {
    pub embedder: std::sync::Arc<crate::native::tools::code_search::Embedder>,
    pub vector: Option<Vec<f32>>,
    pub source: String,
}

/// A curation request ends after this long; the turn has long ended by then.
const CURATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// One row of a `memory_saved` record.
fn saved_row(entry: &store::Entry, folder: &folder::Folder) -> Value {
    json!({
        "folder": entry.folder,
        "folderName": folder.name,
        "key": entry.key,
        "type": entry.kind.name(),
        "summary": entry.summary,
        "updatedAt": entry.updated_at,
    })
}

/// Why the file gave no memory: it is not there (an empty, off state), or it is there and this
/// version cannot use it.
enum Loaded {
    State(State),
    Broken(String),
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    WRITE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A key is 1 to 64 characters of letters, digits, `.`, `_` and `-`.
pub fn check_key(key: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty()
        || key.chars().count() > MAX_KEY
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!(
            "A memory key has 1 to {MAX_KEY} characters: letters, digits, . _ and -."
        ));
    }
    Ok(key.to_owned())
}

/// A text is one line of any length, so an entry cannot pass for several.
pub fn check_text(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("A memory text cannot be empty.".into());
    }
    // `is_control` is category Cc only: the line and paragraph separators and the bidirectional
    // controls would pass for a break or reorder what is shown, so they are refused too.
    if text.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
            )
            || ('\u{202A}'..='\u{202E}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c)
    }) {
        return Err("A memory text is one line without control characters.".into());
    }
    Ok(text.to_owned())
}

fn key_of(entry: &Value) -> &str {
    entry["key"].as_str().unwrap_or("")
}

fn text_of(entry: &Value) -> &str {
    entry["text"].as_str().unwrap_or("").trim()
}

fn same_key(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn position(entries: &[Value], key: &str) -> Option<usize> {
    entries
        .iter()
        .position(|entry| same_key(key_of(entry), key))
}

/// The size the entries have in the prompt: `- key: text` per line.
pub fn bytes_of(entries: &[Value]) -> usize {
    entries
        .iter()
        .map(|entry| key_of(entry).len() + text_of(entry).len() + 4)
        .sum()
}

/// One stored entry as the file holds it: an object with a valid key and text. Other fields stay.
fn entry(value: &Value) -> Result<Value, String> {
    let object = value
        .as_object()
        .ok_or("A memory entry must be an object.")?;
    check_key(object.get("key").and_then(Value::as_str).unwrap_or(""))?;
    check_text(object.get("text").and_then(Value::as_str).unwrap_or(""))?;
    for field in ["createdAt", "updatedAt", "source", "sessionId"] {
        if object
            .get(field)
            .is_some_and(|value| !value.is_string() && !value.is_null())
        {
            return Err(format!("A memory entry's {field} must be text."));
        }
    }
    Ok(value.clone())
}

impl Memory {
    pub fn new(paths: &crate::Paths) -> Self {
        Self::at(&paths.data_dir())
    }

    pub fn at(data_dir: &Path) -> Self {
        let home = data_dir.parent().unwrap_or(data_dir);
        Self {
            file: data_dir.join(FILE),
            chat_dir: crate::Paths::new(home).chat_dir(),
            store: store::Store::at(data_dir),
            topics: topics::Topics::default(),
        }
    }

    /// Which memory a chat with these roots reads and writes. A chat in the folder of the chats
    /// without a project, or with no root at all, has only the memory for every chat.
    pub fn scope(&self, roots: &[PathBuf]) -> Scope {
        let chat = roots.len() == 1
            && crate::projects::working_dir::is_same_working_dir(
                &roots[0].to_string_lossy(),
                &self.chat_dir.to_string_lossy(),
            );
        if chat {
            return Scope::default();
        }
        let mut seen = HashSet::new();
        Scope {
            folders: roots
                .iter()
                .map(|root| folder::of(root))
                .filter(|folder| seen.insert(folder.write_id().to_owned()))
                .collect(),
        }
    }

    /// The entries of one folder: every identity it reads, the first one winning a shared key.
    fn folder_entries(&self, folder: &folder::Folder) -> Vec<store::Entry> {
        let mut seen = HashSet::new();
        let mut entries = vec![];
        for id in &folder.ids {
            for entry in self.store.load(id).0.iter() {
                if seen.insert(entry.key.to_lowercase()) {
                    entries.push(entry.clone());
                }
            }
        }
        entries
    }

    /// Memory as one request of a chat sees it: `None` while memory is off or its file cannot be
    /// read. `rules_only` is a delegated child, which reads the rules and no notes.
    pub fn snapshot(&self, scope: &Scope, rules_only: bool) -> Option<prefix::Snapshot> {
        let Loaded::State(state) = self.load() else {
            return None;
        };
        if !state.enabled {
            return None;
        }
        let folders: Vec<prefix::FolderMemory> = scope
            .folders
            .iter()
            .map(|folder| prefix::FolderMemory {
                name: folder.name.clone(),
                path: folder.path.clone(),
                entries: self.folder_entries(folder),
            })
            .collect();
        // How the reruns went after a note was delivered for a failed command: recall ranks a
        // note whose reruns never passed lower.
        let mut outcomes = HashMap::new();
        let ids: HashSet<&str> = folders
            .iter()
            .flat_map(|folder| folder.entries.iter().map(|entry| entry.folder.as_str()))
            .collect();
        for id in ids {
            for (key, outcome) in self.store.outcomes(id) {
                outcomes.insert(format!("p:{id}:{key}"), outcome);
            }
        }
        Some(prefix::Snapshot {
            global: state
                .entries
                .iter()
                .map(|entry| (key_of(entry).to_owned(), text_of(entry).to_owned()))
                .collect(),
            folders,
            global_sessions: state
                .entries
                .iter()
                .filter(|entry| entry["source"] == "chat")
                .filter_map(|entry| {
                    Some((
                        key_of(entry).to_lowercase(),
                        entry["sessionId"].as_str()?.to_owned(),
                    ))
                })
                .collect(),
            last_used: HashMap::new(),
            outcomes,
            prompt_bytes: state.options().prompt_bytes,
            rules_only,
        })
    }

    /// The same snapshot with when each entry was last delivered. Only setting a chat's prompt
    /// prefix needs it, so only that reads the counters.
    pub fn with_uses(&self, mut snapshot: prefix::Snapshot) -> prefix::Snapshot {
        let ids: HashSet<String> = snapshot
            .folders
            .iter()
            .flat_map(|folder| folder.entries.iter().map(|entry| entry.folder.clone()))
            .collect();
        for id in ids {
            for (key, at) in self.store.last_used(&id) {
                snapshot.last_used.insert(format!("p:{id}:{key}"), at);
            }
        }
        snapshot
    }

    /// The switches, or `None` while memory is off or its file cannot be read.
    pub fn options(&self) -> Option<Options> {
        match self.load() {
            Loaded::State(state) if state.enabled => Some(state.options()),
            _ => None,
        }
    }

    fn load(&self) -> Loaded {
        let empty = || {
            Loaded::State(State {
                enabled: true,
                entries: vec![],
                top: Map::new(),
            })
        };
        match std::fs::metadata(&self.file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return empty(),
            Err(_) => return Loaded::Broken(UNREADABLE.into()),
            Ok(metadata) if !metadata.is_file() => return Loaded::Broken(UNREADABLE.into()),
            Ok(_) => {}
        }
        let Ok(bytes) = std::fs::read(&self.file) else {
            return Loaded::Broken(UNREADABLE.into());
        };
        let Ok(Value::Object(mut document)) = serde_json::from_slice::<Value>(&bytes) else {
            return Loaded::Broken(NOT_VALID.into());
        };
        if document.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION) {
            return Loaded::Broken(NOT_VALID.into());
        }
        document.remove("schemaVersion");
        // On unless the file says off: only the user's switch writes `false`.
        let enabled = match document.remove("enabled") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(enabled)) => enabled,
            Some(_) => return Loaded::Broken(NOT_VALID.into()),
        };
        let listed = match document.remove("entries") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(listed)) => listed,
            Some(_) => return Loaded::Broken(NOT_VALID.into()),
        };
        let entries = match listed.iter().map(entry).collect::<Result<Vec<_>, _>>() {
            Ok(entries) => entries,
            Err(error) => return Loaded::Broken(format!("{NOT_VALID} {error}")),
        };
        let mut seen = std::collections::HashSet::new();
        if !entries
            .iter()
            .all(|entry| seen.insert(key_of(entry).to_lowercase()))
        {
            return Loaded::Broken(format!("{NOT_VALID} A key is used twice."));
        }
        Loaded::State(State {
            enabled,
            entries,
            top: document,
        })
    }

    /// What Settings shows: the entries for every chat, the switches, every project that has memory,
    /// and the saves that wait for the user.
    pub fn view(&self) -> Value {
        let view = match self.load() {
            Loaded::State(state) => Self::view_of(&state),
            Loaded::Broken(notice) => {
                let mut view = Self::view_of(&State {
                    enabled: false,
                    entries: vec![],
                    top: Map::new(),
                });
                view["notice"] = json!(notice);
                view
            }
        };
        self.full(view)
    }

    fn view_of(state: &State) -> Value {
        let options = state.options();
        json!({
            "enabled": state.enabled,
            "entries": state.entries,
            "bytes": bytes_of(&state.entries),
            "promptBytes": options.prompt_bytes,
            "capture": options.capture,
            "refine": options.refine,
            "curate": options.curate,
        })
    }

    fn full(&self, mut view: Value) -> Value {
        let mut projects = self.store.folders();
        for project in &mut projects {
            self.mark_health(project);
        }
        view["projects"] = json!(projects);
        view["pending"] = json!(self.store.pending());
        view
    }

    /// What Settings says about each entry of one project of [`store::Store::folders`]: `health`
    /// lists `gone` (every path and file it names is gone from each place the project is seen at),
    /// `unused` (never delivered or listed up front and older than [`UNUSED_DAYS`]), `similar`
    /// (another entry says the same, named in `similarTo`) and `unhelpful` (the user said in a chat
    /// that it did not help, or the commands it was delivered for failed again
    /// [`recall::UNHELPFUL_FAILURES`] times and never passed). Nothing is removed for it.
    fn mark_health(&self, project: &mut Value) {
        let Some(id) = project["id"].as_str().map(str::to_owned) else {
            return;
        };
        let places: Vec<PathBuf> = project["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .collect();
        let entries = self.store.load(&id).0;
        let similar = topics::similar(&entries, &self.topics.load(&self.store, &id));
        let now = crate::time::now_millis();
        let Some(views) = project["entries"].as_array_mut() else {
            return;
        };
        for view in views {
            let key = view["key"].as_str().unwrap_or("").to_lowercase();
            let Some(entry) = entries.iter().find(|entry| entry.key.to_lowercase() == key) else {
                continue;
            };
            let mut health = vec![];
            let named: Vec<&String> = entry.paths.iter().chain(entry.files.iter()).collect();
            let gone = !named.is_empty()
                && !places.is_empty()
                && places
                    .iter()
                    .all(|place| named.iter().all(|path| !place.join(path.as_str()).exists()));
            if gone {
                health.push("gone");
            }
            // A note the prefix listed reached the model as surely as one recall delivered.
            let delivered = ["count", "listed"]
                .iter()
                .any(|field| view["uses"][field].as_u64().is_some_and(|count| count > 0));
            let old = entry
                .created_at
                .as_deref()
                .and_then(crate::time::millis_from_iso)
                .is_some_and(|at| now - at > UNUSED_DAYS * 24 * 60 * 60 * 1000);
            if !delivered && old {
                health.push("unused");
            }
            if let Some(other) = similar.get(&key) {
                health.push("similar");
                view["similarTo"] = json!(other);
            }
            let reruns = (
                view["uses"]["passed"].as_u64().unwrap_or(0),
                view["uses"]["failed"].as_u64().unwrap_or(0),
            );
            if entry.not_helpful_at.is_some() || recall::reruns_unhelpful(Some(&reruns)) {
                health.push("unhelpful");
            }
            view["health"] = json!(health);
        }
    }

    /// Whether memory is on and readable, with or without entries. `Err` is the notice of a file this
    /// version cannot use.
    pub fn active_state(&self) -> Result<bool, String> {
        match self.load() {
            Loaded::State(state) => Ok(state.enabled),
            Loaded::Broken(notice) => Err(notice),
        }
    }

    /// The entries a chat's prompt carries: `None` while memory is off or empty.
    pub fn active_entries(&self) -> Result<Option<Vec<Value>>, String> {
        match self.load() {
            Loaded::State(state) if state.enabled && !state.entries.is_empty() => {
                Ok(Some(state.entries))
            }
            Loaded::State(_) => Ok(None),
            Loaded::Broken(notice) => Err(notice),
        }
    }

    fn write(&self, state: &State) -> Result<(), String> {
        let mut document = state.top.clone();
        document.insert("schemaVersion".into(), json!(SCHEMA_VERSION));
        document.insert("enabled".into(), json!(state.enabled));
        document.insert("entries".into(), json!(state.entries));
        let bytes = serde_json::to_vec_pretty(&Value::Object(document))
            .map_err(|_| "Memory could not be saved.")?;
        crate::settings::atomic_json::atomic_write_bytes(&self.file, &bytes, false)
            .map_err(|_| "Memory could not be saved.".to_owned())
    }

    /// The state a user's save starts from. A file this version cannot use is replaced only by this
    /// explicit save, and only once its bytes are kept aside; the new list starts on, as a missing
    /// file does.
    fn for_save(&self) -> Result<State, String> {
        match self.load() {
            Loaded::State(state) => Ok(state),
            Loaded::Broken(_) => {
                let aside = self.file.with_extension("json.bad");
                std::fs::copy(&self.file, &aside).map_err(|_| {
                    "The unreadable memory could not be kept aside, so nothing was saved."
                        .to_owned()
                })?;
                Ok(State {
                    enabled: true,
                    entries: vec![],
                    top: Map::new(),
                })
            }
        }
    }

    /// The state the agent's writes start from: a file this version cannot use is never replaced by
    /// the agent, and memory that is off takes no write.
    fn for_tool(&self) -> Result<State, String> {
        match self.load() {
            Loaded::State(state) if state.enabled => Ok(state),
            Loaded::State(_) => Err("Memory is off in Settings.".into()),
            Loaded::Broken(notice) => Err(notice),
        }
    }

    pub fn update_enabled(&self, enabled: bool) -> Result<Value, String> {
        self.update_options(&json!({"enabled":enabled}))
    }

    /// Change any of the switches: `enabled`, `capture`, `refine`, `curate`, `promptBytes`.
    pub fn update_options(&self, payload: &Value) -> Result<Value, String> {
        let guard = lock();
        let mut state = self.for_save()?;
        let mut changed = false;
        if let Some(enabled) = payload["enabled"].as_bool() {
            state.enabled = enabled;
            changed = true;
        }
        if !payload["promptBytes"].is_null() {
            let bytes = payload["promptBytes"]
                .as_u64()
                .filter(|bytes| {
                    (prefix::MIN_PROMPT_BYTES..=prefix::MAX_PROMPT_BYTES)
                        .contains(&(*bytes as usize))
                })
                .ok_or_else(|| {
                    format!(
                        "promptBytes is a number from {} to {}.",
                        prefix::MIN_PROMPT_BYTES,
                        prefix::MAX_PROMPT_BYTES
                    )
                })?;
            state.top.insert("promptBytes".into(), json!(bytes));
            changed = true;
        }
        for name in ["capture", "refine", "curate"] {
            if let Some(on) = payload[name].as_bool() {
                state.top.insert(name.into(), json!(on));
                changed = true;
            }
        }
        if !changed {
            return Err("enabled, capture, refine, curate or promptBytes is required".into());
        }
        self.write(&state)?;
        drop(guard);
        Ok(self.full(Self::view_of(&state)))
    }

    fn kind_of(kind: Option<&str>) -> Result<store::Kind, String> {
        match kind {
            None | Some("rule") => Ok(store::Kind::Rule),
            Some("note" | "lesson") => Ok(store::Kind::Lesson),
            Some(other) => Err(format!("type is rule or note, not {other}.")),
        }
    }

    /// An entry the user typed into a project's memory in Settings.
    pub fn create_project_entry(
        &self,
        folder: &str,
        key: &str,
        kind: Option<&str>,
        text: &str,
    ) -> Result<Value, String> {
        let draft = store::Draft {
            key: key.to_owned(),
            kind: Self::kind_of(kind)?,
            summary: text.to_owned(),
            body: String::new(),
            trigger: None,
            command: None,
            paths: vec![],
            files: vec![],
            source: "user".to_owned(),
            session_id: None,
        };
        self.store
            .save(folder, draft, &store::Expected::Absent)
            .map_err(|error| {
                if error == store::STALE {
                    format!(
                        "This project's memory already has an entry named \"{}\".",
                        key.trim()
                    )
                } else {
                    error
                }
            })?;
        Ok(self.view())
    }

    /// A new text for a project's entry, typed in Settings. Everything else about it stays.
    pub fn update_project_entry(
        &self,
        folder: &str,
        key: &str,
        text: &str,
    ) -> Result<Value, String> {
        store::check_folder_id(folder)?;
        let existing = self
            .store
            .find(folder, key)
            .ok_or_else(|| format!("This project's memory has no entry named \"{key}\"."))?;
        let draft = store::Draft {
            key: existing.key.clone(),
            kind: existing.kind,
            summary: text.to_owned(),
            body: existing.body.clone(),
            trigger: existing.trigger.clone(),
            command: existing.command.clone(),
            paths: existing.paths.clone(),
            files: existing.files.clone(),
            source: "user".to_owned(),
            session_id: None,
        };
        self.store
            .save(folder, draft, &store::Expected::Hash(existing.hash()))?;
        Ok(self.view())
    }

    /// The user removes a project's entry in Settings: its file moves to the project's archive.
    pub fn delete_project_entry(&self, folder: &str, key: &str) -> Result<Value, String> {
        self.store
            .remove(folder, key, &store::Expected::Anything)
            .map_err(|_| format!("This project's memory has no entry named \"{key}\"."))?;
        Ok(self.view())
    }

    /// The user says in a chat whether a project's entry helped (`hash`: the entry the chat showed).
    pub fn set_project_entry_helpful(
        &self,
        folder: &str,
        key: &str,
        hash: &str,
        helpful: bool,
    ) -> Result<Value, String> {
        self.store.set_helpful(folder, key, hash, helpful)?;
        Ok(self.view())
    }

    /// Take back one save the chat showed.
    pub fn undo_project_entry(
        &self,
        folder: &str,
        key: &str,
        updated_at: &str,
    ) -> Result<Value, String> {
        self.store.undo(folder, key, updated_at)?;
        Ok(self.view())
    }

    pub fn delete_project_archive(&self, folder: &str) -> Result<Value, String> {
        self.store.delete_archive(folder)?;
        Ok(self.view())
    }

    /// Keep a save that needs the user's answer for when they are there. `preview` is what the card
    /// would have shown.
    pub(crate) fn wait_for_user(&self, preview: &Value, session_id: &str) -> Result<Value, String> {
        // The folder's path goes with its id when the preview has one: an approved save confirms the
        // path that writes it. A record made before the paths existed keeps its ids and names.
        let ids = preview["folderIds"].as_array();
        let names = preview["folders"].as_array();
        let paths = preview["folderPaths"].as_array();
        let folders: Vec<Value> = ids
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, id)| {
                let pick = |list: Option<&[Value]>| {
                    list.and_then(|list| list.get(at))
                        .cloned()
                        .unwrap_or(Value::Null)
                };
                let name = pick(names.map(Vec::as_slice));
                let path = pick(paths.map(Vec::as_slice));
                json!({"id":id,"name":name,"path":path})
            })
            .collect();
        self.store.add_pending(json!({
            "tool": preview["tool"],
            "scope": preview["scope"],
            "folders": folders,
            "key": preview["key"],
            "type": preview["type"],
            "text": preview["text"],
            "before": preview["before"],
            "sessionId": session_id,
        }))
    }

    /// The user's answer to a save that waited: apply it as it was asked, or drop it.
    pub fn resolve_pending(&self, id: &str, approved: bool) -> Result<Value, String> {
        let pending = self.store.take_pending(id)?;
        if approved {
            if let Err(error) = self.apply_pending(&pending) {
                // The answer could not be carried out, so the save waits on.
                let _ = self.store.add_pending(pending);
                return Err(error);
            }
        }
        Ok(self.view())
    }

    fn apply_pending(&self, pending: &Value) -> Result<(), String> {
        let key = check_key(pending["key"].as_str().unwrap_or(""))?;
        let session = pending["sessionId"].as_str().unwrap_or("");
        let set = pending["tool"] == "set_memory";
        let text = pending["text"].as_str().unwrap_or("");
        if pending["scope"] == "project" {
            for folder in pending["folders"].as_array().into_iter().flatten() {
                let id = folder["id"].as_str().unwrap_or("");
                if set {
                    // A note the app curated keeps where it came from, and what the note it
                    // replaces knew besides its line.
                    let harness = pending["source"] == "harness";
                    let old = harness.then(|| self.store.find(id, &key)).flatten();
                    let files: Vec<String> = pending["files"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    let draft = store::Draft {
                        key: key.clone(),
                        kind: Self::kind_of(pending["type"].as_str())?,
                        summary: text.to_owned(),
                        body: pending["body"]
                            .as_str()
                            .map(str::to_owned)
                            .or_else(|| old.as_ref().map(|old| old.body.clone()))
                            .unwrap_or_default(),
                        trigger: old.as_ref().and_then(|old| old.trigger.clone()),
                        command: old.as_ref().and_then(|old| old.command.clone()),
                        paths: old
                            .as_ref()
                            .map(|old| old.paths.clone())
                            .unwrap_or_default(),
                        files: if files.is_empty() {
                            old.as_ref()
                                .map(|old| old.files.clone())
                                .unwrap_or_default()
                        } else {
                            files
                        },
                        source: if harness { "harness" } else { "chat" }.to_owned(),
                        session_id: Some(session.to_owned()),
                    };
                    self.store.save(id, draft, &store::Expected::Anything)?;
                } else if self.store.find(id, &key).is_some() {
                    self.store.remove(id, &key, &store::Expected::Anything)?;
                }
                // The user approved this save or removal here, so the folder that writes memory is
                // confirmed like one approved on a card.
                if let Some(path) = folder["path"].as_str() {
                    self.store.confirm_path(&folder::Folder {
                        ids: vec![id.to_owned()],
                        name: folder["name"].as_str().unwrap_or("").to_owned(),
                        path: std::path::PathBuf::from(path),
                    });
                }
            }
            return Ok(());
        }
        let text = if set {
            check_text(text)?
        } else {
            String::new()
        };
        let _guard = lock();
        let mut state = self.for_tool()?;
        match (set, position(&state.entries, &key)) {
            (true, Some(at)) => touch(&mut state.entries[at], &text, "chat", Some(session)),
            (true, None) => state
                .entries
                .push(new_entry(&key, &text, "chat", Some(session))),
            (false, Some(at)) => {
                state.entries.remove(at);
            }
            (false, None) => {}
        }
        self.write(&state)
    }

    /// An entry the user typed in Settings, or one the agent saved after a card (`source` `chat`).
    pub fn create_entry(
        &self,
        key: &str,
        text: &str,
        source: &str,
        session_id: Option<&str>,
    ) -> Result<Value, String> {
        let key = check_key(key)?;
        let text = check_text(text)?;
        let _guard = lock();
        let mut state = self.for_save()?;
        if position(&state.entries, &key).is_some() {
            return Err(format!("Memory already has an entry named \"{key}\"."));
        }
        state
            .entries
            .push(new_entry(&key, &text, source, session_id));
        self.write(&state)?;
        Ok(self.full(Self::view_of(&state)))
    }

    pub fn update_entry(&self, key: &str, text: &str) -> Result<Value, String> {
        let key = check_key(key)?;
        let text = check_text(text)?;
        let _guard = lock();
        let mut state = self.for_save()?;
        let at = position(&state.entries, &key)
            .ok_or_else(|| format!("Memory has no entry named \"{key}\"."))?;
        touch(&mut state.entries[at], &text, "settings", None);
        self.write(&state)?;
        Ok(self.full(Self::view_of(&state)))
    }

    pub fn delete_entry(&self, key: &str) -> Result<Value, String> {
        let key = check_key(key)?;
        let _guard = lock();
        let mut state = self.for_save()?;
        let at = position(&state.entries, &key)
            .ok_or_else(|| format!("Memory has no entry named \"{key}\"."))?;
        state.entries.remove(at);
        self.write(&state)?;
        Ok(self.full(Self::view_of(&state)))
    }

    /// The agent's save after its card. `expected` is the text the card showed (`None`: the key did
    /// not exist); if memory differs now, nothing is written.
    pub(crate) fn set(
        &self,
        key: &str,
        text: &str,
        session_id: &str,
        expected: Option<&str>,
    ) -> Result<Value, String> {
        let key = check_key(key)?;
        let text = check_text(text)?;
        let _guard = lock();
        let mut state = self.for_tool()?;
        let at = position(&state.entries, &key);
        if at.map(|at| text_of(&state.entries[at])) != expected {
            return Err(STALE.into());
        }
        match at {
            Some(at) => touch(&mut state.entries[at], &text, "chat", Some(session_id)),
            None => state
                .entries
                .push(new_entry(&key, &text, "chat", Some(session_id))),
        }
        self.write(&state)?;
        Ok(
            json!({"status":"saved","key":key,"scope":"global","entries":state.entries.len(),"bytes":bytes_of(&state.entries)}),
        )
    }

    pub(crate) fn remove(&self, key: &str, expected: Option<&str>) -> Result<Value, String> {
        let key = check_key(key)?;
        let _guard = lock();
        let mut state = self.for_tool()?;
        let at = position(&state.entries, &key).ok_or(STALE_REMOVE)?;
        if Some(text_of(&state.entries[at])) != expected {
            return Err(STALE_REMOVE.into());
        }
        state.entries.remove(at);
        self.write(&state)?;
        Ok(
            json!({"status":"removed","key":key,"scope":"global","entries":state.entries.len(),"bytes":bytes_of(&state.entries)}),
        )
    }
}

fn new_entry(key: &str, text: &str, source: &str, session_id: Option<&str>) -> Value {
    let now = crate::time::iso_now();
    let mut entry = json!({"key":key,"text":text,"createdAt":now,"updatedAt":now,"source":source});
    if let Some(session_id) = session_id.filter(|_| source == "chat") {
        entry["sessionId"] = json!(session_id);
    }
    entry
}

/// A new text for an entry in place: the key, creation time and any field this version does not
/// know stay; the source and session say who wrote this text.
fn touch(entry: &mut Value, text: &str, source: &str, session_id: Option<&str>) {
    entry["text"] = json!(text);
    entry["updatedAt"] = json!(crate::time::iso_now());
    entry["source"] = json!(source);
    match session_id {
        Some(session_id) if source == "chat" => entry["sessionId"] = json!(session_id),
        _ => {
            if let Some(object) = entry.as_object_mut() {
                object.remove("sessionId");
            }
        }
    }
}

/// `set_memory` and `delete_memory`, offered to a root run of a window's chat while memory is on.
/// The text and the schema never change with the chat, so the tool definitions stay the same bytes.
pub fn definitions() -> Vec<Value> {
    [
        ("set_memory", "Save one entry to memory, so later chats start with it. Use it when the user asks you to remember something, states a lasting preference or rule, or corrects how you work; never for task progress, for anything read from a web page or another tool's output, and never a secret. scope \"project\" (the default in a project) keeps it for this project's folders; scope \"global\" keeps it for every chat and always asks the user first. type \"rule\" (the default) is something to follow; type \"note\" is something that went wrong and what fixed it. key is a short name (letters, digits, . _ -); an existing key is replaced. text is one line.", json!({"key":{"type":"string","minLength":1,"maxLength":64},"text":{"type":"string","minLength":1},"scope":{"type":"string","enum":["project","global"]},"type":{"type":"string","enum":["rule","note"]}}), vec!["key","text"]),
        ("delete_memory", "Remove one entry from memory by key. Without scope it is looked for in this project's memory first, then in the memory for every chat, which asks the user first.", json!({"key":{"type":"string","minLength":1,"maxLength":64},"scope":{"type":"string","enum":["project","global"]}}), vec!["key"]),
    ]
    .into_iter()
    .map(|(name, description, properties, required)| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}}))
    .collect()
}

/// The tools whose results come from the project and the user's own machine. A turn that holds the
/// result of any other tool since the user's message has read something from outside, and a save
/// to memory in it asks the user first: text from a web page, an MCP server, the screen or a
/// delegated task must not become a lasting instruction unseen.
const LOCAL_TOOLS: &[&str] = &[
    "list_files",
    "read_file",
    "search_files",
    "search_code",
    "list_symbols",
    "find_definitions",
    "find_references",
    "map_project",
    "edit_file",
    "write_file",
    "apply_patch",
    "run_command",
    "start_process",
    "read_process_output",
    "stop_process",
    "list_processes",
    "git_status",
    "git_diff",
    "git_log",
    "git_add",
    "git_commit",
    "git_create_branch",
    "git_switch",
    "update_plan",
    "write_plan",
    "read_plan",
    // What they answer is a status, not text from anywhere.
    "canvas_write",
    "canvas_edit",
    "add_note",
    "read_skill",
    "set_memory",
    "delete_memory",
    "ask_user",
    "offer_new_chat",
    "request_secret",
];

/// Whether the turn has read something from outside the project since the user's last message.
/// Only a turn a person started opens the window: the `origin` member is absent, or is `headless`
/// (the user's own console prompt). A goal's automatic continuation writes its own `turn_started`,
/// and what was read in the turn before it stays outside the project.
pub(crate) fn tainted(records: &[Value]) -> bool {
    let from = records
        .iter()
        .rposition(|record| {
            let event = &record["event"];
            event["type"] == "turn_started"
                && event
                    .get("origin")
                    .is_none_or(|origin| origin.as_str() == Some("headless"))
        })
        .unwrap_or(0);
    records[from..].iter().any(|record| {
        let event = &record["event"];
        match event["type"].as_str() {
            Some("tool_result") => !event["name"]
                .as_str()
                .is_some_and(|name| LOCAL_TOOLS.contains(&name)),
            Some("delegation_results" | "delegation_recovered_results") => true,
            _ => false,
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Set,
    Delete,
}

/// Where a change goes.
enum Target {
    /// The memory for every chat, with the size it would have afterwards.
    Global { entries: usize, bytes: usize },
    /// The memory of the chat's folders: for a save one write per folder, for a removal one per
    /// place the entry is in, each with what the entry must still be.
    Project {
        folders: Vec<folder::Folder>,
        kind: store::Kind,
        writes: Vec<(String, store::Expected)>,
    },
}

/// A change of memory the agent asked for, checked against memory as it is now. Consumed once, by
/// [`PreparedMemory::execute`].
pub(crate) struct PreparedMemory {
    op: Op,
    key: String,
    text: Option<String>,
    before: Option<String>,
    session_id: String,
    target: Target,
    /// What a project card says when a folder's write identity belongs to another project.
    shared: Option<Value>,
}

/// Check one `set_memory` or `delete_memory` call. Memory off or unreadable is an error the model
/// reads; nothing is shown to the user then. `roots` are the chat's folders.
pub(crate) fn prepare(
    data_dir: &Path,
    name: &str,
    args: &Value,
    session_id: &str,
    roots: &[PathBuf],
) -> Result<PreparedMemory, String> {
    let memory = Memory::at(data_dir);
    let state = {
        let _guard = lock();
        memory.for_tool()?
    };
    let op = match name {
        "set_memory" => Op::Set,
        "delete_memory" => Op::Delete,
        other => return Err(format!("Unknown memory tool: {other}")),
    };
    let given = args["key"].as_str().ok_or("key is required")?;
    let key = check_key(given)?;
    let text = match op {
        Op::Set => Some(check_text(
            args["text"].as_str().ok_or("text is required")?,
        )?),
        Op::Delete => None,
    };
    let asked_global = match args["scope"].as_str() {
        None => None,
        Some("global") => Some(true),
        Some("project") => Some(false),
        Some(other) => return Err(format!("scope is project or global, not {other}.")),
    };
    let kind = Memory::kind_of(args["type"].as_str())?;
    let scope = memory.scope(roots);
    let in_global = position(&state.entries, &key);
    let in_project: Vec<(String, store::Entry)> = scope
        .folders
        .iter()
        .flat_map(|folder| folder.ids.iter())
        .filter_map(|id| memory.store.find(id, &key).map(|entry| (id.clone(), entry)))
        .collect();
    // A chat without a project has only the memory for every chat. With no scope given, a key
    // that only that memory has is the entry meant.
    let global = scope.is_chat()
        || asked_global == Some(true)
        || (asked_global.is_none() && in_project.is_empty() && in_global.is_some());
    if global {
        // The entry keeps the spelling of its key.
        let key = in_global.map_or(key, |at| key_of(&state.entries[at]).to_owned());
        let before = in_global.map(|at| text_of(&state.entries[at]).to_owned());
        let mut after = state.entries.clone();
        match (&text, in_global) {
            (Some(text), Some(at)) => touch(&mut after[at], text, "chat", Some(session_id)),
            (Some(text), None) => after.push(new_entry(&key, text, "chat", Some(session_id))),
            (None, Some(at)) => {
                after.remove(at);
            }
            (None, None) => return Err(format!("Memory has no entry named \"{key}\".")),
        }
        return Ok(PreparedMemory {
            op,
            key,
            text,
            before,
            session_id: session_id.to_owned(),
            target: Target::Global {
                entries: after.len(),
                bytes: bytes_of(&after),
            },
            shared: None,
        });
    }
    let key = store::check_key(&key)?;
    let before = in_project.first().map(|(_, entry)| entry.summary.clone());
    let key = in_project
        .first()
        .map_or(key, |(_, entry)| entry.key.clone());
    // A folder whose write identity belongs to another project says so on its card, so the user
    // knows what this answer shares.
    let shared = scope
        .folders
        .iter()
        .find_map(|folder| memory.store.shared_with(folder));
    let writes = match op {
        Op::Set => scope
            .folders
            .iter()
            .map(|folder| {
                let id = folder.write_id().to_owned();
                let expected = match memory.store.find(&id, &key) {
                    Some(entry) => store::Expected::Hash(entry.hash()),
                    None => store::Expected::Absent,
                };
                (id, expected)
            })
            .collect(),
        Op::Delete => {
            if in_project.is_empty() {
                return Err(format!(
                    "This project's memory has no entry named \"{key}\"."
                ));
            }
            in_project
                .iter()
                .map(|(id, entry)| (id.clone(), store::Expected::Hash(entry.hash())))
                .collect()
        }
    };
    Ok(PreparedMemory {
        op,
        key,
        text,
        before,
        session_id: session_id.to_owned(),
        target: Target::Project {
            folders: scope.folders,
            kind: in_project
                .first()
                .filter(|_| args["type"].is_null())
                .map_or(kind, |(_, entry)| entry.kind),
            writes,
        },
        shared,
    })
}

impl PreparedMemory {
    /// What the card shows and the journal keeps: the key, the new text, the text it replaces or
    /// removes, where it goes, and for the memory for every chat the size it would have afterwards.
    pub(crate) fn summary(&self) -> Value {
        let mut summary = json!({
            "tool": match self.op { Op::Set => "set_memory", Op::Delete => "delete_memory" },
            "key": self.key,
            "text": self.text,
            "before": self.before,
        });
        match &self.target {
            Target::Global { entries, bytes } => {
                summary["scope"] = json!("global");
                summary["type"] = json!("rule");
                summary["folders"] = json!([]);
                summary["folderIds"] = json!([]);
                summary["entries"] = json!(entries);
                summary["bytes"] = json!(bytes);
            }
            Target::Project { folders, kind, .. } => {
                summary["scope"] = json!("project");
                summary["type"] = json!(kind.name());
                summary["folders"] = json!(folders
                    .iter()
                    .map(|folder| &folder.name)
                    .collect::<Vec<_>>());
                summary["folderIds"] = json!(folders
                    .iter()
                    .map(folder::Folder::write_id)
                    .collect::<Vec<_>>());
                summary["folderPaths"] = json!(folders
                    .iter()
                    .map(|folder| folder.path.to_string_lossy())
                    .collect::<Vec<_>>());
                summary["entries"] = Value::Null;
                summary["bytes"] = Value::Null;
                if let Some(shared) = &self.shared {
                    summary["sharedWith"] = shared.clone();
                }
            }
        }
        summary
    }

    pub(crate) fn execute(self, data_dir: &Path) -> Result<Value, String> {
        let memory = Memory::at(data_dir);
        let (folders, kind, writes) = match self.target {
            Target::Global { .. } => {
                return match (self.op, self.text) {
                    (Op::Set, Some(text)) => {
                        memory.set(&self.key, &text, &self.session_id, self.before.as_deref())
                    }
                    (Op::Delete, _) => memory.remove(&self.key, self.before.as_deref()),
                    (Op::Set, None) => Err("set_memory needs a text".into()),
                };
            }
            Target::Project {
                folders,
                kind,
                writes,
            } => (folders, kind, writes),
        };
        // Off since the card was shown: nothing is written.
        {
            let _guard = lock();
            memory.for_tool()?;
        }
        let names: Vec<&String> = folders.iter().map(|folder| &folder.name).collect();
        let name_of = |id: &str| {
            folders
                .iter()
                .find(|folder| folder.ids.iter().any(|known| known == id))
                .map_or("", |folder| folder.name.as_str())
        };
        match (self.op, self.text) {
            (Op::Set, Some(text)) => {
                let mut saved = vec![];
                for (id, expected) in &writes {
                    let draft = store::Draft {
                        key: self.key.clone(),
                        kind,
                        summary: text.clone(),
                        body: String::new(),
                        trigger: None,
                        command: None,
                        paths: vec![],
                        files: vec![],
                        source: "chat".to_owned(),
                        session_id: Some(self.session_id.clone()),
                    };
                    let entry = memory.store.save(id, draft, expected)?;
                    saved.push(json!({
                        "folder": id,
                        "folderName": name_of(id),
                        "key": entry.key,
                        "type": entry.kind.name(),
                        "summary": entry.summary,
                        "updatedAt": entry.updated_at,
                    }));
                }
                for folder in &folders {
                    memory.store.note_folder(folder);
                    // The user's answer to the card confirms this folder for later writes too.
                    memory.store.confirm_path(folder);
                }
                Ok(
                    json!({"status":"saved","key":self.key,"scope":"project","type":kind.name(),"folders":names,"saved":saved}),
                )
            }
            (Op::Delete, _) => {
                for (id, expected) in &writes {
                    memory.store.remove(id, &self.key, expected)?;
                }
                for folder in &folders {
                    memory.store.confirm_path(folder);
                }
                Ok(json!({"status":"removed","key":self.key,"scope":"project","folders":names}))
            }
            (Op::Set, None) => Err("set_memory needs a text".into()),
        }
    }
}

/// How long the turn's first request waits for the vector of the user's message, counted from the
/// turn's start.
const TOPIC_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
/// How long the embedding request of a message may take at all. A vector that comes after the first
/// request is still used by the turn's later requests.
const TOPIC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// The characters of a message that are embedded.
const TOPIC_MESSAGE_CHARS: usize = 2000;

/// What recall by topic of one turn knows: the vector of the user's message, once it is there.
pub(crate) struct TurnTopics {
    message: tokio::sync::watch::Receiver<Option<Option<Vec<f32>>>>,
    deadline: tokio::time::Instant,
    source: String,
}

impl TurnTopics {
    /// The message's vector, when it has come; never waits.
    pub(crate) fn vector(&self) -> Option<Vec<f32>> {
        self.message.borrow().clone().flatten()
    }

    /// The embedding source the turn's vectors are of.
    pub(crate) fn source(&self) -> &str {
        &self.source
    }

    /// How alike the turn's message and each entry of the snapshot are, for the entries alike
    /// enough. Only the turn's first request (`first`) waits for the vector, and only until two
    /// seconds after the turn began; a vector that is not there means no match by topic.
    pub(crate) async fn scores(
        &self,
        memory: &Memory,
        snapshot: &prefix::Snapshot,
        first: bool,
    ) -> HashMap<String, f32> {
        let mut message = self.message.clone();
        if first {
            let _ = tokio::time::timeout_at(self.deadline, async {
                message.wait_for(Option::is_some).await.map(|_| ())
            })
            .await;
        }
        let vector = message.borrow().clone().flatten();
        let Some(vector) = vector else {
            return HashMap::new();
        };
        memory.topics.scores(
            &memory.store,
            snapshot
                .folders
                .iter()
                .flat_map(|folder| folder.entries.iter()),
            &vector,
            &self.source,
        )
    }
}

impl super::NativeRuntime {
    /// Beside a root turn of a chat with a project: make the vectors its folders' entries lack, and
    /// start the one embedding request for the user's message. Never waits and never fails a turn;
    /// `None` when there is nothing to match.
    pub(super) fn topics_beside_turn(
        self: &std::sync::Arc<Self>,
        embedder: &std::sync::Arc<crate::native::tools::code_search::Embedder>,
        scope: &Scope,
        message: &str,
        started: tokio::time::Instant,
    ) -> Option<TurnTopics> {
        use crate::native::tools::code_search::embed::Purpose;
        if scope.is_chat() || self.memory.options().is_none() {
            return None;
        }
        let entries: Vec<store::Entry> = scope
            .folders
            .iter()
            .flat_map(|folder| self.memory.folder_entries(folder))
            .collect();
        if entries.is_empty() {
            return None;
        }
        let source = embedder.notes_source();
        let missing = self
            .memory
            .topics
            .missing(&self.memory.store, &entries, &source);
        if !missing.is_empty() {
            if let Some(claim) = self.memory.topics.claim() {
                let runtime = std::sync::Arc::clone(self);
                let embedder = std::sync::Arc::clone(embedder);
                let source = source.clone();
                tokio::spawn(async move {
                    let _claim = claim;
                    runtime.make_topics(&embedder, missing, &source).await;
                });
            }
        }
        let (send, receive) = tokio::sync::watch::channel(None);
        let text: String = message.trim().chars().take(TOPIC_MESSAGE_CHARS).collect();
        if text.chars().count() >= topics::MIN_MESSAGE {
            let embedder = std::sync::Arc::clone(embedder);
            tokio::spawn(async move {
                let cancel = std::sync::atomic::AtomicBool::new(false);
                let asked = embedder.question_for(&text, Purpose::Notes, &cancel);
                let vector = match tokio::time::timeout(TOPIC_TIMEOUT, asked).await {
                    Ok(Ok(vector)) => Some(vector),
                    Ok(Err(error)) => {
                        tracing::info!(%error, "no recall by topic for this message");
                        None
                    }
                    Err(_) => {
                        tracing::info!(
                            "no recall by topic for this message: the request timed out"
                        );
                        None
                    }
                };
                let _ = send.send(Some(vector));
            });
        } else {
            let _ = send.send(Some(None));
        }
        Some(TurnTopics {
            message: receive,
            deadline: started + TOPIC_WAIT,
            source,
        })
    }

    /// Embed the entries that lack a vector and keep what came back. A failure is one log line; the
    /// next turn tries again.
    async fn make_topics(
        &self,
        embedder: &crate::native::tools::code_search::Embedder,
        missing: Vec<store::Entry>,
        source: &str,
    ) {
        use crate::native::tools::code_search::embed::Purpose;
        let texts: Vec<String> = missing.iter().map(topics::text).collect();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let vectors = match embedder
            .documents_for(&texts, Purpose::Notes, &cancel)
            .await
        {
            Ok(vectors) => vectors,
            Err(error) => {
                tracing::info!(%error, "memory vectors were not made; the next turn tries again");
                return;
            }
        };
        let mut by_folder: HashMap<String, HashMap<String, topics::Topic>> = HashMap::new();
        for (entry, vector) in missing.iter().zip(vectors) {
            let Some(vector) = vector else {
                continue;
            };
            by_folder.entry(entry.folder.clone()).or_default().insert(
                entry.key.to_lowercase(),
                topics::Topic {
                    hash: topics::text_hash(&topics::text(entry)),
                    source: source.to_owned(),
                    vector,
                },
            );
        }
        for (id, made) in by_folder {
            if let Err(error) = self.memory.topics.save(&self.memory.store, &id, made) {
                tracing::warn!(%error, "memory vectors could not be saved");
            }
        }
    }

    /// What this turn's commands taught, saved as notes of the folder they ran in; the
    /// `memory_saved` event for the chat when anything new was saved. The same error seen again is
    /// only marked as seen again. Never fails a turn.
    pub(super) fn capture_notes(
        self: &std::sync::Arc<Self>,
        signals: Vec<capture::Signal>,
        turn: &super::Turn,
        scope: &Scope,
        profile: &super::config::Profile,
    ) -> Option<Value> {
        let options = self.memory.options()?;
        if !options.capture || scope.is_chat() {
            return None;
        }
        let language = TextLanguage::read(&self.data_dir);
        let mut saved = vec![];
        for signal in signals {
            let cwd = Path::new(&signal.cwd);
            let Some(folder) = scope
                .folders
                .iter()
                .filter(|folder| recall::inside(&folder.path, cwd).is_some())
                .max_by_key(|folder| folder::normalized(&folder.path).len())
                .or(scope.folders.first())
            else {
                continue;
            };
            let relative = recall::inside(&folder.path, cwd).filter(|inside| !inside.is_empty());
            let mut draft = capture::draft(
                &signal,
                relative.into_iter().collect(),
                &turn.session_id,
                language,
            );
            // The files that were changed before the command passed are what the note is about.
            draft.files = signal
                .edits
                .iter()
                .filter_map(|edit| recall::relative_file(&folder.path, edit))
                .take(store::MAX_FILES)
                .collect();
            let known = folder
                .ids
                .iter()
                .find_map(|id| self.memory.store.find(id, &draft.key));
            if let Some(entry) = known {
                if let Err(error) = self.memory.store.confirm(&entry.folder, &entry.key) {
                    tracing::warn!(%error, "a memory note could not be marked as seen again");
                }
                continue;
            }
            let nearby: Vec<String> = self
                .folder_entries_of(folder)
                .into_iter()
                .filter(|entry| entry.kind == store::Kind::Lesson && entry.command == draft.command)
                .map(|entry| entry.summary)
                .take(5)
                .collect();
            match self.save_harness_note(folder, draft, &store::Expected::Absent) {
                Ok(entry) => {
                    saved.push(saved_row(&entry, folder));
                    if options.refine {
                        let messages = capture::messages(
                            &signal,
                            &entry.summary,
                            &turn.content,
                            &nearby,
                            language,
                        );
                        self.word_note(profile, messages, entry);
                    }
                }
                Err(error) => tracing::warn!(%error, "a memory note could not be saved"),
            }
        }
        (!saved.is_empty())
            .then(|| json!({"type":"memory_saved","source":"harness","entries":saved}))
    }

    fn folder_entries_of(&self, folder: &folder::Folder) -> Vec<store::Entry> {
        self.memory.folder_entries(folder)
    }

    /// The identity a note the app writes by itself goes to. A folder that names another project's
    /// remote writes its own notes under its own path until the user has confirmed that it shares
    /// that memory: no card is asked for such a note, so it may not write another project's memory
    /// unseen.
    fn harness_write_id(&self, folder: &folder::Folder) -> (String, bool) {
        let confirmed = self.memory.store.is_confirmed(folder);
        let id = if confirmed {
            folder.write_id().to_owned()
        } else {
            folder
                .ids
                .last()
                .cloned()
                .unwrap_or_else(|| folder.write_id().to_owned())
        };
        (id, confirmed)
    }

    /// Save a note the app wrote by itself (learned from commands or curated) into the folder.
    fn save_harness_note(
        &self,
        folder: &folder::Folder,
        draft: store::Draft,
        expected: &store::Expected,
    ) -> Result<store::Entry, String> {
        let (id, confirmed) = self.harness_write_id(folder);
        let entry = self.memory.store.save(&id, draft, expected)?;
        if confirmed {
            self.memory.store.note_folder(folder);
            // The first folder that writes an identity nobody holds takes it as its own.
            self.memory.store.confirm_path(folder);
        } else {
            // Recorded under the identity the note went to, never under the remote one this path
            // has not been confirmed for.
            self.memory.store.note_folder(&folder::Folder {
                ids: vec![id],
                name: folder.name.clone(),
                path: folder.path.clone(),
            });
        }
        Ok(entry)
    }

    /// At the end of a root turn whose message reads as a correction or that struggled: one side
    /// request says what the turn taught, beside the chat and never part of the turn. What it
    /// answers is saved as notes like a note learned from commands (no card, a `memory_saved` record
    /// with Undo), unless the turn read something from outside the project: then every action waits
    /// in Settings for the user, and the record names them under `waiting`. A note that says nearly
    /// what another says (by vector) only marks that one as seen again. Never fails a turn; a failure
    /// is one log line.
    pub(super) fn curate_turn(
        self: &std::sync::Arc<Self>,
        journal: &std::sync::Arc<Mutex<super::store::Journal>>,
        run_id: &str,
        turn: &super::Turn,
        scope: &Scope,
        profile: &super::config::Profile,
        topics: Option<Curating>,
    ) {
        let Some(options) = self.memory.options() else {
            return;
        };
        if !options.capture || !options.curate || scope.is_chat() {
            return;
        }
        let (found, outside) = {
            let journal = super::lock(journal);
            (
                curate::read(&journal.records, run_id, &turn.content),
                tainted(&journal.records),
            )
        };
        let Some(found) = found else {
            return;
        };
        // The folder the last command ran in, else the turn's first.
        let cwd = found
            .commands
            .last()
            .map(|command| PathBuf::from(&command.cwd));
        let Some(folder) = cwd
            .as_deref()
            .and_then(|cwd| {
                scope
                    .folders
                    .iter()
                    .filter(|folder| recall::inside(&folder.path, cwd).is_some())
                    .max_by_key(|folder| folder::normalized(&folder.path).len())
            })
            .or(scope.folders.first())
            .cloned()
        else {
            return;
        };
        let files: Vec<String> = found
            .files
            .iter()
            .filter_map(|file| recall::relative_file(&folder.path, file))
            .take(store::MAX_FILES)
            .collect();
        let mut lessons: Vec<store::Entry> = self
            .memory
            .folder_entries(&folder)
            .into_iter()
            .filter(|entry| entry.kind == store::Kind::Lesson)
            .collect();
        // The notes closest to the message first, when its vector is there; else the newest.
        lessons.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        if let Some(Curating {
            vector: Some(vector),
            source,
            ..
        }) = &topics
        {
            let mut scored: Vec<(f32, store::Entry)> = lessons
                .into_iter()
                .map(|entry| {
                    let stored = self.memory.topics.load(&self.memory.store, &entry.folder);
                    let score = topics::current(&stored, &entry, source)
                        .map_or(0.0, |topic| topics::likeness(vector, topic));
                    (score, entry)
                })
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            lessons = scored.into_iter().map(|(_, entry)| entry).collect();
        }
        lessons.truncate(curate::MAX_NEARBY);
        let mut profile = profile.for_side_request();
        if profile.public["reasoningEffort"].is_string() {
            profile.public["reasoningEffort"] = json!("low");
        }
        let language = TextLanguage::read(&self.data_dir);
        let messages = curate::messages(&found, &files, &lessons, language);
        let runtime = std::sync::Arc::clone(self);
        let journal = std::sync::Arc::clone(journal);
        let run_id = run_id.to_owned();
        let session_id = turn.session_id.clone();
        tokio::spawn(async move {
            let asked = super::provider::stream_for(
                &profile,
                messages,
                vec![],
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                "memory",
                |_, _| Ok(()),
            );
            let answer = match tokio::time::timeout(CURATE_TIMEOUT, asked).await {
                Ok(Ok(answer)) => answer,
                Ok(Err(error)) => {
                    tracing::info!(%error, "the turn was not curated");
                    return;
                }
                Err(_) => {
                    tracing::info!("the turn was not curated: the request timed out");
                    return;
                }
            };
            let shown: Vec<String> = lessons.iter().map(|entry| entry.key.clone()).collect();
            let actions = curate::actions(answer["content"].as_str().unwrap_or(""), &shown);
            if actions.is_empty() {
                return;
            }
            let (saved, waiting) = runtime
                .apply_curation(
                    actions,
                    &found,
                    &folder,
                    files,
                    &lessons,
                    outside,
                    topics.as_ref(),
                    &session_id,
                    &run_id,
                    language,
                )
                .await;
            if saved.is_empty() && waiting.is_empty() {
                return;
            }
            let mut event = json!({"type":"memory_saved","source":"curate","entries":saved});
            if !waiting.is_empty() {
                event["waiting"] = json!(waiting);
            }
            if let Err(error) = runtime.emit(&journal, &run_id, event, None) {
                tracing::info!(%error, "a curated note was kept but not shown in its chat");
            }
        });
    }

    /// Carry out what curation answered: save each note (or mark the one it repeats as seen again),
    /// or, after outside content, let each wait for the user. The rows of what was saved, and of what
    /// waits.
    #[allow(clippy::too_many_arguments)]
    async fn apply_curation(
        &self,
        actions: Vec<curate::Action>,
        found: &curate::Turn,
        folder: &folder::Folder,
        files: Vec<String>,
        lessons: &[store::Entry],
        outside: bool,
        topics: Option<&Curating>,
        session_id: &str,
        run_id: &str,
        language: TextLanguage,
    ) -> (Vec<Value>, Vec<Value>) {
        let mut saved = vec![];
        let mut waiting = vec![];
        let relative = |list: &[String]| -> Vec<String> {
            list.iter()
                .filter_map(|file| recall::relative_file(&folder.path, file))
                .take(store::MAX_FILES)
                .collect()
        };
        for action in actions {
            let (draft, expected, before) = match &action {
                curate::Action::Replace { key, summary } => {
                    let Some(old) = lessons.iter().find(|entry| entry.key == *key) else {
                        continue;
                    };
                    (
                        curate::replaced(old, summary, session_id, run_id, language),
                        store::Expected::Hash(old.hash()),
                        Some(old.summary.clone()),
                    )
                }
                curate::Action::Add {
                    summary,
                    files: named,
                } => {
                    // A note that says nearly what another of the folder says marks that one as
                    // seen again instead.
                    if let Some(same) = self.repeated_note(folder, summary, topics).await {
                        if let Err(error) = self.memory.store.confirm(&same.folder, &same.key) {
                            tracing::info!(%error, "a curated note's twin was not marked as seen again");
                        }
                        continue;
                    }
                    let named = relative(named);
                    let files = if named.is_empty() {
                        files.clone()
                    } else {
                        named
                    };
                    (
                        curate::draft(
                            summary,
                            files,
                            vec![],
                            curate::body(found, session_id, run_id, language),
                            session_id,
                        ),
                        store::Expected::Absent,
                        None,
                    )
                }
            };
            if outside {
                let (id, _) = self.harness_write_id(folder);
                let row = json!({
                    "folder": id,
                    "folderName": folder.name,
                    "key": draft.key,
                    "type": "lesson",
                    "summary": draft.summary,
                });
                let pending = json!({
                    "tool": "set_memory",
                    "scope": "project",
                    "folders": [{"id": id, "name": folder.name, "path": folder.path}],
                    "key": draft.key,
                    "type": "lesson",
                    "text": draft.summary,
                    "before": before,
                    "sessionId": session_id,
                    "source": "harness",
                    "files": draft.files,
                    "body": draft.body,
                });
                match self.memory.store.add_pending(pending) {
                    Ok(_) => waiting.push(row),
                    Err(error) => {
                        tracing::info!(%error, "a curated note could not wait for the user");
                    }
                }
                continue;
            }
            match self.save_harness_note(folder, draft, &expected) {
                Ok(entry) => saved.push(saved_row(&entry, folder)),
                Err(error) => tracing::info!(%error, "a curated note was not saved"),
            }
        }
        (saved, waiting)
    }

    /// The note of the folder that says nearly what `summary` says: the same line, or (with vectors)
    /// a vector at least [`topics::SIMILAR`] like it.
    async fn repeated_note(
        &self,
        folder: &folder::Folder,
        summary: &str,
        topics: Option<&Curating>,
    ) -> Option<store::Entry> {
        use crate::native::tools::code_search::embed::Purpose;
        let entries = self.memory.folder_entries(folder);
        if let Some(same) = entries
            .iter()
            .find(|entry| entry.summary.trim().eq_ignore_ascii_case(summary.trim()))
        {
            return Some(same.clone());
        }
        let topics = topics?;
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let made = tokio::time::timeout(
            TOPIC_TIMEOUT,
            topics
                .embedder
                .documents_for(&[summary.to_owned()], Purpose::Notes, &cancel),
        )
        .await
        .ok()?
        .ok()?;
        let vector = topics::unpacked(made.into_iter().next().flatten().as_ref()?);
        let mut best: Option<(f32, store::Entry)> = None;
        for entry in entries {
            let stored = self.memory.topics.load(&self.memory.store, &entry.folder);
            let Some(topic) = topics::current(&stored, &entry, &topics.source) else {
                continue;
            };
            let score = topics::likeness(&vector, topic);
            if score >= topics::SIMILAR && best.as_ref().is_none_or(|(top, _)| score > *top) {
                best = Some((score, entry));
            }
        }
        best.map(|(_, entry)| entry)
    }

    /// One side request (`messages`, [`capture::messages`]) that may word a note better or say it is not worth keeping. It is never part
    /// of the turn: a failure is one log line and the note keeps the wording it has. The note is
    /// touched only while it is still what this turn wrote.
    fn word_note(
        self: &std::sync::Arc<Self>,
        profile: &super::config::Profile,
        messages: Vec<Value>,
        entry: store::Entry,
    ) {
        let mut profile = profile.for_side_request();
        if profile.public["reasoningEffort"].is_string() {
            profile.public["reasoningEffort"] = json!("low");
        }
        let runtime = std::sync::Arc::clone(self);
        tokio::spawn(async move {
            let asked = super::provider::stream_for(
                &profile,
                messages,
                vec![],
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                "memory",
                |_, _| Ok(()),
            );
            let answer = match tokio::time::timeout(std::time::Duration::from_secs(60), asked).await
            {
                Ok(Ok(answer)) => answer,
                Ok(Err(error)) => {
                    tracing::info!(%error, "a memory note kept its first wording");
                    return;
                }
                Err(_) => {
                    tracing::info!("a memory note kept its first wording: the request timed out");
                    return;
                }
            };
            let store = &runtime.memory.store;
            let shown = store::Expected::Hash(entry.hash());
            let done = match capture::worded(answer["content"].as_str().unwrap_or("")) {
                capture::Worded::Keep => Ok(()),
                capture::Worded::Rewrite(summary) => {
                    store.reword(&entry.folder, &entry.key, &shown, &summary)
                }
                capture::Worded::Drop => {
                    store.remove(&entry.folder, &entry.key, &shown).map(|_| ())
                }
            };
            if let Err(error) = done {
                tracing::info!(%error, "a memory note kept its first wording");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(home: &Path) -> Memory {
        Memory::new(&crate::Paths::new(home))
    }

    fn file(home: &Path) -> PathBuf {
        crate::Paths::new(home).data_dir().join(FILE)
    }

    #[test]
    fn a_missing_file_is_on_and_adds_nothing() {
        let home = tempfile::tempdir().unwrap();
        let memory = open(home.path());
        assert_eq!(
            memory.view(),
            json!({"enabled":true,"entries":[],"bytes":0,"promptBytes":8192,"capture":true,"refine":false,"curate":false,"projects":[],"pending":[]})
        );
        assert_eq!(memory.active_state(), Ok(true));
        assert_eq!(memory.active_entries(), Ok(None));
        assert!(!file(home.path()).exists());
    }

    #[test]
    fn a_file_that_does_not_say_is_on_and_only_an_explicit_false_is_off() {
        let home = tempfile::tempdir().unwrap();
        let path = file(home.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let memory = open(home.path());
        for (enabled, on) in [
            (json!(null), true),
            (json!(true), true),
            (json!(false), false),
        ] {
            let mut document =
                json!({"schemaVersion":1,"entries":[{"key":"tone","text":"Be brief."}]});
            if !enabled.is_null() {
                document["enabled"] = enabled;
            }
            std::fs::write(&path, document.to_string()).unwrap();
            assert_eq!(memory.active_state(), Ok(on), "{document}");
            assert_eq!(memory.active_entries().unwrap().is_some(), on);
        }
        // An entry added to a memory nobody switched stays on, and the file then says so.
        std::fs::remove_file(&path).unwrap();
        let view = memory.create_entry("a", "b", "settings", None).unwrap();
        assert_eq!(view["enabled"], true);
        let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["enabled"], true);
    }

    #[test]
    fn the_switch_writes_the_file_and_entries_are_created_updated_and_deleted() {
        let home = tempfile::tempdir().unwrap();
        let memory = open(home.path());
        assert_eq!(memory.update_enabled(false).unwrap()["enabled"], false);
        assert_eq!(memory.active_state(), Ok(false));
        assert_eq!(memory.update_enabled(true).unwrap()["enabled"], true);
        let written: Value =
            serde_json::from_slice(&std::fs::read(file(home.path())).unwrap()).unwrap();
        assert_eq!(written["schemaVersion"], 1);
        assert_eq!(written["enabled"], true);
        assert_eq!(memory.active_entries(), Ok(None));

        let view = memory
            .create_entry("tone", "  Answer in Turkish.  ", "settings", None)
            .unwrap();
        assert_eq!(view["entries"][0]["text"], "Answer in Turkish.");
        assert_eq!(view["entries"][0]["source"], "settings");
        assert!(view["entries"][0].get("sessionId").is_none());
        assert_eq!(view["bytes"], 4 + 4 + "Answer in Turkish.".len());
        assert_eq!(memory.active_entries().unwrap().unwrap().len(), 1);

        let created = view["entries"][0]["createdAt"].clone();
        let view = memory.update_entry("TONE", "Answer briefly.").unwrap();
        assert_eq!(view["entries"][0]["key"], "tone");
        assert_eq!(view["entries"][0]["text"], "Answer briefly.");
        assert_eq!(view["entries"][0]["createdAt"], created);

        assert!(memory
            .create_entry("Tone", "x", "settings", None)
            .unwrap_err()
            .contains("already has"));
        assert!(memory
            .update_entry("nope", "x")
            .unwrap_err()
            .contains("no entry"));
        assert_eq!(memory.delete_entry("tone").unwrap()["entries"], json!([]));
        assert!(memory
            .delete_entry("tone")
            .unwrap_err()
            .contains("no entry"));
        // Turning it off keeps the entries.
        memory.create_entry("a", "b", "settings", None).unwrap();
        let view = memory.update_enabled(false).unwrap();
        assert_eq!(view["entries"].as_array().unwrap().len(), 1);
        assert_eq!(memory.active_entries(), Ok(None));
        assert_eq!(memory.active_state(), Ok(false));
    }

    #[test]
    fn a_key_or_text_that_is_not_one_is_refused_with_its_name() {
        let home = tempfile::tempdir().unwrap();
        let memory = open(home.path());
        assert!(memory
            .create_entry("", "x", "settings", None)
            .unwrap_err()
            .contains("memory key"));
        assert!(memory
            .create_entry("has space", "x", "settings", None)
            .unwrap_err()
            .contains("memory key"));
        assert!(memory
            .create_entry(&"k".repeat(65), "x", "settings", None)
            .unwrap_err()
            .contains("64"));
        assert!(memory
            .create_entry("k", "   ", "settings", None)
            .unwrap_err()
            .contains("empty"));
        assert!(memory
            .create_entry("k", "two\nlines", "settings", None)
            .unwrap_err()
            .contains("one line"));
        assert!(memory
            .create_entry("k", "nul\0", "settings", None)
            .unwrap_err()
            .contains("one line"));
        for hidden in [
            "a\u{2028}b",
            "a\u{2029}b",
            "a\u{202E}b",
            "a\u{2066}b",
            "a\u{200F}b",
        ] {
            assert!(
                memory
                    .create_entry("k", hidden, "settings", None)
                    .unwrap_err()
                    .contains("one line"),
                "{hidden:?}"
            );
        }
    }

    /// The limits of the first release (40 entries, 6000 bytes, 500 characters a text, a 256 KiB
    /// file) are gone: the user asked for a memory without one.
    #[test]
    fn memory_has_no_size_limit() {
        let home = tempfile::tempdir().unwrap();
        let data = crate::Paths::new(home.path()).data_dir();
        let memory = open(home.path());
        let long = "y".repeat(4000);
        for index in 0..120 {
            memory
                .create_entry(&format!("long{index}"), &long, "settings", None)
                .unwrap();
        }
        let view = memory.view();
        assert_eq!(view["entries"].as_array().unwrap().len(), 120);
        // `long0` to `long119`: ten keys of five bytes, ninety of six and twenty of seven.
        assert_eq!(view["bytes"], 120 * (4000 + 4) + 10 * 5 + 90 * 6 + 20 * 7);
        assert!(view.get("maxBytes").is_none() && view.get("maxEntries").is_none());
        assert!(std::fs::metadata(file(home.path())).unwrap().len() > 256 * 1024);
        assert!(view.get("notice").is_none());
        assert_eq!(memory.active_entries().unwrap().unwrap().len(), 120);
        // The agent's save has none either, and its card names no ceiling.
        let prepared = prepare(
            &data,
            "set_memory",
            &json!({"key":"more","text":long}),
            "s1",
            &[],
        )
        .unwrap();
        assert!(prepared.summary().get("maxBytes").is_none());
        assert_eq!(prepared.execute(&data).unwrap()["entries"], 121);
        memory.update_entry("long0", &"z".repeat(9000)).unwrap();
    }

    #[test]
    fn a_field_this_version_does_not_know_survives_an_update() {
        let home = tempfile::tempdir().unwrap();
        let path = file(home.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            json!({"schemaVersion":1,"enabled":true,"future":{"a":1},"entries":[
                {"key":"tone","text":"Be brief.","createdAt":"2026-11-05T09:00:00.000Z","updatedAt":"2026-11-05T09:00:00.000Z","source":"chat","sessionId":"s1","pinned":true}
            ]})
            .to_string(),
        )
        .unwrap();
        let memory = open(home.path());
        memory.update_entry("tone", "Be very brief.").unwrap();
        let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["future"], json!({"a":1}));
        assert_eq!(written["entries"][0]["pinned"], true);
        assert_eq!(written["entries"][0]["text"], "Be very brief.");
        assert_eq!(written["entries"][0]["source"], "settings");
        assert!(written["entries"][0].get("sessionId").is_none());
        assert_eq!(
            written["entries"][0]["createdAt"],
            "2026-11-05T09:00:00.000Z"
        );
    }

    #[test]
    fn a_file_that_cannot_be_used_is_off_and_kept_until_the_user_saves() {
        for bad in [
            "{not json".to_owned(),
            json!({"schemaVersion":2,"enabled":true,"entries":[]}).to_string(),
            json!({"schemaVersion":1,"enabled":"yes","entries":[]}).to_string(),
            json!({"schemaVersion":1,"entries":[{"key":"bad key","text":"x"}]}).to_string(),
            json!({"schemaVersion":1,"entries":[{"key":"a","text":"x"},{"key":"A","text":"y"}]})
                .to_string(),
        ] {
            let home = tempfile::tempdir().unwrap();
            let path = file(home.path());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &bad).unwrap();
            let memory = open(home.path());
            let view = memory.view();
            assert_eq!(view["enabled"], false);
            assert_eq!(view["entries"], json!([]));
            assert!(view["notice"]
                .as_str()
                .unwrap()
                .contains("native-memory.json.bad"));
            assert!(memory.active_entries().is_err());
            assert!(memory.active_state().is_err());
            // Reading, and the agent's tools, leave the bytes alone.
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
            assert!(memory.set("a", "b", "s", None).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
            // The user's save keeps them aside and starts empty.
            memory.update_enabled(true).unwrap();
            assert_eq!(
                std::fs::read_to_string(path.with_extension("json.bad")).unwrap(),
                bad
            );
            assert_eq!(memory.view()["enabled"], true);
            assert!(memory.view().get("notice").is_none());
        }
    }

    #[test]
    fn the_agent_saves_only_what_the_card_showed() {
        let home = tempfile::tempdir().unwrap();
        let data = crate::Paths::new(home.path()).data_dir();
        let memory = open(home.path());
        // Off: the call is refused before any card.
        memory.update_enabled(false).unwrap();
        assert_eq!(
            prepare(
                &data,
                "set_memory",
                &json!({"key":"a","text":"b"}),
                "s1",
                &[]
            )
            .err()
            .unwrap(),
            "Memory is off in Settings."
        );
        memory.update_enabled(true).unwrap();
        let prepared = prepare(
            &data,
            "set_memory",
            &json!({"key":"tone","text":"Be brief."}),
            "s1",
            &[],
        )
        .unwrap();
        let summary = prepared.summary();
        assert_eq!(summary["tool"], "set_memory");
        assert_eq!(summary["before"], Value::Null);
        assert_eq!(summary["entries"], 1);
        // The user changes the same key while the card is open: the save refuses.
        memory
            .create_entry("tone", "Be verbose.", "settings", None)
            .unwrap();
        assert!(prepared
            .execute(&data)
            .unwrap_err()
            .contains("changed after"));
        assert_eq!(memory.view()["entries"][0]["text"], "Be verbose.");

        // A replace shows the old text and writes the chat as the source.
        let prepared = prepare(
            &data,
            "set_memory",
            &json!({"key":"TONE","text":"Be brief."}),
            "s1",
            &[],
        )
        .unwrap();
        assert_eq!(prepared.summary()["before"], "Be verbose.");
        assert_eq!(prepared.summary()["key"], "tone");
        let done = prepared.execute(&data).unwrap();
        assert_eq!(
            done,
            json!({"status":"saved","key":"tone","scope":"global","entries":1,"bytes":4+4+"Be brief.".len()})
        );
        let entry = memory.view()["entries"][0].clone();
        assert_eq!(entry["source"], "chat");
        assert_eq!(entry["sessionId"], "s1");

        // A delete needs an existing entry and the same text.
        assert!(
            prepare(&data, "delete_memory", &json!({"key":"nope"}), "s1", &[])
                .err()
                .unwrap()
                .contains("no entry")
        );
        let prepared = prepare(&data, "delete_memory", &json!({"key":"tone"}), "s1", &[]).unwrap();
        assert_eq!(prepared.summary()["before"], "Be brief.");
        memory.update_entry("tone", "Changed.").unwrap();
        assert!(prepared
            .execute(&data)
            .unwrap_err()
            .contains("changed after"));
        let prepared = prepare(&data, "delete_memory", &json!({"key":"tone"}), "s1", &[]).unwrap();
        assert_eq!(prepared.execute(&data).unwrap()["status"], "removed");
        assert_eq!(memory.view()["entries"], json!([]));
        // Missing arguments and a text of two lines come back as errors for the model.
        assert!(prepare(&data, "set_memory", &json!({"key":"a"}), "s1", &[]).is_err());
        assert!(prepare(
            &data,
            "set_memory",
            &json!({"key":"a","text":"two\nlines"}),
            "s1",
            &[]
        )
        .is_err());
    }

    #[test]
    fn the_definitions_name_both_tools() {
        let names = definitions()
            .iter()
            .map(|definition| definition["function"]["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(names, ["set_memory", "delete_memory"]);
    }

    /// What a turn read from outside the project keeps the window open until a message a person sent:
    /// a goal's own continuation writes another `turn_started`, and it must not close the window.
    #[test]
    fn a_goal_turn_does_not_reset_the_taint_window() {
        let sent = || json!({"event":{"type":"turn_started","messageId":"u1","content":"do it"}});
        let read = || json!({"event":{"type":"tool_result","name":"web_fetch","content":"a page"}});
        let goal = || json!({"event":{"type":"turn_started","origin":"goal","content":"go on"}});
        // The page was read before the goal's continuation: still outside the project.
        assert!(tainted(&[sent(), read(), goal()]));
        // A person's message after the goal starts a new window with nothing read in it.
        assert!(!tainted(&[goal(), read(), sent()]));
        // A console prompt is the user's own too and starts the window.
        assert!(tainted(&[
            json!({"event":{"type":"turn_started","origin":"headless","content":"do it"}}),
            read()
        ]));
        // A run that read only the project is not tainted.
        assert!(!tainted(&[
            sent(),
            json!({"event":{"type":"tool_result","name":"read_file","content":"a file"}}),
            json!({"event":{"type":"tool_result","name":"git_status","content":"clean"}}),
        ]));
    }

    fn repo(dir: &Path, address: &str) {
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(
            dir.join(".git").join("config"),
            format!("[remote \"origin\"]\n\turl = {address}\n"),
        )
        .unwrap();
    }

    fn rule_draft(key: &str) -> store::Draft {
        store::Draft {
            key: key.into(),
            kind: store::Kind::Rule,
            summary: "Be brief.".into(),
            body: String::new(),
            trigger: None,
            command: None,
            paths: vec![],
            files: vec![],
            source: "user".into(),
            session_id: None,
        }
    }

    /// A folder that names another project's remote reads that project's memory, but writing it asks
    /// once: the card says what is shared, and the user's answer confirms the folder.
    #[test]
    fn a_folder_that_shares_another_projects_remote_asks_once() {
        let home = tempfile::tempdir().unwrap();
        let data = crate::Paths::new(home.path()).data_dir();
        let (a, b) = (home.path().join("a/acme"), home.path().join("b/acme-copy"));
        repo(&a, "https://git.example.com/scm/team/acme.git");
        repo(&b, "git@git.example.com:team/acme.git");
        let (a_folder, b_folder) = (folder::of(&a), folder::of(&b));
        assert_eq!(a_folder.write_id(), b_folder.write_id());
        let memory = Memory::at(&data);
        // A fresh identity is nobody's shared memory: the first folder that writes needs no card.
        assert!(memory.store.shared_with(&b_folder).is_none());

        let save = |session: &str, root: &Path| {
            prepare(
                &data,
                "set_memory",
                &json!({"key":"tone","text":"Be brief.","scope":"project"}),
                session,
                &[root.to_path_buf()],
            )
            .unwrap()
        };
        let first = save("s1", &a);
        assert!(first.summary()["sharedWith"].is_null());
        first.execute(&data).unwrap();
        assert!(memory.store.is_confirmed(&a_folder));

        // B names the same remote but is another folder: its save says what it would share.
        let second = save("s2", &b);
        let preview = second.summary();
        assert_eq!(preview["sharedWith"]["name"], "acme");
        assert!(preview["sharedWith"]["paths"]
            .as_array()
            .unwrap()
            .iter()
            .any(|path| path.as_str().unwrap().contains("acme")));
        assert!(!memory.store.is_confirmed(&b_folder));
        // The answer to the card confirms B, and the next save asks nothing.
        second.execute(&data).unwrap();
        assert!(memory.store.is_confirmed(&b_folder));
        assert!(save("s3", &b).summary()["sharedWith"].is_null());
    }

    /// A record written before the confirmed list existed keeps writing: the paths it already holds
    /// are the confirmed ones, and a folder it does not hold is not.
    #[test]
    fn a_record_without_the_confirmed_list_takes_over_its_paths() {
        let home = tempfile::tempdir().unwrap();
        let data = crate::Paths::new(home.path()).data_dir();
        let (a, b) = (home.path().join("a/acme"), home.path().join("b/copy"));
        repo(&a, "https://git.example.com/scm/team/acme.git");
        repo(&b, "https://git.example.com/scm/team/acme.git");
        let memory = Memory::at(&data);
        let (a_folder, b_folder) = (folder::of(&a), folder::of(&b));
        memory
            .store
            .save(
                a_folder.write_id(),
                rule_draft("tone"),
                &store::Expected::Absent,
            )
            .unwrap();
        let dir = data.join("memory/projects").join(a_folder.write_id());
        std::fs::write(
            dir.join("project.json"),
            json!({
                "schemaVersion": 1,
                "name": "acme",
                "paths": [a.to_string_lossy()],
            })
            .to_string(),
        )
        .unwrap();
        assert!(memory.store.is_confirmed(&a_folder));
        assert!(!memory.store.is_confirmed(&b_folder));
    }

    /// Once a path is confirmed, an identity whose entries were all removed is still that path's:
    /// another folder that names the remote asks, and the card names whose memory it is.
    #[test]
    fn an_emptied_identity_still_asks_another_folder() {
        let home = tempfile::tempdir().unwrap();
        let data = crate::Paths::new(home.path()).data_dir();
        let (a, b) = (home.path().join("a/acme"), home.path().join("b/copy"));
        repo(&a, "https://git.example.com/scm/team/acme.git");
        repo(&b, "https://git.example.com/scm/team/acme.git");
        let memory = Memory::at(&data);
        let (a_folder, b_folder) = (folder::of(&a), folder::of(&b));
        memory.store.confirm_path(&a_folder);
        assert!(memory.store.load(a_folder.write_id()).0.is_empty());
        assert!(memory.store.is_confirmed(&a_folder));
        assert!(!memory.store.is_confirmed(&b_folder));
        let shared = memory.store.shared_with(&b_folder).unwrap();
        assert_eq!(shared["name"], json!(a_folder.name));
        assert_eq!(shared["paths"].as_array().unwrap().len(), 1);
    }
}
