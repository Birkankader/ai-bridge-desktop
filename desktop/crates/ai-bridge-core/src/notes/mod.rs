//! The user's notes, one list per project folder: what the user kept from a chat with **Add to
//! notes**, wrote by hand in the Notes tab, or the built-in agent saved with `add_note`.
//!
//! `~/.ai-bridge/notes/<folder id>.json` holds one folder's notes (`schemaVersion` 1, `folder`: the
//! folder's path as it was first seen, `notes`: oldest first). The folder id is the first 32 hex
//! digits of a SHA-256 of the folder's canonical path (lower case on Windows), so two spellings of
//! one folder share a list. A note is `{ id, text, createdAt, updatedAt, source }`, where `source`
//! says where it came from: `{ kind: "chat" | "canvas" | "user" | "agent", sessionId?, title? }`.
//!
//! A file that cannot be read is never rewritten: listing it fails with the reason and every change
//! is refused until the user moves the file away, so a damaged list is never replaced by an empty
//! one. Written atomically, mode 0600 on Unix. Never read from a project and never written to
//! `~/.claude`.
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The folder under `~/.ai-bridge` that holds the lists.
pub const DIR: &str = "notes";
/// The longest note, in bytes.
pub const MAX_TEXT: usize = 32 * 1024;
/// The most notes one folder keeps.
pub const MAX_NOTES: usize = 1000;
const SCHEMA: u64 = 1;
const SOURCES: [&str; 4] = ["chat", "canvas", "user", "agent"];

/// One process writes a list at a time; the read, the change and the write happen under it.
static WRITE: Mutex<()> = Mutex::new(());

/// The notes under one data directory.
#[derive(Clone, Debug)]
pub struct Notes {
    root: PathBuf,
}

/// Where a note came from, as the caller says it.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub kind: String,
    pub session_id: Option<String>,
    pub title: Option<String>,
}

impl Source {
    /// The `source` member of a request: an unknown or missing kind is the user's own note.
    pub fn from_value(value: Option<&Value>) -> Self {
        let text = |key: &str| {
            value
                .and_then(|value| value.get(key))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| text.chars().take(200).collect::<String>())
        };
        let kind = text("kind")
            .filter(|kind| SOURCES.contains(&kind.as_str()))
            .unwrap_or_else(|| "user".into());
        Self {
            kind,
            session_id: text("sessionId"),
            title: text("title"),
        }
    }

    fn to_value(&self) -> Value {
        let mut source = Map::new();
        source.insert("kind".into(), json!(self.kind));
        if let Some(session) = &self.session_id {
            source.insert("sessionId".into(), json!(session));
        }
        if let Some(title) = &self.title {
            source.insert("title".into(), json!(title));
        }
        Value::Object(source)
    }
}

impl Notes {
    pub fn at(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(DIR),
        }
    }

    /// The list file of `folder`, and the folder's path as it is kept in the file.
    fn file(&self, folder: &str) -> Result<(PathBuf, String), String> {
        let folder = folder.trim();
        if folder.is_empty() {
            return Err("Notes need a folder.".into());
        }
        let canonical = std::fs::canonicalize(folder)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| folder.to_owned());
        #[cfg(windows)]
        let key = canonical.to_lowercase();
        #[cfg(not(windows))]
        let key = canonical.clone();
        let digest = format!("{:x}", Sha256::digest(key.as_bytes()));
        Ok((self.root.join(format!("{}.json", &digest[..32])), canonical))
    }

    /// The notes of `folder`, oldest first. A folder with no file has none.
    pub fn list(&self, folder: &str) -> Result<Vec<Value>, String> {
        let (path, _) = self.file(folder)?;
        read(&path)
    }

    /// Add a note to `folder`'s list and answer it.
    pub fn add(&self, folder: &str, text: &str, source: &Source) -> Result<Value, String> {
        let text = checked_text(text)?;
        self.change(folder, |notes| {
            if notes.len() >= MAX_NOTES {
                return Err(format!(
                    "A folder keeps at most {MAX_NOTES} notes. Delete some in the Notes tab first."
                ));
            }
            let now = crate::time::iso_now();
            let note = json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "text": text,
                "createdAt": now,
                "updatedAt": now,
                "source": source.to_value(),
            });
            notes.push(note.clone());
            Ok(note)
        })
    }

    /// Replace the text of one note and answer it.
    pub fn update(&self, folder: &str, id: &str, text: &str) -> Result<Value, String> {
        let text = checked_text(text)?;
        self.change(folder, |notes| {
            let note = notes
                .iter_mut()
                .find(|note| note["id"] == id)
                .ok_or("That note no longer exists.")?;
            note["text"] = json!(text);
            note["updatedAt"] = json!(crate::time::iso_now());
            Ok(note.clone())
        })
    }

    /// Remove one note. Removing one that is already gone is not an error.
    pub fn delete(&self, folder: &str, id: &str) -> Result<(), String> {
        self.change(folder, |notes| {
            notes.retain(|note| note["id"] != id);
            Ok(())
        })
    }

    fn change<T>(
        &self,
        folder: &str,
        apply: impl FnOnce(&mut Vec<Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        let (path, canonical) = self.file(folder)?;
        let _guard = WRITE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut notes = read(&path)?;
        let answer = apply(&mut notes)?;
        let document = json!({ "schemaVersion": SCHEMA, "folder": canonical, "notes": notes });
        let bytes = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
        atomic_write_bytes(&path, &bytes, true)
            .map_err(|error| format!("The notes could not be saved: {error}"))?;
        Ok(answer)
    }
}

fn checked_text(text: &str) -> Result<String, String> {
    let text = text.trim_end();
    if text.trim().is_empty() {
        return Err("A note needs some text.".into());
    }
    if text.len() > MAX_TEXT {
        return Err(format!(
            "A note may have at most {MAX_TEXT} bytes; this one has {}.",
            text.len()
        ));
    }
    Ok(text.to_owned())
}

fn read(path: &Path) -> Result<Vec<Value>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("The notes could not be read: {error}")),
    };
    let document: Value = serde_json::from_slice(&bytes).map_err(|_| {
        format!(
            "The notes file {} is not valid. It is left as it is; move it away to start a new list.",
            path.display()
        )
    })?;
    if document["schemaVersion"].as_u64() != Some(SCHEMA) {
        return Err(format!(
            "The notes file {} was written by another version of AI Bridge. It is left as it is.",
            path.display()
        ));
    }
    Ok(document["notes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|note| note["id"].is_string() && note["text"].is_string())
        .collect())
}

/// `add_note` and `read_notes`: the built-in agent's reach into the user's notes of the chat's
/// folder. Offered to a root run only, like `search_chats`.
pub mod tools {
    use super::{Notes, Source};
    use serde_json::{json, Value};

    pub const ADD: &str = "add_note";
    pub const READ: &str = "read_notes";

    pub fn is_tool(name: &str) -> bool {
        name == ADD || name == READ
    }

    pub fn definitions() -> Vec<Value> {
        [
            (ADD, "Add a note to the user's notes of this project, which they keep in the Notes tab beside the chat. Use it when the user asks you to note, jot down or keep something, or to keep a short finding they will want later (a decision, a command, a link). Not for your own progress (update_plan), the chat's plan (write_plan), lasting rules (set_memory) or long documents (canvas_write). text is the note in Markdown, the user's language, short and self-contained.", json!({"text":{"type":"string","minLength":1,"maxLength":super::MAX_TEXT}}), vec!["text"]),
            (READ, "Read the user's notes of this project, newest first: what they kept from chats, wrote by hand or asked you to note. query keeps the notes containing it, ignoring case; limit is how many (1-100, default 30). The notes are the user's own text.", json!({"query":{"type":"string","maxLength":200},"limit":{"type":"integer","minimum":1,"maximum":100}}), vec![]),
        ]
        .into_iter()
        .map(|(name, description, properties, required)| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}}))
        .collect()
    }

    /// Run one of the two tools for the chat `session` in `folder`.
    pub fn run(
        notes: &Notes,
        folder: &str,
        session: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let object = args.as_object().ok_or("Tool arguments must be an object")?;
        let allowed: &[&str] = if name == ADD {
            &["text"]
        } else {
            &["query", "limit"]
        };
        if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(format!(
                "Unknown tool argument `{key}` for {name}. Its arguments are: {}.",
                allowed.join(", ")
            ));
        }
        if name == ADD {
            let text = args["text"]
                .as_str()
                .ok_or("text must be the note's text")?;
            let source = Source {
                kind: "agent".into(),
                session_id: Some(session.to_owned()),
                title: None,
            };
            let note = notes.add(folder, text, &source)?;
            return Ok(json!({"status":"saved","id":note["id"]}));
        }
        let query = args["query"].as_str().unwrap_or("").trim().to_lowercase();
        let limit = args["limit"].as_u64().unwrap_or(30).clamp(1, 100) as usize;
        let all = notes.list(folder)?;
        let total = all.len();
        let shown: Vec<Value> = all
            .into_iter()
            .rev()
            .filter(|note| {
                query.is_empty()
                    || note["text"]
                        .as_str()
                        .is_some_and(|text| text.to_lowercase().contains(&query))
            })
            .take(limit)
            .map(|note| {
                json!({
                    "id": note["id"],
                    "text": note["text"],
                    "updatedAt": note["updatedAt"],
                    "source": note["source"]["kind"],
                })
            })
            .collect();
        Ok(json!({"total": total, "notes": shown}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(temp: &tempfile::TempDir) -> String {
        let folder = temp.path().join("project");
        std::fs::create_dir_all(&folder).unwrap();
        folder.to_string_lossy().into_owned()
    }

    #[test]
    fn adds_updates_lists_and_deletes_notes_of_one_folder() {
        let temp = tempfile::tempdir().unwrap();
        let notes = Notes::at(&temp.path().join("data"));
        let project = folder(&temp);
        assert!(notes.list(&project).unwrap().is_empty());
        let source = Source::from_value(Some(
            &json!({"kind":"chat","sessionId":"s1","title":"A chat"}),
        ));
        let first = notes.add(&project, "keep this\n", &source).unwrap();
        assert_eq!(first["text"], "keep this");
        assert_eq!(
            first["source"],
            json!({"kind":"chat","sessionId":"s1","title":"A chat"})
        );
        let second = notes.add(&project, "and this", &Source::default()).unwrap();
        let updated = notes
            .update(&project, second["id"].as_str().unwrap(), "changed")
            .unwrap();
        assert_eq!(updated["text"], "changed");
        let listed = notes.list(&project).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1]["text"], "changed");
        notes
            .delete(&project, first["id"].as_str().unwrap())
            .unwrap();
        assert_eq!(notes.list(&project).unwrap().len(), 1);
        // Another folder has a list of its own.
        let other = temp.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(notes.list(&other.to_string_lossy()).unwrap().is_empty());
    }

    #[test]
    fn refuses_empty_and_oversized_text_and_an_unknown_note() {
        let temp = tempfile::tempdir().unwrap();
        let notes = Notes::at(temp.path());
        let project = folder(&temp);
        assert!(notes.add(&project, "  \n", &Source::default()).is_err());
        assert!(notes
            .add(&project, &"x".repeat(MAX_TEXT + 1), &Source::default())
            .is_err());
        assert!(notes.update(&project, "missing", "text").is_err());
        // An unknown source kind is the user's own.
        let note = notes
            .add(
                &project,
                "a",
                &Source::from_value(Some(&json!({"kind":"web"}))),
            )
            .unwrap();
        assert_eq!(note["source"]["kind"], "user");
    }

    #[test]
    fn a_damaged_list_is_never_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let notes = Notes::at(temp.path());
        let project = folder(&temp);
        notes.add(&project, "first", &Source::default()).unwrap();
        let (path, _) = notes.file(&project).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(notes.list(&project).is_err());
        assert!(notes.add(&project, "second", &Source::default()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
    }

    #[test]
    fn the_agent_adds_and_reads_notes_newest_first() {
        let temp = tempfile::tempdir().unwrap();
        let notes = Notes::at(temp.path());
        let project = folder(&temp);
        let saved = tools::run(
            &notes,
            &project,
            "s1",
            tools::ADD,
            &json!({"text":"Build with desktop-build"}),
        )
        .unwrap();
        assert_eq!(saved["status"], "saved");
        tools::run(
            &notes,
            &project,
            "s1",
            tools::ADD,
            &json!({"text":"Release on Friday"}),
        )
        .unwrap();
        let all = tools::run(&notes, &project, "s1", tools::READ, &json!({})).unwrap();
        assert_eq!(all["total"], 2);
        assert_eq!(all["notes"][0]["text"], "Release on Friday");
        assert_eq!(all["notes"][0]["source"], "agent");
        let found = tools::run(
            &notes,
            &project,
            "s1",
            tools::READ,
            &json!({"query":"BUILD"}),
        )
        .unwrap();
        assert_eq!(found["notes"].as_array().unwrap().len(), 1);
        assert!(tools::run(
            &notes,
            &project,
            "s1",
            tools::ADD,
            &json!({"text":"x","title":"y"})
        )
        .is_err());
        let listed = notes.list(&project).unwrap();
        assert_eq!(
            listed[0]["source"],
            json!({"kind":"agent","sessionId":"s1"})
        );
    }
}
