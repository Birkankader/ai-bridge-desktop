//! The changelog of a project, written one development at a time.
//!
//! While a project is followed, each development that lands on its branch gets an entry written by
//! the model soon after, not all of them at the release (`handlers/changelog.rs` holds the watcher
//! and the requests). When a release commit appears, its entries wait for the user, who marks each
//! as sent or left out, corrects the text, and sends the page to Confluence. Nothing leaves for
//! Confluence before that click.
//!
//! `~/.ai-bridge/changelog/<repository id>.json` holds one repository's changelog. The id is the
//! first 32 hex digits of a SHA-256 of the path of its common Git folder (lower case on Windows), so
//! a subfolder and a work tree of it are the same project.
//!
//! ```json
//! { "schemaVersion": 1, "folder": "D:/code/app", "following": true, "branch": "main",
//!   "language": "Turkish", "releasePattern": "chore: version {version}",
//!   "parent": { "id": "98765", "title": "Release notes", "space": "DOC", "url": "…" },
//!   "seenRelease": "<commit>",
//!   "entries": { "<commit>": { "kind": "feature", "text": "…", "suggest": "send", "reason": "…",
//!                              "mark": "send", "issues": ["PRJ-1"], "identity": "…", "writtenAt": "…" } },
//!   "sent": { "1.4.0": { "pageId": "…", "title": "…", "url": "…", "sentAt": "…", "entries": 7 } } }
//! ```
//!
//! `mark` is the user's word (`send` or `skip`, absent while undecided), `suggest` the model's.
//! `issues` is there once the user changed which issues the entry names. `identity` finds an entry
//! again when a rebase gave its commit another id. A missing file means the project is not followed.
//! A file that cannot be read is never rewritten: it fails with the reason until the user moves it
//! away. Written atomically, mode 0600 on Unix, never read from a project.

pub mod history;
pub mod page;

use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use history::Commit;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// The folder under `~/.ai-bridge` that holds the changelogs.
pub const DIR: &str = "changelog";
/// The longest text of an entry, in characters.
pub const MAX_TEXT: usize = 2000;
/// The most entries one project keeps, the oldest written leaving first.
const MAX_ENTRIES: usize = 3000;
const SCHEMA: u64 = 1;

/// One process writes a file at a time; the read, the change and the write happen under it.
static WRITE: Mutex<()> = Mutex::new(());

/// An entry the model could not write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub error: String,
    pub times: u32,
}

/// What is known only while the app runs. Keys are the repository id and a commit.
#[derive(Default)]
pub struct Live {
    pub writing: Option<(String, String)>,
    pub failed: HashMap<(String, String), Failure>,
    /// Developments the user asked an entry for: of an older release, or once more after a failure.
    pub asked: HashSet<(String, String)>,
    /// The project whose last look left nothing to write, and what it looked at then.
    pub settled: HashMap<String, String>,
    /// Until when a project's writing waits after a failure.
    pub rest: HashMap<String, Instant>,
    /// The projects whose page is being written to Confluence.
    pub sending: HashSet<String>,
}

pub struct Changelogs {
    root: PathBuf,
    live: Mutex<Live>,
    wake: tokio::sync::Notify,
}

/// The id of a repository by the path of its common Git folder.
pub fn repository_id(common_dir: &Path) -> String {
    let canonical = std::fs::canonicalize(common_dir).unwrap_or_else(|_| common_dir.to_path_buf());
    let canonical = canonical.to_string_lossy();
    #[cfg(windows)]
    let key = canonical.to_lowercase();
    #[cfg(not(windows))]
    let key = canonical.into_owned();
    format!("{:x}", Sha256::digest(key.as_bytes()))[..32].to_owned()
}

/// What stays of a commit when a rebase or an amended message's neighbour gives it another id.
pub fn identity(commit: &Commit) -> String {
    let key = format!(
        "{}\u{1f}{}\u{1f}{}",
        commit.date, commit.email, commit.subject
    );
    format!("{:x}", Sha256::digest(key.as_bytes()))[..16].to_owned()
}

/// The entry of a commit: its own, or the one of the same commit before a rebase.
pub fn entry_of<'a>(document: &'a Value, commit: &Commit) -> Option<&'a Value> {
    let entries = document["entries"].as_object()?;
    entries.get(&commit.id).or_else(|| {
        let identity = identity(commit);
        entries.values().find(|entry| entry["identity"] == identity)
    })
}

/// Whether an entry has words of its own to send.
pub fn has_text(entry: &Value) -> bool {
    entry["text"]
        .as_str()
        .is_some_and(|text| !text.trim().is_empty())
}

impl Changelogs {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir())
    }

    pub fn at(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(DIR),
            live: Mutex::new(Live::default()),
            wake: tokio::sync::Notify::new(),
        }
    }

    pub fn live(&self) -> std::sync::MutexGuard<'_, Live> {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Look at the followed projects now, not at the next round.
    pub fn look_now(&self) {
        self.wake.notify_one();
    }

    pub async fn asked_to_look(&self) {
        self.wake.notified().await;
    }

    fn file(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.json"))
    }

    /// One project's changelog; `None` when it has none.
    pub fn read(&self, id: &str) -> Result<Option<Value>, String> {
        read(&self.file(id))
    }

    /// Every project that has a changelog, by id. One that cannot be read is left out here; opening
    /// it says why.
    pub fn all(&self) -> Vec<(String, Value)> {
        let mut found: Vec<(String, Value)> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                (path.extension()? == "json").then_some(())?;
                let id = path.file_stem()?.to_str()?.to_owned();
                Some((id, read(&path).ok()??))
            })
            .collect();
        found.sort_by(|a, b| a.1["folder"].as_str().cmp(&b.1["folder"].as_str()));
        found
    }

    /// Change one project's changelog. A project without one starts from an empty document.
    pub fn change<T>(
        &self,
        id: &str,
        apply: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = WRITE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = self.file(id);
        let mut document = match read(&path)? {
            Some(Value::Object(document)) => document,
            _ => Map::new(),
        };
        let answer = apply(&mut document)?;
        document.insert("schemaVersion".into(), json!(SCHEMA));
        if let Some(entries) = document.get_mut("entries").and_then(Value::as_object_mut) {
            prune(entries);
        }
        let bytes = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
        atomic_write_bytes(&path, &bytes, true)
            .map_err(|error| format!("The changelog could not be saved: {error}"))?;
        Ok(answer)
    }

    /// Change the entry of one commit, made when it has none. An entry kept from before a rebase
    /// moves to the commit's new id.
    pub fn change_entry(
        &self,
        id: &str,
        commit: &Commit,
        apply: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.change(id, |document| {
            let entries = object(document, "entries");
            let identity = identity(commit);
            if !entries.contains_key(&commit.id) {
                let before = entries
                    .iter()
                    .find(|(_, entry)| entry["identity"] == identity)
                    .map(|(id, _)| id.clone());
                let moved = before.and_then(|before| entries.remove(&before));
                entries.insert(commit.id.clone(), moved.unwrap_or_else(|| json!({})));
            }
            let entry = object(entries, &commit.id);
            entry.insert("identity".into(), json!(identity));
            apply(entry)
        })
    }
}

/// The object under `key`, put there when it is missing or something else.
pub fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = parent.entry(key).or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut().expect("an object was just put there")
}

fn prune(entries: &mut Map<String, Value>) {
    if entries.len() <= MAX_ENTRIES {
        return;
    }
    let mut ages: Vec<(String, String)> = entries
        .iter()
        .map(|(id, entry)| {
            let at = entry["writtenAt"].as_str().unwrap_or_default();
            (at.to_owned(), id.clone())
        })
        .collect();
    ages.sort();
    for (_, id) in &ages[..entries.len() - MAX_ENTRIES] {
        entries.remove(id);
    }
}

fn read(path: &Path) -> Result<Option<Value>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(path, &error.to_string())),
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) if value.is_object() => Ok(Some(value)),
        Ok(_) => Err(unreadable(path, "it is not an object")),
        Err(error) => Err(unreadable(path, &error.to_string())),
    }
}

fn unreadable(path: &Path, why: &str) -> String {
    format!(
        "The changelog file {} cannot be read: {why}. It is left as it is; move it away to start again.",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, subject: &str) -> Commit {
        Commit {
            id: id.into(),
            subject: subject.into(),
            date: "2026-12-28T10:00:00+03:00".into(),
            ..Commit::default()
        }
    }

    #[test]
    fn an_entry_survives_a_rebase_with_the_users_word_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let changelogs = Changelogs::at(dir.path());
        assert_eq!(changelogs.read("p").unwrap(), None);
        let before = commit("aaa", "feat: x");
        changelogs
            .change_entry("p", &before, |entry| {
                entry.insert("text".into(), json!("X geldi"));
                entry.insert("mark".into(), json!("skip"));
                Ok(())
            })
            .unwrap();
        let after = commit("bbb", "feat: x");
        let document = changelogs.read("p").unwrap().unwrap();
        assert_eq!(entry_of(&document, &after).unwrap()["mark"], "skip");
        assert!(entry_of(&document, &commit("ccc", "feat: y")).is_none());
        changelogs
            .change_entry("p", &after, |entry| {
                entry.insert("mark".into(), json!("send"));
                Ok(())
            })
            .unwrap();
        let document = changelogs.read("p").unwrap().unwrap();
        let entries = document["entries"].as_object().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries["bbb"]["text"], "X geldi");
        assert_eq!(changelogs.all().len(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let changelogs = Changelogs::at(dir.path());
        std::fs::create_dir_all(dir.path().join(DIR)).unwrap();
        let path = dir.path().join(DIR).join("p.json");
        std::fs::write(&path, "{ cut").unwrap();
        assert!(changelogs.read("p").is_err());
        assert!(changelogs.change("p", |_| Ok(())).is_err());
        assert!(changelogs.all().is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ cut");
    }
}
