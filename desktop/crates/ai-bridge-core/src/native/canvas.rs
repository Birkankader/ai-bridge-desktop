//! The canvas of one chat: documents the built-in agent writes beside the conversation and the user
//! edits in the Canvas tab, each with the versions before it.
//!
//! `canvas.json` in the chat's own folder (`schemaVersion` 1, `documents`). A document is `{ id,
//! title, kind: "markdown" | "code" | "html", language?, content, version, createdAt, updatedAt,
//! updatedBy: "agent" | "user", seenVersion, history }`: `seenVersion` is the version the agent
//! last read or wrote, and `history` the versions before this one, oldest first, at most
//! [`MAX_HISTORY`]. The agent changes a document only from the version it last saw, so an edit
//! the user made in the tab is never written over unread: `canvas_write` and `canvas_edit` refuse
//! until `canvas_read` has shown it. The file is removed with the chat; a fork takes a copy.
//!
//! The tools run in the native runtime, like `write_plan`: they touch nothing but this file, so
//! they need no approval and plan mode has them too. Each change the agent makes is a
//! `canvas_updated` record in the journal, which the Canvas tab follows.
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::Mutex;

pub const FILE: &str = "canvas.json";
pub const WRITE: &str = "canvas_write";
pub const EDIT: &str = "canvas_edit";
pub const READ: &str = "canvas_read";
/// The longest document, in bytes.
pub const MAX_CONTENT: usize = 256 * 1024;
/// The most documents one chat keeps.
pub const MAX_DOCUMENTS: usize = 16;
/// The most earlier versions one document keeps.
pub const MAX_HISTORY: usize = 20;
const MAX_TITLE: usize = 120;
const MAX_LANGUAGE: usize = 40;
const SCHEMA: u64 = 1;
const KINDS: [&str; 3] = ["markdown", "code", "html"];

/// One read, change and write of a chat's canvas at a time in this process.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn is_tool(name: &str) -> bool {
    matches!(name, WRITE | EDIT | READ)
}

pub fn definitions() -> Vec<Value> {
    [
        (WRITE, "Write a document on the canvas, the panel beside the chat where the user reads and edits it with you. Use it when the user asks for a document, a draft, a report, a longer piece of code or an HTML page to work on together, not for changes to the project's files (use edit_file and write_file for those). Without id it starts a new document; with id it replaces that document's whole text (read it with canvas_read first if the user may have changed it). kind is markdown (the default), code (set language, such as python) or html (shown as a page). Every version is kept and the user can go back to one. Prefer canvas_edit for a change to part of a document.", json!({"title":{"type":"string","minLength":1,"maxLength":MAX_TITLE},"content":{"type":"string","maxLength":MAX_CONTENT},"kind":{"type":"string","enum":KINDS},"language":{"type":"string","maxLength":MAX_LANGUAGE},"id":{"type":"string","description":"The id of an existing canvas document to replace."}}), vec!["title","content"]),
        (EDIT, "Change part of a canvas document: old_string is exact text of the document as canvas_read last showed it, matched once unless replace_all is set, and new_string replaces it. When the user changed the document since you last read it, the edit is refused: read it again with canvas_read.", json!({"id":{"type":"string"},"old_string":{"type":"string","minLength":1},"new_string":{"type":"string"},"replace_all":{"type":"boolean"}}), vec!["id","old_string","new_string"]),
        (READ, "Read the canvas. Without id it lists this chat's canvas documents (id, title, kind, version, who changed it last); with id it gives that document's text as it is now, the user's edits included.", json!({"id":{"type":"string"}}), vec![]),
    ]
    .into_iter()
    .map(|(name, description, properties, required)| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}}))
    .collect()
}

/// What a tool call answers, and the journal record of a change.
#[derive(Debug)]
pub struct Outcome {
    pub result: Value,
    pub event: Option<Value>,
}

/// Run one canvas tool on the canvas of the chat folder `dir`.
pub fn run(dir: &Path, name: &str, args: &Value) -> Result<Outcome, String> {
    let object = args.as_object().ok_or("Tool arguments must be an object")?;
    let allowed: &[&str] = match name {
        WRITE => &["title", "content", "kind", "language", "id"],
        EDIT => &["id", "old_string", "new_string", "replace_all"],
        READ => &["id"],
        _ => return Err(format!("Unknown canvas tool: {name}")),
    };
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!(
            "Unknown tool argument `{key}` for {name}. Its arguments are: {}.",
            allowed.join(", ")
        ));
    }
    match name {
        WRITE => agent_write(dir, args),
        EDIT => agent_edit(dir, args),
        _ => agent_read(dir, args),
    }
}

fn agent_write(dir: &Path, args: &Value) -> Result<Outcome, String> {
    let title = checked_title(args["title"].as_str())?;
    let content = args["content"]
        .as_str()
        .ok_or("content must be the document's text")?;
    checked_content(content)?;
    let language = checked_language(args["language"].as_str())?;
    let kind = match args["kind"].as_str() {
        Some(kind) => checked_kind(kind)?,
        None if language.is_some() => "code".to_owned(),
        None => "markdown".to_owned(),
    };
    change(dir, |documents| {
        let document = match args["id"].as_str().filter(|id| !id.is_empty()) {
            Some(id) => {
                let document = find(documents, id)?;
                refuse_unread(document)?;
                push_version(document);
                document
            }
            None => {
                if documents.len() >= MAX_DOCUMENTS {
                    return Err(format!(
                        "A chat keeps at most {MAX_DOCUMENTS} canvas documents. Replace one with its id instead."
                    ));
                }
                let id = next_id(documents);
                let now = crate::time::iso_now();
                documents.push(json!({"id": id, "version": 0, "createdAt": now, "history": []}));
                documents.last_mut().expect("just pushed")
            }
        };
        set_body(
            document,
            &title,
            &kind,
            language.as_deref(),
            content,
            "agent",
        );
        document["seenVersion"] = document["version"].clone();
        Ok(saved(document))
    })
}

fn agent_edit(dir: &Path, args: &Value) -> Result<Outcome, String> {
    let id = args["id"]
        .as_str()
        .ok_or("id must name a canvas document")?;
    let old = args["old_string"]
        .as_str()
        .filter(|old| !old.is_empty())
        .ok_or("old_string must be text of the document")?;
    let new = args["new_string"]
        .as_str()
        .ok_or("new_string must be text")?;
    let all = args["replace_all"].as_bool().unwrap_or(false);
    change(dir, |documents| {
        let document = find(documents, id)?;
        refuse_unread(document)?;
        let content = document["content"].as_str().unwrap_or("").to_owned();
        let count = content.matches(old).count();
        if count == 0 {
            return Err(format!(
                "old_string is not in canvas document {id}. Read it again with canvas_read and copy the text exactly."
            ));
        }
        if count > 1 && !all {
            return Err(format!(
                "old_string is in canvas document {id} {count} times. Add text around it so it matches once, or set replace_all."
            ));
        }
        let changed = if all {
            content.replace(old, new)
        } else {
            content.replacen(old, new, 1)
        };
        checked_content(&changed)?;
        push_version(document);
        let title = document["title"].as_str().unwrap_or("").to_owned();
        let kind = document["kind"].as_str().unwrap_or("markdown").to_owned();
        let language = document["language"].as_str().map(str::to_owned);
        set_body(
            document,
            &title,
            &kind,
            language.as_deref(),
            &changed,
            "agent",
        );
        document["seenVersion"] = document["version"].clone();
        let mut outcome = saved(document);
        outcome.result["replacements"] = json!(if all { count } else { 1 });
        Ok(outcome)
    })
}

fn agent_read(dir: &Path, args: &Value) -> Result<Outcome, String> {
    let Some(id) = args["id"].as_str().filter(|id| !id.is_empty()) else {
        let documents = read(dir)?;
        let listed: Vec<Value> = documents
            .iter()
            .map(|document| {
                json!({
                    "id": document["id"],
                    "title": document["title"],
                    "kind": document["kind"],
                    "language": document["language"],
                    "version": document["version"],
                    "bytes": document["content"].as_str().map_or(0, str::len),
                    "updatedBy": document["updatedBy"],
                    "updatedAt": document["updatedAt"],
                    "unread": document["version"] != document["seenVersion"],
                })
            })
            .collect();
        return Ok(Outcome {
            result: json!({"documents": listed}),
            event: None,
        });
    };
    change(dir, |documents| {
        let document = find(documents, id)?;
        document["seenVersion"] = document["version"].clone();
        Ok(Outcome {
            result: json!({
                "id": document["id"],
                "title": document["title"],
                "kind": document["kind"],
                "language": document["language"],
                "version": document["version"],
                "updatedBy": document["updatedBy"],
                "content": document["content"],
            }),
            event: None,
        })
    })
}

/// The documents for the Canvas tab: each as it is stored, with its earlier versions named by
/// their number, date and author (their text stays on disk until one is restored).
pub fn list(dir: &Path) -> Result<Vec<Value>, String> {
    Ok(read(dir)?
        .into_iter()
        .map(|document| view(&document))
        .collect())
}

/// What the user saved in the Canvas tab.
#[derive(Debug, Default)]
pub struct UserSave<'a> {
    pub id: Option<&'a str>,
    pub title: Option<&'a str>,
    pub content: &'a str,
    pub kind: Option<&'a str>,
    pub language: Option<&'a str>,
    /// The version the edit started from; a document that has moved on since is not written over.
    pub base_version: Option<u64>,
}

/// Save the user's text as a new version (or a new document without `id`) and answer the document.
pub fn save(dir: &Path, request: &UserSave) -> Result<Value, String> {
    checked_content(request.content)?;
    let language = checked_language(request.language)?;
    let kind = request.kind.map(checked_kind).transpose()?;
    change(dir, |documents| {
        let document = match request.id.filter(|id| !id.is_empty()) {
            Some(id) => {
                let document = find(documents, id)?;
                if let Some(base) = request.base_version {
                    if document["version"].as_u64() != Some(base) {
                        return Err(format!(
                            "This document changed meanwhile (it is at version {}). Your text was not saved; copy it before you reload.",
                            document["version"]
                        ));
                    }
                }
                let title = match request.title {
                    Some(title) => checked_title(Some(title))?,
                    None => document["title"].as_str().unwrap_or("").to_owned(),
                };
                let kind = kind
                    .clone()
                    .unwrap_or_else(|| document["kind"].as_str().unwrap_or("markdown").to_owned());
                let language = match request.language {
                    Some(_) => language.clone(),
                    None => document["language"].as_str().map(str::to_owned),
                };
                let unchanged = document["content"] == request.content
                    && document["title"] == title.as_str()
                    && document["kind"] == kind.as_str()
                    && document["language"].as_str() == language.as_deref();
                if unchanged {
                    return Ok(view(document));
                }
                push_version(document);
                set_body(
                    document,
                    &title,
                    &kind,
                    language.as_deref(),
                    request.content,
                    "user",
                );
                document
            }
            None => {
                if documents.len() >= MAX_DOCUMENTS {
                    return Err(format!(
                        "A chat keeps at most {MAX_DOCUMENTS} canvas documents. Delete one first."
                    ));
                }
                let title = checked_title(request.title)?;
                let kind = kind.clone().unwrap_or_else(|| "markdown".into());
                let id = next_id(documents);
                let now = crate::time::iso_now();
                documents.push(json!({"id": id, "version": 0, "seenVersion": 0, "createdAt": now, "history": []}));
                let document = documents.last_mut().expect("just pushed");
                set_body(
                    document,
                    &title,
                    &kind,
                    language.as_deref(),
                    request.content,
                    "user",
                );
                document
            }
        };
        Ok(view(document))
    })
}

/// Bring an earlier version back as the newest one, so going back can itself be undone.
pub fn restore(dir: &Path, id: &str, version: u64) -> Result<Value, String> {
    change(dir, |documents| {
        let document = find(documents, id)?;
        let earlier = document["history"]
            .as_array()
            .and_then(|history| {
                history
                    .iter()
                    .find(|entry| entry["version"].as_u64() == Some(version))
            })
            .cloned()
            .ok_or("That version is no longer kept.")?;
        push_version(document);
        set_body(
            document,
            earlier["title"].as_str().unwrap_or(""),
            earlier["kind"].as_str().unwrap_or("markdown"),
            earlier["language"].as_str(),
            earlier["content"].as_str().unwrap_or(""),
            "user",
        );
        Ok(view(document))
    })
}

/// Remove one document. Removing one that is already gone is not an error.
pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    change(dir, |documents| {
        documents.retain(|document| document["id"] != id);
        Ok(())
    })
}

/// An HTML document's title, version and text, to be opened as a page in the user's browser.
pub fn html_page(dir: &Path, id: &str) -> Result<(String, u64, String), String> {
    let documents = read(dir)?;
    let document = documents
        .iter()
        .find(|document| document["id"] == id)
        .ok_or_else(|| format!("There is no canvas document {id}."))?;
    if document["kind"] != "html" {
        return Err("Only an HTML canvas document opens in the browser.".into());
    }
    Ok((
        document["title"].as_str().unwrap_or_default().to_owned(),
        document["version"].as_u64().unwrap_or_default(),
        document["content"].as_str().unwrap_or_default().to_owned(),
    ))
}

/// The file name a page is written under: its title in letters, digits and dashes, and its id.
pub fn page_file_name(title: &str, id: &str) -> String {
    let mut name = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            name.extend(c.to_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
        if name.chars().count() >= 48 {
            break;
        }
    }
    let name = name.trim_matches('-');
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if name.is_empty() {
        format!("canvas-{id}.html")
    } else {
        format!("{name}-{id}.html")
    }
}

/// A fork starts with the canvas as it is.
pub(super) fn copy_for_fork(source: &Path, target: &Path) {
    if let Ok(bytes) = std::fs::read(source.join(FILE)) {
        let _ = std::fs::write(target.join(FILE), bytes);
    }
}

fn view(document: &Value) -> Value {
    let mut view = document.as_object().cloned().unwrap_or_default();
    let history: Vec<Value> = document["history"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let mut entry = entry.as_object().cloned().unwrap_or_default();
            let bytes = entry
                .remove("content")
                .and_then(|content| content.as_str().map(str::len))
                .unwrap_or(0);
            entry.insert("bytes".into(), json!(bytes));
            Value::Object(entry)
        })
        .collect();
    view.insert("history".into(), Value::Array(history));
    Value::Object(view)
}

fn saved(document: &Value) -> Outcome {
    Outcome {
        result: json!({
            "status": "saved",
            "id": document["id"],
            "title": document["title"],
            "kind": document["kind"],
            "version": document["version"],
            "bytes": document["content"].as_str().map_or(0, str::len),
        }),
        event: Some(json!({
            "type": "canvas_updated",
            "canvasId": document["id"],
            "title": document["title"],
            "kind": document["kind"],
            "version": document["version"],
            "by": "agent",
        })),
    }
}

fn refuse_unread(document: &Value) -> Result<(), String> {
    if document["version"] != document["seenVersion"] {
        return Err(format!(
            "The user changed canvas document {} since you last read it (it is at version {}). Read it with canvas_read first, then change it.",
            document["id"].as_str().unwrap_or(""),
            document["version"]
        ));
    }
    Ok(())
}

fn find<'a>(documents: &'a mut [Value], id: &str) -> Result<&'a mut Value, String> {
    documents
        .iter_mut()
        .find(|document| document["id"] == id)
        .ok_or_else(|| {
            format!(
                "There is no canvas document {id} in this chat. canvas_read without id lists them."
            )
        })
}

fn next_id(documents: &[Value]) -> String {
    let highest = documents
        .iter()
        .filter_map(|document| {
            document["id"]
                .as_str()?
                .strip_prefix('c')?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("c{}", highest + 1)
}

/// Keep the document as it is now among its earlier versions.
fn push_version(document: &mut Value) {
    let mut entry = Map::new();
    for key in [
        "version",
        "title",
        "kind",
        "language",
        "content",
        "updatedAt",
        "updatedBy",
    ] {
        if !document[key].is_null() {
            entry.insert(key.into(), document[key].clone());
        }
    }
    if !document["history"].is_array() {
        document["history"] = json!([]);
    }
    let history = document["history"].as_array_mut().expect("an array");
    history.push(Value::Object(entry));
    if history.len() > MAX_HISTORY {
        let extra = history.len() - MAX_HISTORY;
        history.drain(..extra);
    }
}

fn set_body(
    document: &mut Value,
    title: &str,
    kind: &str,
    language: Option<&str>,
    content: &str,
    by: &str,
) {
    let version = document["version"].as_u64().unwrap_or(0) + 1;
    document["title"] = json!(title);
    document["kind"] = json!(kind);
    match language {
        Some(language) => document["language"] = json!(language),
        None => {
            if let Some(object) = document.as_object_mut() {
                object.remove("language");
            }
        }
    }
    document["content"] = json!(content);
    document["version"] = json!(version);
    document["updatedAt"] = json!(crate::time::iso_now());
    document["updatedBy"] = json!(by);
}

fn checked_title(title: Option<&str>) -> Result<String, String> {
    let title = title
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or("title must name the document")?;
    Ok(title.chars().take(MAX_TITLE).collect())
}

fn checked_content(content: &str) -> Result<(), String> {
    if content.len() > MAX_CONTENT {
        return Err(format!(
            "A canvas document may have at most {MAX_CONTENT} bytes; this one would have {}.",
            content.len()
        ));
    }
    Ok(())
}

fn checked_kind(kind: &str) -> Result<String, String> {
    if KINDS.contains(&kind) {
        Ok(kind.to_owned())
    } else {
        Err(format!("kind must be one of: {}.", KINDS.join(", ")))
    }
}

fn checked_language(language: Option<&str>) -> Result<Option<String>, String> {
    match language
        .map(str::trim)
        .filter(|language| !language.is_empty())
    {
        None => Ok(None),
        Some(language) if language.len() <= MAX_LANGUAGE => Ok(Some(language.to_owned())),
        Some(_) => Err(format!(
            "language may have at most {MAX_LANGUAGE} characters."
        )),
    }
}

fn read(dir: &Path) -> Result<Vec<Value>, String> {
    let bytes = match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("The canvas could not be read: {error}")),
    };
    let document: Value = serde_json::from_slice(&bytes).map_err(|_| {
        "The canvas file of this chat is not valid; it is left as it is.".to_owned()
    })?;
    if document["schemaVersion"].as_u64() != Some(SCHEMA) {
        return Err("The canvas of this chat was written by another version of AI Bridge; it is left as it is.".into());
    }
    Ok(document["documents"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

fn change<T>(
    dir: &Path,
    apply: impl FnOnce(&mut Vec<Value>) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut documents = read(dir)?;
    let answer = apply(&mut documents)?;
    let bytes = serde_json::to_vec(&json!({"schemaVersion": SCHEMA, "documents": documents}))
        .map_err(|error| error.to_string())?;
    atomic_write_bytes(&dir.join(FILE), &bytes, true)
        .map_err(|error| format!("The canvas could not be saved: {error}"))?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, args: Value) -> Result<Outcome, String> {
        run(dir, WRITE, &args)
    }

    #[test]
    fn the_agent_writes_edits_and_reads_a_document() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let first = write(dir, json!({"title":"Plan","content":"# Plan\n\nStep one"})).unwrap();
        assert_eq!(first.result["id"], "c1");
        assert_eq!(first.result["version"], 1);
        let event = first.event.unwrap();
        assert_eq!(event["type"], "canvas_updated");
        assert_eq!(event["kind"], "markdown");
        let edited = run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"Step one","new_string":"Step two"}),
        )
        .unwrap();
        assert_eq!(edited.result["version"], 2);
        assert_eq!(edited.result["replacements"], 1);
        let read = run(dir, READ, &json!({"id":"c1"})).unwrap();
        assert_eq!(read.result["content"], "# Plan\n\nStep two");
        assert!(read.event.is_none());
        let code = write(
            dir,
            json!({"title":"Script","content":"print(1)","language":"python"}),
        )
        .unwrap();
        assert_eq!(code.result["id"], "c2");
        assert_eq!(code.event.unwrap()["kind"], "code");
        let listed = run(dir, READ, &json!({})).unwrap();
        assert_eq!(listed.result["documents"].as_array().unwrap().len(), 2);
        // The panel sees the earlier version by its number, without its text.
        let documents = list(dir).unwrap();
        assert_eq!(documents[0]["history"][0]["version"], 1);
        assert!(documents[0]["history"][0].get("content").is_none());
        assert_eq!(
            documents[0]["history"][0]["bytes"],
            "# Plan\n\nStep one".len()
        );
    }

    #[test]
    fn the_agent_cannot_write_over_an_edit_it_has_not_read() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        write(dir, json!({"title":"Doc","content":"one"})).unwrap();
        let saved = save(
            dir,
            &UserSave {
                id: Some("c1"),
                content: "one, by the user",
                base_version: Some(1),
                ..UserSave::default()
            },
        )
        .unwrap();
        assert_eq!(saved["version"], 2);
        assert_eq!(saved["updatedBy"], "user");
        let refused = write(dir, json!({"id":"c1","title":"Doc","content":"two"})).unwrap_err();
        assert!(refused.contains("canvas_read"), "{refused}");
        assert!(run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"one","new_string":"two"})
        )
        .is_err());
        let listed = run(dir, READ, &json!({})).unwrap();
        assert_eq!(listed.result["documents"][0]["unread"], true);
        run(dir, READ, &json!({"id":"c1"})).unwrap();
        let edited = run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"one,","new_string":"two,"}),
        )
        .unwrap();
        assert_eq!(edited.result["version"], 3);
    }

    #[test]
    fn a_user_save_from_an_old_version_is_refused_and_restore_brings_one_back() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let created = save(
            dir,
            &UserSave {
                title: Some("Mine"),
                content: "a",
                ..UserSave::default()
            },
        )
        .unwrap();
        assert_eq!(created["id"], "c1");
        save(
            dir,
            &UserSave {
                id: Some("c1"),
                content: "b",
                base_version: Some(1),
                ..UserSave::default()
            },
        )
        .unwrap();
        assert!(save(
            dir,
            &UserSave {
                id: Some("c1"),
                content: "c",
                base_version: Some(1),
                ..UserSave::default()
            }
        )
        .is_err());
        // Saving the same text makes no new version.
        let same = save(
            dir,
            &UserSave {
                id: Some("c1"),
                content: "b",
                base_version: Some(2),
                ..UserSave::default()
            },
        )
        .unwrap();
        assert_eq!(same["version"], 2);
        let restored = restore(dir, "c1", 1).unwrap();
        assert_eq!(restored["version"], 3);
        assert_eq!(restored["content"], "a");
        assert_eq!(restored["history"].as_array().unwrap().len(), 2);
        delete(dir, "c1").unwrap();
        assert!(list(dir).unwrap().is_empty());
    }

    #[test]
    fn refuses_what_is_not_a_change() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        assert!(write(dir, json!({"title":" ","content":"x"})).is_err());
        assert!(write(dir, json!({"title":"t","content":"x","kind":"pdf"})).is_err());
        assert!(write(dir, json!({"title":"t","content":"x","path":"a"})).is_err());
        assert!(write(
            dir,
            json!({"title":"t","content":"x".repeat(MAX_CONTENT + 1)})
        )
        .is_err());
        write(dir, json!({"title":"t","content":"a a"})).unwrap();
        assert!(run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"a","new_string":"b"})
        )
        .unwrap_err()
        .contains("2 times"));
        assert!(run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"z","new_string":"b"})
        )
        .is_err());
        assert!(run(
            dir,
            EDIT,
            &json!({"id":"c9","old_string":"a","new_string":"b"})
        )
        .is_err());
        let all = run(
            dir,
            EDIT,
            &json!({"id":"c1","old_string":"a","new_string":"b","replace_all":true}),
        )
        .unwrap();
        assert_eq!(all.result["replacements"], 2);
    }

    #[test]
    fn keeps_a_bounded_history_and_never_replaces_a_damaged_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        write(dir, json!({"title":"t","content":"0"})).unwrap();
        for step in 1..=(MAX_HISTORY + 5) {
            write(
                dir,
                json!({"id":"c1","title":"t","content":step.to_string()}),
            )
            .unwrap();
        }
        let documents = list(dir).unwrap();
        assert_eq!(
            documents[0]["history"].as_array().unwrap().len(),
            MAX_HISTORY
        );
        std::fs::write(dir.join(FILE), b"[").unwrap();
        assert!(list(dir).is_err());
        assert!(write(dir, json!({"title":"t","content":"x"})).is_err());
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), b"[");
    }

    #[test]
    fn a_page_is_named_after_its_title_and_id() {
        assert_eq!(
            page_file_name("Landing Page (v2)!", "c3"),
            "landing-page-v2-c3.html"
        );
        assert_eq!(page_file_name("Ürün Sayfası", "c1"), "ürün-sayfası-c1.html");
        assert_eq!(page_file_name("../..", "c/1"), "canvas-c1.html");
    }
}
