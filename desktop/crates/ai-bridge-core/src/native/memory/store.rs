//! Project memory on disk: one Markdown file per entry, in a folder per project identity.
//!
//! ```text
//! ~/.ai-bridge/memory/
//!   projects/<folder id>/project.json   the name, the paths it was seen at and the paths confirmed
//!                                       to write it
//!   projects/<folder id>/<key>.md       one entry
//!   projects/<folder id>/archive/       entries a newer one replaced or the user removed
//!   projects/<folder id>/uses.json      how often an entry was delivered (lossy)
//!   pending/<id>.json                   a save that waits for the user
//! ```
//!
//! An entry is frontmatter and a body. A file this version cannot read leaves out that one entry,
//! with a reason Settings shows; it never turns memory off. Nothing here is deleted by the app: a
//! replaced or removed entry moves to `archive/`, and only the user empties that.
//!
//! Reading is cheap on purpose, because every model request reads memory: a folder is listed, and
//! its files are parsed again only when the listing (names, sizes, times) changed.
use super::folder::Folder;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const DIR: &str = "memory";
const PROJECTS: &str = "projects";
const PENDING: &str = "pending";
const ARCHIVE: &str = "archive";
const PROJECT_FILE: &str = "project.json";
const USES_FILE: &str = "uses.json";
/// A file over this is left out with a reason: an entry is a note, and the listing cache holds
/// every entry of a folder in memory.
const MAX_FILE: u64 = 256 * 1024;
/// The files one entry may name.
pub const MAX_FILES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What the user stated or approved: it goes in front of every chat of the project.
    Rule,
    /// What went wrong and what fixed it: delivered when it matches what is happening.
    Lesson,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Rule => "rule",
            Kind::Lesson => "lesson",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "rule" => Some(Kind::Rule),
            "lesson" => Some(Kind::Lesson),
            _ => None,
        }
    }
}

/// One entry as its file holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The folder identity whose directory holds the file.
    pub folder: String,
    pub key: String,
    pub kind: Kind,
    /// One line: for a rule the rule, for a lesson the lesson itself.
    pub summary: String,
    /// Detail a person may read; never sent to a model.
    pub body: String,
    /// The error line a lesson was learned from, with what varies taken out.
    pub trigger: Option<String>,
    /// The first words of the command that failed.
    pub command: Option<String>,
    /// Folders the entry is about, relative to the project folder, `/` between names.
    pub paths: Vec<String>,
    /// Files the entry is about, relative to the project folder, `/` between names: reading or
    /// changing one delivers the entry.
    pub files: Vec<String>,
    /// `user` (typed in Settings), `chat` (the agent's `set_memory`) or `harness` (learned by the app).
    pub source: String,
    pub session_id: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// The last time the same thing was seen to hold again.
    pub confirmed_at: Option<String>,
    /// The archive file this entry took the place of, for Undo.
    pub replaces: Option<String>,
    /// When the user said in a chat that the entry did not help. Such a note is not listed up front
    /// and is delivered only when the user's message names it; a later save of the entry clears it.
    pub not_helpful_at: Option<String>,
    /// Frontmatter lines this version does not know, kept as they are.
    pub other: Vec<String>,
}

impl Entry {
    /// What a chat's record of the prompt keeps to notice a change: the kind and the line.
    pub fn hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.kind.name().as_bytes());
        hasher.update([0]);
        hasher.update(self.summary.as_bytes());
        hasher
            .finalize()
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// The entry's name across folders.
    pub fn id(&self) -> String {
        format!("p:{}:{}", self.folder, self.key.to_lowercase())
    }

    /// The newest of the times the entry was written or seen to hold.
    pub fn fresh_at(&self) -> &str {
        self.confirmed_at
            .as_deref()
            .max(self.updated_at.as_deref())
            .max(self.created_at.as_deref())
            .unwrap_or("")
    }

    pub fn view(&self) -> Value {
        json!({
            "folder": self.folder,
            "key": self.key,
            "type": self.kind.name(),
            "summary": self.summary,
            "body": self.body,
            "trigger": self.trigger,
            "command": self.command,
            "paths": self.paths,
            "files": self.files,
            "source": self.source,
            "sessionId": self.session_id,
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
            "confirmedAt": self.confirmed_at,
            "notHelpfulAt": self.not_helpful_at,
            // What a chat's recall row names, so Settings can take a mark of not helpful back.
            "hash": self.hash(),
        })
    }

    fn file_text(&self) -> String {
        let mut lines = vec![
            "---".to_owned(),
            format!("type: {}", self.kind.name()),
            format!("summary: {}", self.summary),
        ];
        let mut field = |name: &str, value: &Option<String>| {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                lines.push(format!("{name}: {value}"));
            }
        };
        field("trigger", &self.trigger);
        field("command", &self.command);
        if !self.paths.is_empty() {
            lines.push(format!("paths: {}", json!(self.paths)));
        }
        if !self.files.is_empty() {
            lines.push(format!("files: {}", json!(self.files)));
        }
        let mut field = |name: &str, value: &Option<String>| {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                lines.push(format!("{name}: {value}"));
            }
        };
        field("source", &Some(self.source.clone()));
        field("sessionId", &self.session_id);
        field("createdAt", &self.created_at);
        field("updatedAt", &self.updated_at);
        field("confirmedAt", &self.confirmed_at);
        field("replaces", &self.replaces);
        field("notHelpfulAt", &self.not_helpful_at);
        lines.extend(self.other.iter().cloned());
        lines.push("---".to_owned());
        let mut text = lines.join("\n");
        text.push('\n');
        if !self.body.is_empty() {
            text.push_str(&self.body);
            if !self.body.ends_with('\n') {
                text.push('\n');
            }
        }
        text
    }
}

/// One line of a value: what a file cannot hold on a frontmatter line is made a space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_paths(value: &str) -> Vec<String> {
    let listed = match serde_json::from_str::<Vec<String>>(value) {
        Ok(listed) => listed,
        Err(_) => value.split(',').map(str::to_owned).collect(),
    };
    listed
        .iter()
        .map(|path| path.trim().replace('\\', "/").trim_matches('/').to_owned())
        .filter(|path| !path.contains(".."))
        .collect::<Vec<_>>()
}

/// The files an entry names: relative, `/` between names, each once, at most [`MAX_FILES`].
fn parse_files(value: &str) -> Vec<String> {
    let mut files: Vec<String> = vec![];
    for file in parse_paths(value) {
        let absolute = file.starts_with('/') || file.get(1..2) == Some(":");
        if file.is_empty() || absolute || files.contains(&file) {
            continue;
        }
        files.push(file);
        if files.len() >= MAX_FILES {
            break;
        }
    }
    files
}

/// The paths confirmed for an identity. A record written before `confirmedPaths` existed takes the
/// `paths` it already holds, which is how an install from before the list keeps writing its own
/// memory; a list that is not a list confirms nothing.
fn confirmed_paths(document: &Value) -> Vec<String> {
    let listed = match document.get("confirmedPaths") {
        Some(listed) => listed,
        None => &document["paths"],
    };
    listed
        .as_array()
        .map(|paths| {
            paths
                .iter()
                .filter_map(|path| path.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Two spellings of one folder.
fn same_path(known: &str, path: &Path) -> bool {
    super::folder::normalized(Path::new(known)) == super::folder::normalized(path)
}

/// An entry from its file's text. A file without frontmatter is a rule whose first line is the rule,
/// so a note the user wrote by hand works.
fn parse(folder: &str, key: &str, text: &str) -> Result<Entry, String> {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let text = text.as_str();
    let mut entry = Entry {
        folder: folder.to_owned(),
        key: key.to_owned(),
        kind: Kind::Rule,
        summary: String::new(),
        body: String::new(),
        trigger: None,
        command: None,
        paths: vec![],
        files: vec![],
        source: "user".to_owned(),
        session_id: None,
        created_at: None,
        updated_at: None,
        confirmed_at: None,
        replaces: None,
        not_helpful_at: None,
        other: vec![],
    };
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) == Some("---") {
        let mut closed = false;
        let mut consumed = text.find('\n').map_or(text.len(), |at| at + 1);
        for line in lines.by_ref() {
            consumed += line.len() + 1;
            let line = line.trim_end();
            if line == "---" {
                closed = true;
                break;
            }
            let Some((name, value)) = line.split_once(':') else {
                if !line.trim().is_empty() {
                    entry.other.push(line.to_owned());
                }
                continue;
            };
            let value = value.trim();
            let text = || Some(value.to_owned()).filter(|value| !value.is_empty());
            match name.trim() {
                "type" => {
                    entry.kind = Kind::parse(value)
                        .ok_or_else(|| format!("its type is `{value}`, not rule or lesson"))?
                }
                "summary" => entry.summary = value.to_owned(),
                "trigger" => entry.trigger = text(),
                "command" => entry.command = text(),
                "paths" => entry.paths = parse_paths(value),
                "files" => entry.files = parse_files(value),
                "source" => entry.source = value.to_owned(),
                "sessionId" => entry.session_id = text(),
                "createdAt" => entry.created_at = text(),
                "updatedAt" => entry.updated_at = text(),
                "confirmedAt" => entry.confirmed_at = text(),
                "replaces" => entry.replaces = text(),
                "notHelpfulAt" => entry.not_helpful_at = text(),
                _ => entry.other.push(line.to_owned()),
            }
        }
        if !closed {
            return Err("its frontmatter is not closed with ---".into());
        }
        entry.body = text
            .get(consumed.min(text.len())..)
            .unwrap_or("")
            .trim()
            .to_owned();
    } else {
        entry.body = text.trim().to_owned();
    }
    if entry.summary.is_empty() {
        entry.summary = entry
            .body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("")
            .to_owned();
    }
    entry.summary = super::check_text(&entry.summary)
        .map_err(|_| "it has no summary line, or the line holds control characters".to_owned())?;
    Ok(entry)
}

/// A key names a file, so beside the shape every memory key has it may not start with a dot (those
/// are the temporary files) or be a Windows device name.
pub fn check_key(key: &str) -> Result<String, String> {
    let key = super::check_key(key)?;
    let stem = key.split('.').next().unwrap_or("").to_ascii_lowercase();
    let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if key.starts_with('.') || key.ends_with('.') || device {
        return Err(format!(
            "\"{key}\" cannot name a memory entry of a project: it may not start or end with a dot or be a device name."
        ));
    }
    Ok(key)
}

/// A folder identity is 32 hexadecimal digits; anything else never names a directory.
pub fn check_folder_id(id: &str) -> Result<&str, String> {
    if id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(id)
    } else {
        Err("This is not a project memory.".into())
    }
}

/// A file of a folder that gave no entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub reason: String,
}

type Signature = Vec<(String, u64, Option<SystemTime>)>;

struct Cached {
    signature: Signature,
    entries: Arc<Vec<Entry>>,
    problems: Arc<Vec<Problem>>,
}

/// What a save writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub key: String,
    pub kind: Kind,
    pub summary: String,
    pub body: String,
    pub trigger: Option<String>,
    pub command: Option<String>,
    pub paths: Vec<String>,
    pub files: Vec<String>,
    pub source: String,
    pub session_id: Option<String>,
}

/// What the entry must be for a save or a removal to go ahead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    Anything,
    Absent,
    /// The entry's [`Entry::hash`] as it was shown.
    Hash(String),
}

pub const STALE: &str = "Memory changed after this was shown, so nothing was saved. Call set_memory again if it is still right.";
pub const STALE_REMOVE: &str = "Memory changed after this was shown, so nothing was removed. Call delete_memory again if it is still right.";

pub struct Store {
    dir: PathBuf,
    cache: Mutex<HashMap<String, Cached>>,
}

fn held<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::settings::atomic_json::atomic_write_bytes(path, bytes, true)
        .map_err(|_| "Memory could not be saved.".to_owned())
}

impl Store {
    pub fn at(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(DIR),
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn folder_dir(&self, id: &str) -> PathBuf {
        self.dir.join(PROJECTS).join(id)
    }

    /// The identity's own record: the name and the paths it was seen at. A missing or unreadable file
    /// is `None`, which confirms nothing.
    fn project_document(&self, id: &str) -> Option<Value> {
        if check_folder_id(id).is_err() {
            return None;
        }
        std::fs::read(self.folder_dir(id).join(PROJECT_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(Value::is_object)
    }

    /// Whether this folder's own path may write the memory of the identity it writes without a card.
    /// A folder that names another project's remote, or a copy of one, has to be confirmed once by the
    /// user. An identity that no path has been confirmed for and that holds no entries is nobody's
    /// shared memory yet: the first folder that writes it is taken as its own. Once a path is
    /// confirmed, another path asks even after every entry was removed.
    pub fn is_confirmed(&self, folder: &Folder) -> bool {
        let confirmed = self
            .project_document(folder.write_id())
            .map(|document| confirmed_paths(&document))
            .unwrap_or_default();
        if confirmed.is_empty() {
            return self.load(folder.write_id()).0.is_empty();
        }
        confirmed.iter().any(|known| same_path(known, &folder.path))
    }

    /// Confirm this folder's path for the identity it writes, so its later saves and removals need no
    /// card. A record without a name takes the folder's, and the path joins the paths it was seen at;
    /// the rest of the record stays as it is.
    pub fn confirm_path(&self, folder: &Folder) {
        let id = folder.write_id();
        if check_folder_id(id).is_err() {
            return;
        }
        let mut document = self
            .project_document(id)
            .unwrap_or_else(|| json!({"schemaVersion":1}));
        let mut confirmed = confirmed_paths(&document);
        let known = confirmed.iter().any(|known| same_path(known, &folder.path));
        if !known {
            confirmed.push(folder.path.to_string_lossy().into_owned());
        }
        document["confirmedPaths"] = json!(confirmed);
        if !document["name"].is_string() && !folder.name.is_empty() {
            document["name"] = json!(folder.name);
        }
        let mut paths: Vec<Value> = document["paths"].as_array().cloned().unwrap_or_default();
        let seen = paths
            .iter()
            .filter_map(Value::as_str)
            .any(|known| same_path(known, &folder.path));
        if !seen {
            paths.push(json!(folder.path.to_string_lossy()));
        }
        document["paths"] = json!(paths);
        let file = self.folder_dir(id).join(PROJECT_FILE);
        if let Ok(bytes) = serde_json::to_vec_pretty(&document) {
            let _ = write_private(&file, &bytes);
        }
    }

    /// What a project-memory card must say when this folder's write identity belongs to another
    /// project: its recorded name and the paths confirmed for it, either of which may be unknown when
    /// its record cannot be read. `None` when this folder's path is confirmed, or the identity is
    /// nobody else's.
    pub fn shared_with(&self, folder: &Folder) -> Option<Value> {
        if folder.ids.len() < 2 || self.is_confirmed(folder) {
            return None;
        }
        let document = self.project_document(folder.write_id());
        let name = document
            .as_ref()
            .map_or(Value::Null, |document| document["name"].clone());
        let paths = document.as_ref().map(confirmed_paths).unwrap_or_default();
        Some(json!({"name": name, "paths": paths}))
    }

    /// The entries of one folder identity and the files that gave none. A folder that does not exist
    /// is empty.
    pub fn load(&self, id: &str) -> (Arc<Vec<Entry>>, Arc<Vec<Problem>>) {
        let nothing = || (Arc::new(vec![]), Arc::new(vec![]));
        if check_folder_id(id).is_err() {
            return nothing();
        }
        let dir = self.folder_dir(id);
        let Ok(listing) = std::fs::read_dir(&dir) else {
            held(&self.cache).remove(id);
            return nothing();
        };
        let mut signature: Signature = vec![];
        for item in listing.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            // Temporary files of a write in progress, and everything that is not an entry.
            if name.starts_with('.') || !name.ends_with(".md") {
                continue;
            }
            let Ok(metadata) = item.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            signature.push((name, metadata.len(), metadata.modified().ok()));
        }
        signature.sort();
        if let Some(cached) = held(&self.cache).get(id) {
            if cached.signature == signature {
                return (Arc::clone(&cached.entries), Arc::clone(&cached.problems));
            }
        }
        let mut entries = vec![];
        let mut problems = vec![];
        let mut seen = std::collections::HashSet::new();
        for (name, len, _) in &signature {
            let key = name.strip_suffix(".md").unwrap_or(name);
            let problem = |reason: String| Problem {
                file: name.clone(),
                reason,
            };
            if check_key(key).is_err() {
                problems.push(problem("its name is not a memory key".into()));
                continue;
            }
            if *len > MAX_FILE {
                problems.push(problem(format!("it is over {} KiB", MAX_FILE / 1024)));
                continue;
            }
            if !seen.insert(key.to_lowercase()) {
                problems.push(problem(
                    "another file has the same name in another case".into(),
                ));
                continue;
            }
            let parsed = std::fs::read_to_string(dir.join(name))
                .map_err(|_| "it could not be read as text".to_owned())
                .and_then(|text| parse(id, key, &text));
            match parsed {
                Ok(entry) => entries.push(entry),
                Err(reason) => problems.push(problem(reason)),
            }
        }
        let (entries, problems) = (Arc::new(entries), Arc::new(problems));
        held(&self.cache).insert(
            id.to_owned(),
            Cached {
                signature,
                entries: Arc::clone(&entries),
                problems: Arc::clone(&problems),
            },
        );
        (entries, problems)
    }

    pub(crate) fn find(&self, id: &str, key: &str) -> Option<Entry> {
        let key = key.to_lowercase();
        self.load(id)
            .0
            .iter()
            .find(|entry| entry.key.to_lowercase() == key)
            .cloned()
    }

    /// Keep the name and the paths a folder identity was seen at, for Settings. Best effort: memory
    /// works without it. Nothing is confirmed here: a path that writes another project's memory is
    /// confirmed by the user's answer to its card.
    pub fn note_folder(&self, folder: &Folder) {
        let file = self.folder_dir(folder.write_id()).join(PROJECT_FILE);
        let mut document = self
            .project_document(folder.write_id())
            .unwrap_or_else(|| json!({"schemaVersion":1}));
        let path = folder.path.to_string_lossy().into_owned();
        let mut paths: Vec<String> = document["paths"]
            .as_array()
            .map(|paths| {
                paths
                    .iter()
                    .filter_map(|path| path.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let known = paths.iter().any(|known| same_path(known, &folder.path));
        // A record written before the list existed takes over the paths it already holds: those are
        // the ones its user has been writing.
        let had_list = document.get("confirmedPaths").is_some();
        if !had_list {
            document["confirmedPaths"] = json!(paths);
        }
        if had_list
            && known
            && document["name"] == json!(folder.name)
            && document["ids"] == json!(folder.ids)
        {
            return;
        }
        if !known {
            paths.push(path);
        }
        document["name"] = json!(folder.name);
        document["paths"] = json!(paths);
        document["ids"] = json!(folder.ids);
        if let Ok(bytes) = serde_json::to_vec_pretty(&document) {
            let _ = write_private(&file, &bytes);
        }
    }

    fn archive_name(key: &str) -> String {
        format!("{key}.{}.md", crate::time::now_millis())
    }

    /// Move an entry's file into the archive; the name it has there.
    fn to_archive(&self, id: &str, key: &str) -> Result<String, String> {
        let dir = self.folder_dir(id);
        let archive = dir.join(ARCHIVE);
        std::fs::create_dir_all(&archive).map_err(|_| "Memory could not be saved.")?;
        let mut name = Self::archive_name(key);
        // Two moves within one millisecond keep both files.
        let mut attempt = 0;
        while archive.join(&name).exists() {
            attempt += 1;
            name = format!("{key}.{}-{attempt}.md", crate::time::now_millis());
        }
        std::fs::rename(dir.join(format!("{key}.md")), archive.join(&name))
            .map_err(|_| "Memory could not be saved.")?;
        Ok(name)
    }

    /// Write an entry into one folder identity. An entry of the same key is replaced: its file moves
    /// to the archive and the new one names it, so the save can be undone.
    pub fn save(&self, id: &str, draft: Draft, expected: &Expected) -> Result<Entry, String> {
        let key = check_key(&draft.key)?;
        let summary = super::check_text(&draft.summary)?;
        let id = check_folder_id(id)?.to_owned();
        let _guard = super::lock();
        let existing = self.find(&id, &key);
        match (expected, &existing) {
            (Expected::Anything, _) | (Expected::Absent, None) => {}
            (Expected::Hash(hash), Some(existing)) if *hash == existing.hash() => {}
            _ => return Err(STALE.into()),
        }
        let now = crate::time::iso_now();
        // The entry keeps the spelling of its key and the time it was first written.
        let key = existing
            .as_ref()
            .map_or(key, |existing| existing.key.clone());
        let replaces = match &existing {
            Some(existing) => Some(self.to_archive(&id, &existing.key)?),
            None => None,
        };
        let entry = Entry {
            folder: id.clone(),
            key: key.clone(),
            kind: draft.kind,
            summary,
            body: draft.body.trim().to_owned(),
            trigger: draft
                .trigger
                .as_deref()
                .map(one_line)
                .filter(|t| !t.is_empty()),
            command: draft
                .command
                .as_deref()
                .map(one_line)
                .filter(|t| !t.is_empty()),
            paths: draft
                .paths
                .iter()
                .flat_map(|path| parse_paths(&json!([path]).to_string()))
                .collect(),
            files: parse_files(&json!(draft.files).to_string()),
            source: one_line(&draft.source),
            session_id: draft.session_id.as_deref().map(one_line),
            created_at: existing
                .as_ref()
                .and_then(|existing| existing.created_at.clone())
                .or_else(|| Some(now.clone())),
            updated_at: Some(now.clone()),
            confirmed_at: Some(now),
            replaces,
            // A new save is the entry as it now is: whether it helps is asked again.
            not_helpful_at: None,
            other: existing
                .as_ref()
                .map(|existing| existing.other.clone())
                .unwrap_or_default(),
        };
        write_private(
            &self.folder_dir(&id).join(format!("{key}.md")),
            entry.file_text().as_bytes(),
        )?;
        // New words are a new note: how the old one did on reruns says nothing about them.
        let reworded = existing.is_some_and(|existing| existing.hash() != entry.hash());
        drop(_guard);
        if reworded {
            self.bump(std::iter::once((id.as_str(), key.as_str())), |row| {
                if let Some(row) = row.as_object_mut() {
                    row.remove("passed");
                    row.remove("failed");
                }
            });
        }
        Ok(entry)
    }

    /// A better wording for an entry, in place: nothing is archived and the time of the save stays,
    /// so the save can still be undone as it was shown.
    pub fn reword(
        &self,
        id: &str,
        key: &str,
        expected: &Expected,
        summary: &str,
    ) -> Result<(), String> {
        check_folder_id(id)?;
        let summary = super::check_text(summary)?;
        let _guard = super::lock();
        let mut entry = self.find(id, key).ok_or(STALE)?;
        match expected {
            Expected::Anything => {}
            Expected::Hash(hash) if *hash == entry.hash() => {}
            _ => return Err(STALE.into()),
        }
        entry.summary = summary;
        write_private(
            &self.folder_dir(id).join(format!("{}.md", entry.key)),
            entry.file_text().as_bytes(),
        )
    }

    /// The user says in a chat whether an entry helped. Only the mark changes, in place, and only
    /// while the entry is the one the chat showed (`hash`).
    pub fn set_helpful(
        &self,
        id: &str,
        key: &str,
        hash: &str,
        helpful: bool,
    ) -> Result<(), String> {
        check_folder_id(id)?;
        let _guard = super::lock();
        let mut entry = self
            .find(id, key)
            .filter(|entry| entry.hash() == hash)
            .ok_or("This entry changed since the chat showed it, so it was left as it is.")?;
        entry.not_helpful_at = (!helpful).then(crate::time::iso_now);
        write_private(
            &self.folder_dir(id).join(format!("{}.md", entry.key)),
            entry.file_text().as_bytes(),
        )
    }

    /// The same thing was seen to hold again: only the time changes, and nothing is archived.
    pub fn confirm(&self, id: &str, key: &str) -> Result<(), String> {
        check_folder_id(id)?;
        let _guard = super::lock();
        let mut entry = self.find(id, key).ok_or("Memory has no such entry.")?;
        entry.confirmed_at = Some(crate::time::iso_now());
        write_private(
            &self.folder_dir(id).join(format!("{}.md", entry.key)),
            entry.file_text().as_bytes(),
        )
    }

    /// Take an entry out of memory: its file moves to the archive.
    pub fn remove(&self, id: &str, key: &str, expected: &Expected) -> Result<Entry, String> {
        check_folder_id(id)?;
        let _guard = super::lock();
        let existing = self.find(id, key).ok_or(STALE_REMOVE)?;
        match expected {
            Expected::Anything => {}
            Expected::Hash(hash) if *hash == existing.hash() => {}
            _ => return Err(STALE_REMOVE.into()),
        }
        self.to_archive(id, &existing.key)?;
        Ok(existing)
    }

    /// Take back one save: the entry as that save wrote it goes to the archive, and the entry it
    /// replaced comes back. A later change of the entry is not undone.
    pub fn undo(&self, id: &str, key: &str, updated_at: &str) -> Result<(), String> {
        check_folder_id(id)?;
        let _guard = super::lock();
        let current = self
            .find(id, key)
            .filter(|entry| entry.updated_at.as_deref() == Some(updated_at))
            .ok_or("This entry changed since it was saved, so it was left as it is.")?;
        self.to_archive(id, &current.key)?;
        if let Some(previous) = current
            .replaces
            .as_deref()
            .filter(|name| !name.contains(['/', '\\']) && name.ends_with(".md"))
        {
            let dir = self.folder_dir(id);
            let from = dir.join(ARCHIVE).join(previous);
            if from.is_file() {
                std::fs::rename(from, dir.join(format!("{}.md", current.key)))
                    .map_err(|_| "The earlier entry could not be brought back.")?;
            }
        }
        Ok(())
    }

    /// How many files a folder's archive holds.
    pub fn archived(&self, id: &str) -> usize {
        std::fs::read_dir(self.folder_dir(id).join(ARCHIVE))
            .map(|listing| listing.flatten().count())
            .unwrap_or(0)
    }

    /// The user empties a folder's archive. This is the one place memory files are deleted.
    pub fn delete_archive(&self, id: &str) -> Result<(), String> {
        check_folder_id(id)?;
        let _guard = super::lock();
        let archive = self.folder_dir(id).join(ARCHIVE);
        if !archive.exists() {
            return Ok(());
        }
        // Only the directory this store made, never a link to somewhere else.
        let metadata =
            std::fs::symlink_metadata(&archive).map_err(|_| "The archive could not be read.")?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("The archive is not a folder of this app, so it was left alone.".into());
        }
        for item in std::fs::read_dir(&archive)
            .map_err(|_| "The archive could not be read.")?
            .flatten()
        {
            let is_file = item.file_type().is_ok_and(|kind| kind.is_file());
            if is_file && std::fs::remove_file(item.path()).is_err() {
                return Err("A file of the archive could not be deleted.".into());
            }
        }
        Ok(())
    }

    /// Every project identity that has a directory, for Settings: its id, name, paths, entries,
    /// unreadable files and archive size. Sorted by name.
    pub fn folders(&self) -> Vec<Value> {
        let Ok(listing) = std::fs::read_dir(self.dir.join(PROJECTS)) else {
            return vec![];
        };
        let uses_of = |id: &str| self.uses(id);
        let mut folders: Vec<Value> = listing
            .flatten()
            .filter_map(|item| {
                let id = item.file_name().to_string_lossy().into_owned();
                check_folder_id(&id).ok()?;
                item.file_type().ok().filter(|kind| kind.is_dir())?;
                let project = std::fs::read(item.path().join(PROJECT_FILE))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                    .unwrap_or(Value::Null);
                let (entries, problems) = self.load(&id);
                let archived = self.archived(&id);
                if entries.is_empty() && problems.is_empty() && archived == 0 {
                    return None;
                }
                let uses = uses_of(&id);
                let entries: Vec<Value> = entries
                    .iter()
                    .map(|entry| {
                        let mut view = entry.view();
                        view["uses"] = uses[entry.key.to_lowercase()].clone();
                        view
                    })
                    .collect();
                Some(json!({
                    "id": id,
                    "name": project["name"].as_str().unwrap_or(&id),
                    "paths": project["paths"].as_array().cloned().unwrap_or_default(),
                    "entries": entries,
                    "problems": problems.iter().map(|problem| json!({"file":problem.file,"reason":problem.reason})).collect::<Vec<_>>(),
                    "archived": archived,
                }))
            })
            .collect();
        folders.sort_by_key(|folder| {
            (
                folder["name"].as_str().unwrap_or("").to_lowercase(),
                folder["id"].as_str().unwrap_or("").to_owned(),
            )
        });
        folders
    }

    fn uses(&self, id: &str) -> Value {
        std::fs::read(self.folder_dir(id).join(USES_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(|document| document["uses"].clone())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}))
    }

    /// Count a delivery of these entries. Lossy by design: a failed write loses a count and nothing
    /// else, and two processes may lose one to each other.
    pub fn count_uses(&self, entries: &[(String, String)]) {
        let now = crate::time::iso_now();
        self.bump(
            entries.iter().map(|(id, key)| (id.as_str(), key.as_str())),
            |row| {
                row["count"] = json!(row["count"].as_u64().unwrap_or(0) + 1);
                row["lastAt"] = json!(now);
            },
        );
    }

    /// Count that a chat's prompt prefix listed these entries. `lastAt` stays: a listing is not a
    /// delivery, and an entry kept listed by its own listing would never become dormant.
    pub fn count_listed(&self, entries: &[(String, String)]) {
        let now = crate::time::iso_now();
        self.bump(
            entries.iter().map(|(id, key)| (id.as_str(), key.as_str())),
            |row| {
                row["listed"] = json!(row["listed"].as_u64().unwrap_or(0) + 1);
                row["listedAt"] = json!(now);
            },
        );
    }

    /// Count how the command a note was delivered for went when it ran again: `(id, key, passed)`.
    pub fn count_outcomes(&self, outcomes: &[(String, String, bool)]) {
        for passed in [true, false] {
            let field = if passed { "passed" } else { "failed" };
            self.bump(
                outcomes
                    .iter()
                    .filter(|(.., outcome)| *outcome == passed)
                    .map(|(id, key, _)| (id.as_str(), key.as_str())),
                |row| row[field] = json!(row[field].as_u64().unwrap_or(0) + 1),
            );
        }
    }

    /// Change the rows of `uses.json` of these entries in place, so each counter keeps the others.
    fn bump<'a>(
        &self,
        entries: impl Iterator<Item = (&'a str, &'a str)>,
        change: impl Fn(&mut Value),
    ) {
        let mut by_folder: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, key) in entries {
            by_folder.entry(id).or_default().push(key);
        }
        if by_folder.is_empty() {
            return;
        }
        let _guard = super::lock();
        for (id, keys) in by_folder {
            if check_folder_id(id).is_err() || !self.folder_dir(id).is_dir() {
                continue;
            }
            let mut uses = self.uses(id);
            if !uses.is_object() {
                uses = json!({});
            }
            for key in keys {
                let row = &mut uses[key.to_lowercase()];
                if !row.is_object() {
                    *row = json!({});
                }
                change(row);
            }
            if let Ok(bytes) = serde_json::to_vec(&json!({"schemaVersion":1,"uses":uses})) {
                let _ = write_private(&self.folder_dir(id).join(USES_FILE), &bytes);
            }
        }
    }

    /// How the reruns of the commands each entry of a folder was delivered for went, by lower-case
    /// key: `(passed, failed)`.
    pub fn outcomes(&self, id: &str) -> HashMap<String, (u64, u64)> {
        self.uses(id)
            .as_object()
            .map(|uses| {
                uses.iter()
                    .map(|(key, row)| {
                        let count = |field: &str| row[field].as_u64().unwrap_or(0);
                        (key.clone(), (count("passed"), count("failed")))
                    })
                    .filter(|(_, (passed, failed))| passed + failed > 0)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// When each entry of a folder was last delivered, by lower-case key.
    pub fn last_used(&self, id: &str) -> HashMap<String, String> {
        self.uses(id)
            .as_object()
            .map(|uses| {
                uses.iter()
                    .filter_map(|(key, value)| {
                        Some((key.clone(), value["lastAt"].as_str()?.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A save that needs the user's answer while nobody is there to give it.
    pub fn add_pending(&self, mut pending: Value) -> Result<Value, String> {
        let id = uuid::Uuid::new_v4().to_string();
        pending["schemaVersion"] = json!(1);
        pending["id"] = json!(id);
        pending["createdAt"] = json!(crate::time::iso_now());
        let bytes =
            serde_json::to_vec_pretty(&pending).map_err(|_| "Memory could not be saved.")?;
        write_private(&self.dir.join(PENDING).join(format!("{id}.json")), &bytes)?;
        Ok(pending)
    }

    pub fn pending(&self) -> Vec<Value> {
        let Ok(listing) = std::fs::read_dir(self.dir.join(PENDING)) else {
            return vec![];
        };
        let mut waiting: Vec<Value> = listing
            .flatten()
            .filter(|item| {
                let name = item.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && name.ends_with(".json")
            })
            .filter_map(|item| {
                let metadata = item.metadata().ok()?;
                (metadata.is_file() && metadata.len() <= MAX_FILE).then_some(())?;
                let value =
                    serde_json::from_slice::<Value>(&std::fs::read(item.path()).ok()?).ok()?;
                // The file is named by its id; one that says otherwise is not ours.
                let name = item.file_name().to_string_lossy().into_owned();
                (value["schemaVersion"] == 1
                    && Some(value["id"].as_str()?) == name.strip_suffix(".json"))
                .then_some(value)
            })
            .collect();
        waiting.sort_by_key(|pending| pending["createdAt"].as_str().unwrap_or("").to_owned());
        waiting
    }

    /// Take one waiting save out of the list; what it held.
    pub fn take_pending(&self, id: &str) -> Result<Value, String> {
        if uuid::Uuid::parse_str(id).is_err() {
            return Err("This save is no longer waiting.".into());
        }
        let found = self
            .pending()
            .into_iter()
            .find(|pending| pending["id"] == id)
            .ok_or("This save is no longer waiting.")?;
        std::fs::remove_file(self.dir.join(PENDING).join(format!("{id}.json")))
            .map_err(|_| "The waiting save could not be removed.")?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, digit: char) -> Folder {
        Folder {
            ids: vec![digit.to_string().repeat(32)],
            name: name.to_owned(),
            path: PathBuf::from(format!("/work/{name}")),
        }
    }

    fn draft(key: &str, kind: Kind, summary: &str) -> Draft {
        Draft {
            key: key.to_owned(),
            kind,
            summary: summary.to_owned(),
            body: String::new(),
            trigger: None,
            command: None,
            paths: vec![],
            files: vec![],
            source: "chat".to_owned(),
            session_id: Some("s1".to_owned()),
        }
    }

    #[test]
    fn an_entry_survives_its_file_with_every_field_and_unknown_lines() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let project = folder("acme-j", 'a');
        let mut lesson = draft(
            "lesson-cargo-1",
            Kind::Lesson,
            "Run the tests with --no-fail-fast.",
        );
        lesson.trigger = Some("error: test failed, to rerun pass `--lib`".into());
        lesson.command = Some("cargo test".into());
        lesson.paths = vec!["desktop\\crates/".into(), "../outside".into()];
        lesson.body = "Seen twice.\nSecond line.".into();
        let saved = store
            .save(project.write_id(), lesson, &Expected::Absent)
            .unwrap();
        assert_eq!(
            saved.paths,
            vec!["desktop/crates"],
            "a path never leaves the folder"
        );
        let file = home
            .path()
            .join("memory/projects")
            .join("a".repeat(32))
            .join("lesson-cargo-1.md");
        let mut text = std::fs::read_to_string(&file).unwrap();
        text = text.replacen("---\n", "---\nfuture: kept as it is\n", 1);
        std::fs::write(&file, text).unwrap();
        let (entries, problems) = store.load(project.write_id());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(entries.len(), 1);
        let read = &entries[0];
        assert_eq!(read.kind, Kind::Lesson);
        assert_eq!(read.summary, "Run the tests with --no-fail-fast.");
        assert_eq!(
            read.trigger.as_deref(),
            Some("error: test failed, to rerun pass `--lib`")
        );
        assert_eq!(read.command.as_deref(), Some("cargo test"));
        assert_eq!(read.body, "Seen twice.\nSecond line.");
        assert_eq!(read.other, vec!["future: kept as it is"]);
        // A save of the same key keeps the unknown line.
        let again = store
            .save(
                project.write_id(),
                draft("LESSON-cargo-1", Kind::Lesson, "Newer."),
                &Expected::Hash(read.hash()),
            )
            .unwrap();
        assert_eq!(
            again.key, "lesson-cargo-1",
            "the entry keeps the spelling of its key"
        );
        assert_eq!(again.other, vec!["future: kept as it is"]);
        assert_eq!(again.created_at, read.created_at);
    }

    #[test]
    fn one_broken_file_leaves_out_one_entry() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let project = folder("acme-j", 'b');
        store
            .save(
                project.write_id(),
                draft("good", Kind::Rule, "Use tabs."),
                &Expected::Absent,
            )
            .unwrap();
        let dir = home.path().join("memory/projects").join("b".repeat(32));
        std::fs::write(dir.join("bad.md"), "---\ntype: wish\nsummary: x\n---\n").unwrap();
        std::fs::write(dir.join("open.md"), "---\nsummary: never closed\n").unwrap();
        std::fs::write(
            dir.join("by-hand.md"),
            "Always answer in Turkish.\n\nBecause the team reads it.\n",
        )
        .unwrap();
        std::fs::write(dir.join(".good.md.tmp-1-2"), "half a write").unwrap();
        std::fs::write(dir.join("notes.txt"), "not an entry").unwrap();
        let (entries, problems) = store.load(project.write_id());
        let keys: Vec<_> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys, vec!["by-hand", "good"]);
        assert_eq!(entries[0].summary, "Always answer in Turkish.");
        assert_eq!(entries[0].kind, Kind::Rule);
        let files: Vec<_> = problems
            .iter()
            .map(|problem| problem.file.as_str())
            .collect();
        assert_eq!(files, vec!["bad.md", "open.md"]);
    }

    #[test]
    fn the_listing_is_parsed_again_only_when_it_changes() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let project = folder("acme-j", 'c');
        store
            .save(
                project.write_id(),
                draft("one", Kind::Rule, "First."),
                &Expected::Absent,
            )
            .unwrap();
        let (first, _) = store.load(project.write_id());
        let (second, _) = store.load(project.write_id());
        assert!(
            Arc::ptr_eq(&first, &second),
            "an unchanged folder is not read again"
        );
        store
            .save(
                project.write_id(),
                draft("two", Kind::Rule, "Second."),
                &Expected::Absent,
            )
            .unwrap();
        let (third, _) = store.load(project.write_id());
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(third.len(), 2);
    }

    #[test]
    fn a_save_checks_what_was_shown_and_can_be_undone() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let project = folder("acme-j", 'd');
        let first = store
            .save(
                project.write_id(),
                draft("style", Kind::Rule, "Tabs."),
                &Expected::Absent,
            )
            .unwrap();
        assert_eq!(
            store.save(
                project.write_id(),
                draft("style", Kind::Rule, "Spaces."),
                &Expected::Absent
            ),
            Err(STALE.to_owned())
        );
        assert_eq!(
            store.save(
                project.write_id(),
                draft("style", Kind::Rule, "Spaces."),
                &Expected::Hash("0".into())
            ),
            Err(STALE.to_owned())
        );
        let second = store
            .save(
                project.write_id(),
                draft("style", Kind::Rule, "Spaces."),
                &Expected::Hash(first.hash()),
            )
            .unwrap();
        assert_eq!(store.archived(project.write_id()), 1);
        // Undo of a save something else changed since does nothing.
        assert!(store
            .undo(project.write_id(), "style", "1999-01-01T00:00:00.000Z")
            .is_err());
        store
            .undo(
                project.write_id(),
                "style",
                second.updated_at.as_deref().unwrap(),
            )
            .unwrap();
        let (entries, _) = store.load(project.write_id());
        assert_eq!(entries[0].summary, "Tabs.", "the entry it replaced is back");
        // Undo of a first save takes the entry out; nothing is deleted.
        store
            .undo(
                project.write_id(),
                "style",
                first.updated_at.as_deref().unwrap(),
            )
            .unwrap();
        assert!(store.load(project.write_id()).0.is_empty());
        assert_eq!(store.archived(project.write_id()), 2);
        store.delete_archive(project.write_id()).unwrap();
        assert_eq!(store.archived(project.write_id()), 0);
    }

    #[test]
    fn a_key_or_an_identity_that_could_leave_the_folder_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let project = folder("acme-j", 'e');
        for key in [".hidden", "con", "COM1.txt", "a/b", "..", "trailing."] {
            assert!(
                store
                    .save(
                        project.write_id(),
                        draft(key, Kind::Rule, "x"),
                        &Expected::Anything
                    )
                    .is_err(),
                "{key}"
            );
        }
        for id in ["..", "abc", &"A".repeat(32), &"g".repeat(32)] {
            assert!(check_folder_id(id).is_err(), "{id}");
            assert!(store.load(id).0.is_empty());
        }
        assert!(store.remove("../..", "x", &Expected::Anything).is_err());
    }

    #[test]
    fn settings_lists_folders_with_names_paths_and_uses() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let (j, w) = (folder("acme-j", 'f'), folder("Acme-w", '1'));
        store
            .save(
                j.write_id(),
                draft("style", Kind::Rule, "Tabs."),
                &Expected::Absent,
            )
            .unwrap();
        store
            .save(
                w.write_id(),
                draft("style", Kind::Rule, "Spaces."),
                &Expected::Absent,
            )
            .unwrap();
        store.note_folder(&j);
        store.note_folder(&w);
        store.count_uses(&[(j.write_id().to_owned(), "Style".to_owned())]);
        store.count_uses(&[(j.write_id().to_owned(), "style".to_owned())]);
        let folders = store.folders();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0]["name"], "acme-j");
        assert_eq!(folders[0]["paths"], json!(["/work/acme-j"]));
        assert_eq!(folders[0]["entries"][0]["uses"]["count"], 2);
        assert_eq!(folders[1]["entries"][0]["summary"], "Spaces.");
        assert!(store.last_used(j.write_id()).contains_key("style"));
    }

    #[test]
    fn a_waiting_save_is_listed_once_and_taken_once() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let waiting = store
            .add_pending(
                json!({"tool":"set_memory","scope":"global","key":"tone","text":"Be brief."}),
            )
            .unwrap();
        let id = waiting["id"].as_str().unwrap();
        std::fs::write(
            home.path().join("memory/pending/other.json"),
            "{\"schemaVersion\":1,\"id\":\"x\"}",
        )
        .unwrap();
        assert_eq!(store.pending().len(), 1);
        assert_eq!(store.take_pending(id).unwrap()["key"], "tone");
        assert!(store.take_pending(id).is_err());
        assert!(store.take_pending("../x").is_err());
    }

    #[test]
    fn the_counters_keep_each_other_and_a_mark_of_not_helpful_survives_until_the_next_save() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::at(home.path());
        let j = folder("acme-j", 'c');
        let id = j.write_id().to_owned();
        let saved = store
            .save(
                &id,
                draft("gradle", Kind::Lesson, "Run gradle with --offline."),
                &Expected::Absent,
            )
            .unwrap();
        let entry = [(id.clone(), "Gradle".to_owned())];
        store.count_uses(&entry);
        store.count_listed(&entry);
        store.count_listed(&entry);
        store.count_outcomes(&[
            (id.clone(), "gradle".to_owned(), false),
            (id.clone(), "gradle".to_owned(), true),
            (id.clone(), "gradle".to_owned(), false),
        ]);
        store.count_uses(&entry);
        let uses = &store.folders()[0]["entries"][0]["uses"];
        assert_eq!(uses["count"], 2, "{uses}");
        assert_eq!(uses["listed"], 2, "{uses}");
        assert!(uses["listedAt"].is_string() && uses["lastAt"].is_string());
        assert_eq!(
            (uses["passed"].clone(), uses["failed"].clone()),
            (json!(1), json!(2))
        );
        assert_eq!(store.outcomes(&id)["gradle"], (1, 2));

        // Not helpful: only with the hash the chat showed, kept through a reading of the file, and
        // taken back by Helpful or by the next save.
        assert!(store.set_helpful(&id, "gradle", "0000", false).is_err());
        store
            .set_helpful(&id, "gradle", &saved.hash(), false)
            .unwrap();
        let marked = store.find(&id, "gradle").unwrap();
        assert!(marked.not_helpful_at.is_some());
        assert_eq!(marked.hash(), saved.hash());
        assert!(marked.view()["notHelpfulAt"].is_string());
        store
            .set_helpful(&id, "gradle", &saved.hash(), true)
            .unwrap();
        assert!(store.find(&id, "gradle").unwrap().not_helpful_at.is_none());
        store
            .set_helpful(&id, "gradle", &saved.hash(), false)
            .unwrap();
        store
            .save(
                &id,
                draft("gradle", Kind::Lesson, "Run gradle offline."),
                &Expected::Anything,
            )
            .unwrap();
        assert!(store.find(&id, "gradle").unwrap().not_helpful_at.is_none());
        // New words start the reruns again; the deliveries and listings are still counted.
        let uses = &store.folders()[0]["entries"][0]["uses"];
        assert!(
            uses.get("passed").is_none() && uses.get("failed").is_none(),
            "{uses}"
        );
        assert_eq!(
            (uses["count"].clone(), uses["listed"].clone()),
            (json!(2), json!(2))
        );
        assert!(!store.outcomes(&id).contains_key("gradle"));
    }
}
