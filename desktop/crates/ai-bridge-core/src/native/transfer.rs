//! One built-in chat as one file, and that file as a new chat. No dependency: a JSON document holds the
//! journal's own lines, the title and the attachments the journal names. Never in it: provider keys,
//! saved tool output, checkpoints, retained worktrees or child chats.
//!
//! The file is treated as what it is, text from somewhere else. An import never overwrites (it always
//! makes a new id), a file that fails any check changes nothing (it is staged in a hidden folder that is
//! renamed last), and what a journal could use to steer the app is dropped: the frozen prompt prefix (it
//! would sit in the system position; the next turn builds one from this machine), delegation records
//! and a goal that was being worked on (it arrives paused).
use super::{compaction::context, goal, mcp, store::Store, NativeRuntime};
use crate::time;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

const FORMAT: &str = "ai-bridge-native-chat";
const VERSION: u64 = 1;
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_TITLE_BYTES: usize = 1024;
const MAX_LABEL_BYTES: usize = 128;
const INVALID: &str = "This file is not a chat exported by AI Bridge, or it has been changed.";

/// `images/<sha256>.<ext>` or `files/<sha256>.txt`, and the hash it names. The same shapes the provider
/// view agrees to read; nothing else can become a path.
fn stored_name(key: &str) -> Option<&str> {
    let hash = match key.split_once('/')? {
        ("images", file) => {
            let (hash, extension) = file.split_once('.')?;
            matches!(extension, "png" | "jpg" | "gif" | "webp").then_some(hash)?
        }
        ("files", file) => file.strip_suffix(".txt")?,
        _ => return None,
    };
    (hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(hash)
}

/// Every attachment path a journal names, whether or not it has a valid shape.
fn named_attachments(records: &[Value]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for record in records {
        let event = &record["event"];
        let lists = [
            event["attachments"].as_array(),
            event["content"]["images"].as_array(),
        ];
        for attachment in lists.into_iter().flatten().flatten() {
            if let Some(path) = attachment["path"].as_str() {
                names.insert(path.to_owned());
            }
        }
    }
    names
}

fn read_stored(directory: &Path, key: &str) -> Option<Vec<u8>> {
    let hash = stored_name(key)?;
    let path = directory.join(key);
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.file_type().is_file() {
        return None;
    }
    let limit = if key.starts_with("images/") {
        MAX_IMAGE_BYTES
    } else {
        MAX_TEXT_BYTES
    };
    if metadata.len() > limit as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    (mcp::digest(&bytes) == hash).then_some(bytes)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|part| part == needle)
}

/// The API key and custom header values of every saved provider profile.
fn provider_secrets(runtime: &NativeRuntime) -> Vec<String> {
    let mut secrets = Vec::new();
    let config = runtime.config.get().unwrap_or(Value::Null);
    for profile in config["profiles"].as_array().into_iter().flatten() {
        let Some(id) = profile["id"].as_str() else {
            continue;
        };
        let Ok(profile) = runtime.config.load_profile(Some(id)) else {
            continue;
        };
        secrets.push(profile.api_key);
        if let Some(headers) = profile.public["headers"].as_object() {
            secrets.extend(
                headers
                    .values()
                    .filter_map(|v| v.as_str().map(str::to_owned)),
            );
        }
    }
    secrets.retain(|secret| secret.len() >= 8);
    secrets
}

/// Refuses text that holds a secret, as it is and in base64. A message may hold a key the user pasted or
/// a tool read; cutting it out would be editing the journal, so the user decides what to do about it.
fn refuse_secrets(text: &[u8], secrets: &[String]) -> Result<(), String> {
    let found = secrets.iter().any(|secret| {
        contains(text, secret.as_bytes()) || contains(text, STANDARD.encode(secret).as_bytes())
    });
    if found {
        return Err(
            "This chat contains the API key of one of your provider profiles, so it was not exported."
                .into(),
        );
    }
    Ok(())
}

fn read_title(directory: &Path) -> Option<String> {
    let title = std::fs::read(directory.join("title.txt")).ok()?;
    String::from_utf8(title)
        .ok()
        .filter(|title| !title.is_empty() && title.len() <= MAX_TITLE_BYTES)
}

/// The document of one chat. The journal goes in as the lines the store could read, byte for byte.
fn document(store: &Store, cwd: &str, session: &str, secrets: &[String]) -> Result<Value, String> {
    let directory = store.directory(cwd, session)?;
    let records = store.read(cwd, session)?;
    let raw = std::fs::read(directory.join("journal.jsonl"))
        .map_err(|_| "The chat could not be read.".to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let journal: String = text
        .split_inclusive('\n')
        .filter(|line| {
            line.ends_with('\n')
                && !line.trim().is_empty()
                && serde_json::from_str::<Value>(line).is_ok()
        })
        .collect();
    refuse_secrets(journal.as_bytes(), secrets)?;
    let title = read_title(&directory);
    if let Some(title) = &title {
        refuse_secrets(title.as_bytes(), secrets)?;
    }
    let mut attachments = Map::new();
    let mut total = journal.len() as u64;
    for key in named_attachments(&records) {
        // One that is gone is shown by its name, in the export as in the chat.
        let Some(bytes) = read_stored(&directory, &key) else {
            continue;
        };
        if key.starts_with("files/") {
            refuse_secrets(&bytes, secrets)?;
        }
        total = total.saturating_add(bytes.len() as u64 / 3 * 4);
        if total > MAX_FILE_BYTES {
            return Err("This chat is too large to export as one file (over 512 MiB).".into());
        }
        attachments.insert(key, STANDARD.encode(bytes).into());
    }
    let metadata: Value = std::fs::read(directory.join("metadata.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null);
    Ok(json!({
        "format": FORMAT,
        "version": VERSION,
        "exportedAt": time::iso_now(),
        "sessionId": session,
        "createdAt": metadata["createdAt"],
        "title": title,
        "journal": journal,
        "attachments": attachments,
    }))
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |_| "The file could not be written.".to_string();
    let temporary = PathBuf::from(format!("{}.{}.tmp", path.display(), uuid::Uuid::new_v4()));
    let written = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written.map_err(failed)
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |_| "The chat could not be saved.".to_string();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(failed)?;
    file.write_all(bytes).map_err(failed)?;
    file.sync_all().map_err(failed)
}

/// The attachments of a document, each checked: its name, its encoding, its hash, its size, and that the
/// journal names it. A file that carries anything else is not one this app wrote.
fn checked_attachments(
    document: &Value,
    records: &[Value],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let named = named_attachments(records);
    let empty = Map::new();
    let attachments = match &document["attachments"] {
        Value::Object(attachments) => attachments,
        Value::Null => &empty,
        _ => return Err(INVALID.into()),
    };
    let mut checked = Vec::with_capacity(attachments.len());
    for (key, encoded) in attachments {
        let hash = stored_name(key).ok_or(INVALID)?;
        if !named.contains(key) {
            return Err(INVALID.into());
        }
        let bytes = STANDARD
            .decode(encoded.as_str().ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        let limit = if key.starts_with("images/") {
            MAX_IMAGE_BYTES
        } else {
            MAX_TEXT_BYTES
        };
        if bytes.len() > limit || mcp::digest(&bytes) != hash {
            return Err(INVALID.into());
        }
        checked.push((key.clone(), bytes));
    }
    Ok(checked)
}

fn label(document: &Value, key: &str) -> Result<Option<String>, String> {
    match &document[key] {
        Value::Null => Ok(None),
        Value::String(text) if text.len() <= MAX_LABEL_BYTES => Ok(Some(text.clone())),
        _ => Err(INVALID.into()),
    }
}

/// Makes a new chat in `cwd` out of the bytes of an exported file, and answers its id.
fn import_bytes(store: &Store, cwd: &str, bytes: &[u8]) -> Result<String, String> {
    let document: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if document["format"] != FORMAT {
        return Err(INVALID.into());
    }
    if document["version"] != VERSION {
        return Err(
            "This chat was exported by a newer AI Bridge. Update the app to import it.".into(),
        );
    }
    let source = label(&document, "sessionId")?.ok_or(INVALID)?;
    let exported_at = label(&document, "exportedAt")?;
    let created_at = label(&document, "createdAt")?;
    let title = match &document["title"] {
        Value::Null => None,
        Value::String(title) if !title.is_empty() && title.len() <= MAX_TITLE_BYTES => {
            Some(title.clone())
        }
        _ => return Err(INVALID.into()),
    };
    let journal = document["journal"].as_str().ok_or(INVALID)?;
    let mut records = Vec::new();
    for line in journal.lines().filter(|line| !line.trim().is_empty()) {
        records.push(serde_json::from_str::<Value>(line).map_err(|_| INVALID)?);
    }
    if records.is_empty() {
        return Err(INVALID.into());
    }
    context::validate(&records, Some(&source)).map_err(|_| INVALID)?;
    let attachments = checked_attachments(&document, &records)?;

    let id = uuid::Uuid::new_v4().to_string();
    let kind = |record: &Value| record["event"]["type"].as_str().unwrap_or("").to_owned();
    let delegated = records
        .iter()
        .any(|record| kind(record).starts_with("delegation_"));
    let mut imported = Vec::with_capacity(records.len() + 2);
    for mut record in records {
        let kind = kind(&record);
        // Summaries that cover a delegation hash records that are gone, as in a branch.
        if kind == "prompt_prefix"
            || kind.starts_with("delegation_")
            || (delegated && kind.starts_with("compaction_"))
        {
            continue;
        }
        record["sessionId"] = json!(id);
        imported.push(record);
    }
    let next_seq =
        |records: &[Value]| records.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0) + 1;
    if let Some(event) = goal::branched_event(&imported) {
        let seq = next_seq(&imported);
        imported.push(json!({"schemaVersion":1,"runtimeId":"native","sessionId":id,"runId":event["goalId"],"seq":seq,"timestamp":time::iso_now(),"event":event}));
    }
    let seq = next_seq(&imported);
    imported.push(json!({"schemaVersion":1,"runtimeId":"native","sessionId":id,"runId":"import","seq":seq,"timestamp":time::iso_now(),"event":{"type":"chat_imported","sourceSessionId":source,"exportedAt":exported_at}}));
    context::validate(&imported, Some(&id)).map_err(|_| INVALID)?;

    let directory = store.directory(cwd, &id)?;
    let parent = directory.parent().ok_or("Invalid chat folder.")?;
    std::fs::create_dir_all(parent).map_err(|_| "The chat could not be saved.")?;
    super::remove_leftovers(parent, super::LEFTOVER_AGE, |name| {
        name.starts_with('.') && name.ends_with(".import")
    });
    let staging = Staging(parent.join(format!(".{id}.import")));
    std::fs::create_dir(&staging.0).map_err(|_| "The chat could not be saved.")?;
    for (key, bytes) in &attachments {
        write_new(&staging.0.join(key), bytes)?;
    }
    if let Some(title) = &title {
        write_new(&staging.0.join("title.txt"), title.as_bytes())?;
    }
    let lines = imported
        .iter()
        .map(|record| record.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    write_new(
        &staging.0.join("journal.jsonl"),
        format!("{lines}\n").as_bytes(),
    )?;
    let now = time::iso_now();
    let metadata = json!({
        "schemaVersion": 1,
        "sessionId": id,
        "cwd": std::fs::canonicalize(cwd).map_err(|_| "The folder could not be read.")?.to_string_lossy(),
        "createdAt": now,
        "imported": {"schemaVersion":1,"sourceSessionId":source,"sourceCreatedAt":created_at,"exportedAt":exported_at,"importedAt":now},
    });
    write_new(
        &staging.0.join("metadata.json"),
        metadata.to_string().as_bytes(),
    )?;
    if directory.exists() {
        return Err("The chat could not be saved.".into());
    }
    std::fs::rename(&staging.0, &directory).map_err(|_| "The chat could not be saved.")?;
    std::mem::forget(staging);
    Ok(id)
}

/// What a chat's file is called in the save dialog.
pub(crate) fn export_file_name(store: &Store, cwd: &str, session: &str) -> String {
    let directory = store.directory(cwd, session).ok();
    let title = directory
        .as_deref()
        .and_then(read_title)
        .or_else(|| {
            let records = store.read(cwd, session).ok()?;
            let first = records
                .iter()
                .find(|record| record["event"]["type"] == "turn_started")?;
            first["event"]["content"].as_str().map(str::to_owned)
        })
        .unwrap_or_else(|| "chat".to_owned());
    let name: String = title
        .chars()
        .take(60)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_end_matches('.');
    let name = if name.is_empty() { "chat" } else { name };
    format!("{name}.aibridge-chat.json")
}

impl NativeRuntime {
    /// Writes one root chat that is not running to `path`. Takes the chat's writer lock, so a headless
    /// run in another process is not read half way through.
    pub(crate) fn export_chat(&self, cwd: &str, session: &str, path: &Path) -> Result<(), String> {
        self.store.ensure_root(cwd, session)?;
        if !self.store.exists(cwd, session) {
            return Err("Only a chat of the built-in agent can be exported as one file.".into());
        }
        if self.active(session) || self.tasks.limiter().has_task(session) {
            return Err("This chat is still running. Export it when it has finished.".into());
        }
        let _writer = self.store.hold(cwd, session)?;
        let document = document(&self.store, cwd, session, &provider_secrets(self))?;
        let bytes =
            serde_json::to_vec(&document).map_err(|_| "The chat could not be read.".to_string())?;
        write_atomically(path, &bytes)
    }
    /// Makes a new chat in `cwd` from an exported file. Nothing that exists is touched, and a file that
    /// fails a check leaves nothing behind.
    pub(crate) fn import_chat(&self, cwd: &str, path: &Path) -> Result<String, String> {
        if !Path::new(cwd).is_dir() {
            return Err("Choose a folder to import the chat into.".into());
        }
        let size = std::fs::metadata(path)
            .map_err(|_| "The file could not be read.".to_string())?
            .len();
        if size > MAX_FILE_BYTES {
            return Err("This file is too large to be an exported chat (over 512 MiB).".into());
        }
        let bytes = std::fs::read(path).map_err(|_| "The file could not be read.".to_string())?;
        import_bytes(&self.store, cwd, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;

    struct Rig {
        store: Store,
        cwd: String,
        _home: tempfile::TempDir,
        _project: tempfile::TempDir,
    }
    fn record(session: &str, seq: u64, event: Value) -> Value {
        json!({"schemaVersion":1,"runtimeId":"native","sessionId":session,"runId":"run","seq":seq,"timestamp":"2026-11-03T00:00:00Z","event":event})
    }
    const PNG: &[u8] = b"not really a picture";
    fn hash_of(bytes: &[u8]) -> String {
        mcp::digest(bytes)
    }
    fn rig() -> Rig {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let paths = Paths::new(home.path());
        Rig {
            store: Store::new(&paths),
            cwd: project.path().display().to_string(),
            _home: home,
            _project: project,
        }
    }
    /// A finished chat of two turns with an image, a prompt prefix and a saved output beside it.
    fn seed(rig: &Rig, id: &str) -> PathBuf {
        let directory = rig.store.directory(&rig.cwd, id).unwrap();
        let image = format!("images/{}.png", hash_of(PNG));
        std::fs::create_dir_all(directory.join("images")).unwrap();
        std::fs::create_dir_all(directory.join("output")).unwrap();
        std::fs::write(directory.join(&image), PNG).unwrap();
        std::fs::write(directory.join("output/saved.txt"), "saved").unwrap();
        std::fs::write(directory.join("title.txt"), "My chat: part 1").unwrap();
        std::fs::write(
            directory.join("metadata.json"),
            json!({"schemaVersion":1,"sessionId":id,"cwd":rig.cwd,"createdAt":"then","model":{"profileId":"p"}}).to_string(),
        )
        .unwrap();
        let events = [
            json!({"type":"session_started"}),
            json!({"type":"prompt_prefix","messages":[{"role":"system","content":"their rules"}]}),
            json!({"type":"turn_started","messageId":"m1","content":"first",
                "attachments":[{"type":"image","path":image,"sha256":hash_of(PNG),"bytes":PNG.len(),"mimeType":"image/png","fileName":"a.png"}]}),
            json!({"type":"assistant_message","text":"answer"}),
            json!({"type":"turn_ended","status":"completed"}),
        ];
        let lines: String = events
            .into_iter()
            .enumerate()
            .map(|(at, event)| format!("{}\n", record(id, at as u64 + 1, event)))
            .collect();
        std::fs::write(directory.join("journal.jsonl"), lines).unwrap();
        directory
    }
    fn exported(rig: &Rig, id: &str) -> Value {
        document(&rig.store, &rig.cwd, id, &[]).unwrap()
    }
    fn import(rig: &Rig, document: &Value) -> Result<String, String> {
        import_bytes(&rig.store, &rig.cwd, document.to_string().as_bytes())
    }
    fn chats(rig: &Rig) -> usize {
        std::fs::read_dir(rig.store.project_directory(&rig.cwd).unwrap())
            .map_or(0, |entries| entries.count())
    }

    #[test]
    fn a_chat_goes_out_and_comes_back_as_a_new_chat() {
        let rig = rig();
        let source = seed(&rig, "source");
        let before = std::fs::read(source.join("journal.jsonl")).unwrap();
        let document = exported(&rig, "source");
        assert_eq!(document["title"], "My chat: part 1");
        assert_eq!(document["attachments"].as_object().unwrap().len(), 1);
        let text = document.to_string();
        assert!(!text.contains("saved.txt"), "saved tool output stays home");
        assert!(document.get("metadata").is_none());

        let id = import(&rig, &document).unwrap();
        assert_ne!(id, "source");
        assert_eq!(std::fs::read(source.join("journal.jsonl")).unwrap(), before);
        let records = rig.store.read(&rig.cwd, &id).unwrap();
        assert!(records.iter().all(|r| r["sessionId"] == id.as_str()));
        assert!(records
            .iter()
            .all(|r| r["event"]["type"] != "prompt_prefix"));
        assert_eq!(records.last().unwrap()["event"]["type"], "chat_imported");
        assert_eq!(
            records.last().unwrap()["event"]["sourceSessionId"],
            "source"
        );
        let directory = rig.store.directory(&rig.cwd, &id).unwrap();
        assert_eq!(
            std::fs::read_to_string(directory.join("title.txt")).unwrap(),
            "My chat: part 1"
        );
        let image = format!("images/{}.png", hash_of(PNG));
        assert_eq!(std::fs::read(directory.join(image)).unwrap(), PNG);
        assert!(!directory.join("output").exists());
        let metadata: Value =
            serde_json::from_slice(&std::fs::read(directory.join("metadata.json")).unwrap())
                .unwrap();
        assert!(metadata.get("model").is_none());
        assert_eq!(metadata["imported"]["sourceSessionId"], "source");
        assert!(
            json!(context::messages_in(&records, &directory).unwrap())
                .to_string()
                .contains("data:image/png;base64,"),
            "the provider view reads the imported image"
        );
        // Importing the same file twice makes two chats, and neither replaces the other.
        let second = import(&rig, &document).unwrap();
        assert_ne!(second, id);
        assert!(rig.store.exists(&rig.cwd, &id));
    }

    #[test]
    fn a_file_that_fails_any_check_changes_nothing() {
        let rig = rig();
        seed(&rig, "source");
        let good = exported(&rig, "source");
        let image = format!("images/{}.png", hash_of(PNG));
        let journal = good["journal"].as_str().unwrap().to_owned();
        let mut bad: Vec<Value> = Vec::new();
        for (key, value) in [
            ("format", json!("something-else")),
            ("version", json!(2)),
            ("sessionId", json!("not-the-journal's")),
            ("journal", json!("")),
            ("journal", json!(format!("{journal}{{broken\n"))),
            ("journal", json!(journal.replace("\"seq\":2", "\"seq\":1"))),
            ("title", json!("x".repeat(MAX_TITLE_BYTES + 1))),
            ("attachments", json!([])),
            ("attachments", json!({"../../escape.png": "AAAA"})),
            ("attachments", json!({(image.clone()): "not base64!"})),
            (
                "attachments",
                json!({(image.clone()): STANDARD.encode("other bytes")}),
            ),
            (
                "attachments",
                json!({(format!("images/{}.png", "0".repeat(64))): STANDARD.encode("x")}),
            ),
        ] {
            let mut document = good.clone();
            document[key] = value;
            bad.push(document);
        }
        let count = chats(&rig);
        for document in &bad {
            assert!(import(&rig, document).is_err(), "{document}");
            assert_eq!(chats(&rig), count, "{document}");
        }
        assert!(import_bytes(&rig.store, &rig.cwd, b"not json").is_err());
        assert_eq!(chats(&rig), count);
    }

    #[test]
    fn a_goal_being_worked_on_arrives_stopped() {
        let rig = rig();
        seed(&rig, "source");
        let mut document = exported(&rig, "source");
        let last = record(
            "source",
            6,
            json!({"type":"goal_set","goalId":"goal-1","objective":"finish","status":"active","turnsUsed":0}),
        );
        let journal = document["journal"].as_str().unwrap().to_owned();
        document["journal"] = json!(format!("{journal}{last}\n"));
        let id = import(&rig, &document).unwrap();
        let records = rig.store.read(&rig.cwd, &id).unwrap();
        assert!(records.iter().any(|r| r["event"]["type"] == "goal_set"));
        assert!(goal::current(&records).is_none_or(|goal| !goal.working()));
        assert!(!rig
            .store
            .directory(&rig.cwd, &id)
            .unwrap()
            .join("goal-working.json")
            .exists());
    }

    #[test]
    fn a_chat_that_holds_a_provider_key_is_not_exported() {
        let rig = rig();
        let directory = seed(&rig, "source");
        let key = "sk-very-secret-key";
        let refused =
            |rig: &Rig| document(&rig.store, &rig.cwd, "source", &[key.to_owned()]).unwrap_err();
        let mut journal = std::fs::OpenOptions::new()
            .append(true)
            .open(directory.join("journal.jsonl"))
            .unwrap();
        // In base64, as a tool that encodes what it read would have it.
        let encoded = STANDARD.encode(key);
        writeln!(
            journal,
            "{}",
            record("source", 6, json!({"type":"hook_notice","message":encoded}))
        )
        .unwrap();
        assert!(refused(&rig).contains("API key"));
        assert!(document(&rig.store, &rig.cwd, "source", &["other-key-value".into()]).is_ok());
    }

    #[test]
    fn the_suggested_name_is_a_plain_file_name() {
        let rig = rig();
        seed(&rig, "source");
        assert_eq!(
            export_file_name(&rig.store, &rig.cwd, "source"),
            "My chat_ part 1.aibridge-chat.json"
        );
    }
}
