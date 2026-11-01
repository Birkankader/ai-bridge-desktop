//! App-owned journals. Every provider record stays intact; no Claude-shaped conversion occurs.
use crate::{time, Paths};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const INDEX_TAIL: usize = 256;
fn tail_hash(bytes: &[u8]) -> String {
    let start = bytes.len().saturating_sub(INDEX_TAIL);
    format!("{:x}", Sha256::digest(&bytes[start..]))
}
fn parse_records(bytes: &[u8], id: &str) -> Result<Vec<Value>, String> {
    if !bytes.is_empty() && bytes.last() != Some(&b'\n') {
        return Err(
            "Native journal has an incomplete final line; it was preserved and cannot be appended."
                .into(),
        );
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| "Native journal is not UTF-8; it was preserved.")?;
    let records: Vec<Value> = text.lines().filter(|l| !l.is_empty()).map(|l| serde_json::from_str(l).map_err(|_| "Native journal has an incomplete record; it was preserved. Start a new chat or repair a copy before resuming.".to_owned())).collect::<Result<_,_>>()?;
    super::compaction::context::validate(&records, Some(id))?;
    Ok(records)
}

/// Cache of the session-list fields. The append-only journal stays authoritative; this is accepted only when
/// [`Index::read`] finds the exact length and tail bytes it was built from.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    schema_version: u8,
    session_id: String,
    journal_bytes: u64,
    tail_sha256: String,
    title: String,
    created_at: Value,
    last_timestamp: Value,
    message_count: u64,
}
impl Index {
    fn from_bytes(session: &str, records: &[Value], bytes: &[u8], metadata_created: Value) -> Self {
        let title = records
            .iter()
            .find(|r| r["event"]["type"] == "turn_started")
            .and_then(|r| r["event"]["content"].as_str())
            .unwrap_or("New chat")
            .chars()
            .take(100)
            .collect();
        Self {
            schema_version: 1,
            session_id: session.into(),
            journal_bytes: bytes.len() as u64,
            tail_sha256: tail_hash(bytes),
            title,
            created_at: records
                .first()
                .map(|r| r["timestamp"].clone())
                .unwrap_or(metadata_created.clone()),
            last_timestamp: records
                .last()
                .map(|r| r["timestamp"].clone())
                .unwrap_or(metadata_created),
            message_count: records
                .iter()
                .filter(|r| {
                    matches!(
                        r["event"]["type"].as_str(),
                        Some("turn_started" | "assistant_message")
                    )
                })
                .count() as u64,
        }
    }
    fn write(&self, dir: &Path) {
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        let temp = dir.join(".index.json.tmp");
        if std::fs::write(&temp, bytes).is_ok() {
            let _ = std::fs::rename(&temp, dir.join("index.json"));
        }
    }
    /// The cached row, only when it describes the journal bytes currently on disk.
    fn read(dir: &Path, session: &str, journal: &Path) -> Option<Self> {
        let mut file = std::fs::File::open(journal).ok()?;
        let len = file.metadata().ok()?.len();
        let index: Self =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).ok()?).ok()?;
        if index.schema_version != 1 || index.session_id != session || index.journal_bytes != len {
            return None;
        }
        file.seek(SeekFrom::Start(len.saturating_sub(INDEX_TAIL as u64)))
            .ok()?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail).ok()?;
        (tail_hash(&tail) == index.tail_sha256).then_some(index)
    }
    fn row(&self, id: &str, cwd: &str, title: String) -> Value {
        json!({"sessionId":id,"sessionDir":cwd,"cwd":cwd,"title":title,"createdAt":self.created_at,"lastTimestamp":self.last_timestamp,"messageCount":self.message_count,"isSidechain":false,"harness":"native","runtimeId":"native"})
    }
}

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn identity(cwd: &str) -> Result<(String, String), String> {
    let path =
        std::fs::canonicalize(cwd).map_err(|_| "The native workspace directory is unavailable.")?;
    let original = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    let normalized = original.to_lowercase();
    #[cfg(not(windows))]
    let normalized = original.clone();
    Ok((
        format!("{:x}", Sha256::digest(normalized.as_bytes())),
        original,
    ))
}
/// One folder's native conversations, as the project list counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeProject {
    pub cwd: String,
    pub session_count: usize,
    pub last_ms: i64,
    pub created_ms: i64,
}
impl Store {
    pub fn new(paths: &Paths) -> Self {
        Self {
            root: paths.data_dir().join("native-sessions"),
        }
    }
    pub fn directory(&self, cwd: &str, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err("Invalid native session ID.".into());
        }
        Ok(self.root.join(identity(cwd)?.0).join(id))
    }
    pub fn exists(&self, cwd: &str, id: &str) -> bool {
        self.directory(cwd, id)
            .is_ok_and(|d| d.join("journal.jsonl").is_file())
    }
    /// The folder holding every native conversation of one project.
    pub(crate) fn project_directory(&self, cwd: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(identity(cwd)?.0))
    }
    /// Every project folder that holds native conversations, sorted for a stable search cursor.
    pub(crate) fn project_directories(&self) -> Result<Vec<PathBuf>, String> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err("Could not list native conversations.".into()),
        };
        let mut folders = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        folders.sort();
        Ok(folders)
    }
    /// Every folder that has a native conversation of its own. A delegated task's record and a
    /// chat that has only saved a model choice are not conversations. An unreadable entry is left
    /// out: the list is a convenience, and the folder can still be opened.
    pub fn projects(&self) -> Vec<NativeProject> {
        let mut projects = Vec::new();
        for folder in self.project_directories().unwrap_or_default() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut found: Option<NativeProject> = None;
            for entry in entries.flatten() {
                let dir = entry.path();
                let Ok(modified) = dir
                    .join("journal.jsonl")
                    .metadata()
                    .and_then(|m| m.modified())
                else {
                    continue;
                };
                let metadata: Value = std::fs::read(dir.join("metadata.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or(Value::Null);
                if metadata.get("delegation").is_some() {
                    continue;
                }
                let Some(cwd) = metadata["cwd"].as_str().filter(|cwd| !cwd.is_empty()) else {
                    continue;
                };
                let last_ms = modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as i64);
                let created_ms = metadata["createdAt"]
                    .as_str()
                    .and_then(time::millis_from_iso)
                    .unwrap_or(last_ms);
                let project = found.get_or_insert_with(|| NativeProject {
                    cwd: cwd.to_owned(),
                    session_count: 0,
                    last_ms,
                    created_ms,
                });
                project.session_count += 1;
                project.last_ms = project.last_ms.max(last_ms);
                project.created_ms = project.created_ms.min(created_ms);
            }
            projects.extend(found);
        }
        projects
    }
    pub fn read(&self, cwd: &str, id: &str) -> Result<Vec<Value>, String> {
        let path = self.directory(cwd, id)?.join("journal.jsonl");
        let bytes = std::fs::read(path).map_err(|_| "Native conversation could not be read.")?;
        parse_records(&bytes, id)
    }
    pub fn open(&self, cwd: &str, id: &str) -> Result<Journal, String> {
        let dir = self.directory(cwd, id)?;
        std::fs::create_dir_all(&dir).map_err(|_| "Could not create native conversation.")?;
        let journal_path = dir.join("journal.jsonl");
        let bytes = match std::fs::read(&journal_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err("Native conversation could not be read.".into()),
        };
        let records = parse_records(&bytes, id)?;
        let seq = records.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0);
        let meta = dir.join("metadata.json");
        if !meta.exists() {
            std::fs::write(meta,json!({"schemaVersion":1,"sessionId":id,"cwd":identity(cwd)?.1,"createdAt":time::iso_now()}).to_string()).map_err(|_| "Could not save native metadata.")?;
        }
        let metadata: Value = std::fs::read(dir.join("metadata.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        let index = Index::from_bytes(id, &records, &bytes, metadata["createdAt"].clone());
        let tail = bytes[bytes.len().saturating_sub(INDEX_TAIL)..].to_vec();
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&journal_path)
            .map_err(|_| "Could not open native journal.")?;
        Ok(Journal {
            file,
            seq,
            session_id: id.into(),
            records,
            dir,
            index,
            tail,
        })
    }
    pub fn list(&self, cwd: &str) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        let Ok((hash, _)) = identity(cwd) else {
            return Ok(rows);
        };
        let entries = match std::fs::read_dir(self.root.join(hash)) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(rows),
            Err(_) => return Err("Could not list native conversations.".into()),
        };
        let mut children = std::collections::HashMap::<String, u64>::new();
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !valid_id(&id) {
                continue;
            }
            let dir = entry.path();
            let metadata: Value = std::fs::read(dir.join("metadata.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(Value::Null);
            if let Some(delegation) = metadata.get("delegation") {
                // A child is no row of its own; its parent's row says how many it has.
                if let Some(root) = delegation["rootSessionId"].as_str() {
                    *children.entry(root.to_owned()).or_default() += 1;
                }
                continue;
            }
            let title_override = std::fs::read_to_string(dir.join("title.txt")).ok();
            let journal = dir.join("journal.jsonl");
            // A directory without a journal is a chat's saved model choice, not a conversation.
            if !journal.is_file() {
                continue;
            }
            if let Some(index) = Index::read(&dir, &id, &journal) {
                let title = title_override.unwrap_or_else(|| index.title.clone());
                rows.push(index.row(&id, cwd, title));
                continue;
            }
            let parsed = std::fs::read(&journal)
                .map_err(|_| "Native conversation could not be read.".to_string())
                .and_then(|bytes| parse_records(&bytes, &id).map(|records| (bytes, records)));
            match parsed {
                Ok((bytes, records)) => {
                    let index =
                        Index::from_bytes(&id, &records, &bytes, metadata["createdAt"].clone());
                    index.write(&dir);
                    let title = title_override.unwrap_or_else(|| index.title.clone());
                    rows.push(index.row(&id, cwd, title));
                }
                Err(error) => {
                    tracing::warn!(session_id=%id,"native history is unreadable; listing preserved metadata");
                    let title =
                        title_override.unwrap_or_else(|| "Interrupted native conversation".into());
                    let mut row = json!({"sessionId":id,"sessionDir":cwd,"cwd":cwd,"title":title,"createdAt":metadata["createdAt"],"lastTimestamp":metadata["createdAt"],"messageCount":0,"isSidechain":false,"harness":"native","runtimeId":"native"});
                    row["historyError"] = json!(error);
                    rows.push(row);
                }
            }
        }
        for row in &mut rows {
            if let Some(count) = row["sessionId"].as_str().and_then(|id| children.get(id)) {
                row["childCount"] = json!(count);
            }
        }
        Ok(rows)
    }
    pub fn delegation(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        if !path.exists() {
            return Ok(None);
        }
        let meta: Value = serde_json::from_slice(
            &std::fs::read(path).map_err(|_| "Native metadata cannot be read")?,
        )
        .map_err(|_| "Native metadata is invalid")?;
        Ok(meta.get("delegation").cloned())
    }
    /// The model this chat chose (`{profileId, model}`), else `None` for the active profile.
    pub fn model_choice(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        if !path.exists() {
            return Ok(None);
        }
        let meta: Value = serde_json::from_slice(
            &std::fs::read(path).map_err(|_| "Native metadata cannot be read")?,
        )
        .map_err(|_| "Native metadata is invalid")?;
        Ok(meta.get("model").filter(|model| model.is_object()).cloned())
    }
    /// Store this chat's own model choice. A chat that has not started yet gets its metadata; no
    /// journal is created, so nothing appears in the session list before its first message. A file
    /// that cannot be read is never replaced.
    pub fn set_model_choice(&self, cwd: &str, id: &str, choice: &Value) -> Result<(), String> {
        let dir = self.directory(cwd, id)?;
        std::fs::create_dir_all(&dir).map_err(|_| "Native metadata cannot be saved")?;
        let path = dir.join("metadata.json");
        let mut meta: Value = if path.exists() {
            serde_json::from_slice(
                &std::fs::read(&path).map_err(|_| "Native metadata cannot be read")?,
            )
            .map_err(|_| "Native metadata is invalid")?
        } else {
            json!({"schemaVersion":1,"sessionId":id,"cwd":identity(cwd).map(|(_, path)| path).unwrap_or_default(),"createdAt":time::iso_now()})
        };
        if !meta.is_object() {
            return Err("Native metadata is invalid".into());
        }
        match choice {
            Value::Null => {
                meta.as_object_mut().unwrap().remove("model");
            }
            choice => meta["model"] = choice.clone(),
        }
        let temp = dir.join(".metadata.json.tmp");
        std::fs::write(&temp, meta.to_string())
            .and_then(|()| std::fs::rename(&temp, &path))
            .map_err(|_| "Native model choice cannot be saved".to_owned())
    }
    pub fn ensure_root(&self, cwd: &str, id: &str) -> Result<(), String> {
        if self.delegation(cwd, id)?.is_some() {
            return Err("Owned native tasks cannot be sent to, renamed or deleted independently. Open the parent task detail.".into());
        }
        if self.directory(cwd, id)?.join("deletion.json").exists() {
            return Err("Native deletion is incomplete; repeat Delete to finish it".into());
        }
        Ok(())
    }
    pub fn set_delegation(&self, cwd: &str, id: &str, delegation: &Value) -> Result<(), String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        let mut meta: Value = serde_json::from_slice(
            &std::fs::read(&path).map_err(|_| "Native metadata cannot be read")?,
        )
        .map_err(|_| "Native metadata invalid")?;
        if meta.get("delegation").is_some() {
            return Err("Native task ownership is immutable".into());
        }
        meta["delegation"] = delegation.clone();
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .map_err(|_| "Native task metadata cannot be saved")?;
        file.write_all(meta.to_string().as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| "Native task metadata cannot be saved".into())
    }
    pub fn rename(&self, cwd: &str, id: &str, title: &str) -> Result<(), String> {
        self.ensure_root(cwd, id)?;
        if !self.exists(cwd, id) {
            return Err("Session not found".into());
        }
        std::fs::write(self.directory(cwd, id)?.join("title.txt"), title)
            .map_err(|_| "Could not rename native conversation.".into())
    }
    pub fn delete(&self, cwd: &str, id: &str) -> Result<(), String> {
        let dir = self.validated_delete_directory(cwd, id)?;
        std::fs::remove_dir_all(dir).map_err(|_| "Could not delete native conversation.".into())
    }
    /// A deletion path is checked as a real directory chain, never just a lexical prefix.
    pub fn validated_delete_directory(&self, cwd: &str, id: &str) -> Result<PathBuf, String> {
        let dir = self.directory(cwd, id)?;
        let project = dir.parent().ok_or("Invalid native session parent")?;
        for path in dir.ancestors().filter(|path| path.is_absolute()) {
            let metadata = std::fs::symlink_metadata(path)
                .map_err(|_| "Native deletion ancestor is missing")?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("Native deletion target contains a link or non-directory".into());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err("Native deletion target contains a reparse point".into());
                }
            }
        }
        let root =
            std::fs::canonicalize(&self.root).map_err(|_| "Native session root is unavailable")?;
        let canonical_project =
            std::fs::canonicalize(project).map_err(|_| "Native session project is unavailable")?;
        let canonical_dir =
            std::fs::canonicalize(&dir).map_err(|_| "Native deletion target is unavailable")?;
        if canonical_project.parent() != Some(root.as_path())
            || canonical_dir.parent() != Some(canonical_project.as_path())
        {
            return Err("Native deletion target escapes session storage".into());
        }
        Ok(dir)
    }
}
pub struct Journal {
    file: std::fs::File,
    seq: u64,
    pub session_id: String,
    pub records: Vec<Value>,
    pub dir: PathBuf,
    index: Index,
    tail: Vec<u8>,
}
impl Journal {
    pub fn append(
        &mut self,
        run: &str,
        event: Value,
        provider: Option<Value>,
    ) -> Result<Value, String> {
        #[cfg(test)]
        if event["type"]
            .as_str()
            .is_some_and(|name| self.dir.join(format!(".fail-event-{name}")).exists())
        {
            return Err("Injected native event persistence failure".into());
        }
        self.seq += 1;
        let mut record = json!({"schemaVersion":1,"runtimeId":"native","sessionId":self.session_id,"runId":run,"seq":self.seq,"timestamp":time::iso_now(),"event":event});
        if let Some(p) = provider {
            record["provider"] = p;
        }
        let line = format!("{record}\n");
        self.file
            .write_all(line.as_bytes())
            .and_then(|_| self.file.sync_data())
            .map_err(|_| "Native journal write failed; execution stopped.".to_owned())?;
        let first = self.records.is_empty();
        self.records.push(record.clone());
        // The sidecar is best-effort cache data; the journal above is the durable record.
        self.tail.extend_from_slice(line.as_bytes());
        if self.tail.len() > INDEX_TAIL {
            let drain = self.tail.len() - INDEX_TAIL;
            self.tail.drain(..drain);
        }
        self.index.journal_bytes = self.index.journal_bytes.saturating_add(line.len() as u64);
        self.index.tail_sha256 = tail_hash(&self.tail);
        self.index.last_timestamp = record["timestamp"].clone();
        if first {
            self.index.created_at = record["timestamp"].clone();
        }
        match record["event"]["type"].as_str() {
            Some("turn_started") => {
                let earlier = self.records[..self.records.len() - 1]
                    .iter()
                    .any(|r| r["event"]["type"] == "turn_started");
                if !earlier {
                    if let Some(content) = record["event"]["content"].as_str() {
                        self.index.title = content.chars().take(100).collect();
                    }
                }
                self.index.message_count = self.index.message_count.saturating_add(1);
            }
            Some("assistant_message") => {
                self.index.message_count = self.index.message_count.saturating_add(1);
            }
            _ => {}
        }
        // Only list-visible changes rewrite the sidecar. Streaming deltas stay in the
        // authoritative journal; a stale index fails its byte/tail check and is rebuilt.
        if first
            || matches!(
                record["event"]["type"].as_str(),
                Some("turn_started" | "assistant_message" | "turn_ended")
            )
        {
            self.index.write(&self.dir);
        }
        Ok(record)
    }
}

/// Validated context, shared by ordinary chat and manual compaction.
pub fn messages(records: &[Value]) -> Result<Vec<Value>, String> {
    super::compaction::context::messages(records)
}
/// The provider view for a chat turn, including image attachments from this journal's folder.
pub fn messages_in(journal: &Journal) -> Result<Vec<Value>, String> {
    super::compaction::context::messages_in(&journal.records, &journal.dir)
}
/// The same view with the profile's image capability applied; text-file content is always read.
pub fn messages_for_turn(journal: &Journal, image_input: bool) -> Result<Vec<Value>, String> {
    super::compaction::context::messages_for_turn(&journal.records, &journal.dir, image_input)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_session_delete_rejects_a_retargeted_project_ancestor() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let cwd = project.path().to_str().unwrap();
        let dir = store.open(cwd, "root").unwrap().dir;
        let project_dir = dir.parent().unwrap().to_path_buf();
        let moved = home.path().join("moved-session-project");
        std::fs::rename(&project_dir, &moved).unwrap();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&moved, &project_dir);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&moved, &project_dir);
        if linked.is_err() {
            return;
        }
        assert!(store.validated_delete_directory(cwd, "root").is_err());
        assert!(moved.join("root").is_dir());
    }
    #[test]
    fn journal_reload_preserves_provider_fields_sequence_and_uncertain_intent() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "crashed").unwrap();
        journal
            .append(
                "old",
                json!({"type":"turn_started","messageId":"u","content":"fix"}),
                None,
            )
            .unwrap();
        journal.append("old",json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":"edit","type":"function","function":{"name":"write_file","arguments":"{}"}}]}}),Some(json!({"raw":{"unknown":{"nested":[1,2,3]}}}))).unwrap();
        journal
            .append(
                "old",
                json!({"type":"tool_intent","toolCallId":"edit","name":"write_file"}),
                None,
            )
            .unwrap();
        // Model a crash after application but before recording its result. Opening the journal
        // only reads data; it neither executes nor retries the persisted intent.
        std::fs::write(project.path().join("changed.txt"), "already changed").unwrap();
        drop(journal);
        let mut reopened = store.open(cwd, "crashed").unwrap();
        let records = store.read(cwd, "crashed").unwrap();
        assert_eq!(
            records[1]["provider"]["raw"]["unknown"]["nested"],
            json!([1, 2, 3])
        );
        let context = messages(&records).unwrap();
        assert!(!context.iter().any(|m| m.get("tool_calls").is_some()));
        assert!(context.iter().any(|m| m["content"]
            .as_str()
            .is_some_and(|s| s.contains("interrupted"))));
        let event = reopened
            .append(
                "new",
                json!({"type":"turn_started","content":"inspect"}),
                None,
            )
            .unwrap();
        assert_eq!(event["seq"], 4);
        assert_eq!(
            std::fs::read_to_string(project.path().join("changed.txt")).unwrap(),
            "already changed"
        );
    }
    #[test]
    fn invalid_ids_and_torn_journals_are_never_reopened_for_writing() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        for id in ["../escape", "a:b", "CON.", "a/b", ""] {
            assert!(store.directory(cwd, id).is_err());
        }
        let dir = store.directory(cwd, "torn").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("journal.jsonl");
        std::fs::write(&file, "{incomplete").unwrap();
        assert!(store.open(cwd, "torn").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{incomplete");
        let file = dir.join("journal.jsonl");
        std::fs::write(&file, "{\"seq\":1}").unwrap();
        assert!(store.open(cwd, "torn").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{\"seq\":1}");
    }
    #[test]
    fn torn_history_does_not_hide_healthy_siblings_and_stays_visible() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut good = store.open(cwd, "good").unwrap();
        good.append(
            "run",
            json!({"type":"turn_started","content":"Healthy conversation"}),
            None,
        )
        .unwrap();
        drop(good);
        let broken = store.open(cwd, "broken").unwrap();
        let file = broken.dir.join("journal.jsonl");
        drop(broken);
        std::fs::write(&file, "{torn").unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == "good" && r["title"] == "Healthy conversation"));
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == "broken" && r["historyError"].is_string()));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{torn");
        assert!(store.read(cwd, "broken").is_err());
    }

    #[test]
    fn indexed_listing_matches_the_journal_and_refreshes_on_append() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Indexed chat"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        drop(journal);
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], "Indexed chat");
        assert_eq!(rows[0]["messageCount"], 2);
        let dir = store.directory(cwd, "indexed").unwrap();
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["schemaVersion"], 1);
        assert_eq!(index["sessionId"], "indexed");
        assert_eq!(index["messageCount"], 2);
        assert!(index["tailSha256"].as_str().unwrap().len() == 64);

        // The sidecar is used while its length and tail still describe the journal.
        let mut sentinel = index.clone();
        sentinel["messageCount"] = json!(999);
        std::fs::write(dir.join("index.json"), sentinel.to_string()).unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 999);

        // An append rewrites the sidecar from the journal's own state.
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"b","text":"again"}),
                None,
            )
            .unwrap();
        drop(journal);
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 3);
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["messageCount"], 3);
    }

    #[test]
    fn streaming_deltas_do_not_rewrite_the_rebuildable_index() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "streamed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Streamed chat"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        let dir = store.directory(cwd, "streamed").unwrap();
        let written = std::fs::read(dir.join("index.json")).unwrap();
        for index in 0..20 {
            journal
                .append("run", json!({"type":"text_delta","text":index}), None)
                .unwrap();
        }
        assert_eq!(
            std::fs::read(dir.join("index.json")).unwrap(),
            written,
            "a streaming delta must not rewrite the list index"
        );
        journal
            .append(
                "run",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index["journalBytes"],
            std::fs::metadata(dir.join("journal.jsonl")).unwrap().len()
        );
    }

    #[test]
    fn corrupt_or_stale_indexes_fall_back_to_the_journal_and_repair_themselves() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Repair me"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        drop(journal);
        store.list(cwd).unwrap();
        let dir = store.directory(cwd, "indexed").unwrap();

        std::fs::write(dir.join("index.json"), b"{broken").unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["messageCount"], 2);
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["messageCount"], 2);

        // A journal append without the sidecar write (crash window) is detected and repaired.
        let journal_path = dir.join("journal.jsonl");
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&journal_path)
            .unwrap();
        let seq = store.read(cwd, "indexed").unwrap().last().unwrap()["seq"]
            .as_u64()
            .unwrap()
            + 1;
        let record = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"indexed","runId":"run","seq":seq,"timestamp":time::iso_now(),"event":{"type":"assistant_message","messageId":"c","text":"external"}});
        writeln!(file, "{record}").unwrap();
        drop(file);
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["messageCount"], 3);

        // A torn tail is still listed, with the existing history error, instead of disappearing.
        let bytes = std::fs::read(&journal_path).unwrap();
        std::fs::write(&journal_path, &bytes[..bytes.len() - 5]).unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["sessionId"], "indexed");
        assert!(rows[0]["historyError"].is_string());
        assert!(!rows[0]["title"].as_str().unwrap().is_empty());
    }

    #[test]
    fn the_live_title_file_wins_over_the_cached_title() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Cached title"}),
                None,
            )
            .unwrap();
        drop(journal);
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Cached title");
        let dir = store.directory(cwd, "indexed").unwrap();
        std::fs::write(dir.join("title.txt"), "Renamed on disk").unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Renamed on disk");
        store.rename(cwd, "indexed", "Renamed in app").unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Renamed in app");
    }
}
