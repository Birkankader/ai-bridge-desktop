//! Bookmarks and notes on messages of a conversation.
//!
//! Ports `backend/src/core/features/conversation-annotations.ts` and its tests
//! (`conversation-annotations.test.ts`). The annotations are the user's own and are kept apart
//! from Claude's transcripts, which are never rewritten: `~/.ai-bridge/conversation-annotations.json`
//! is one JSON object whose keys are `JSON.stringify([workingDir, sessionId, messageUuid])` and
//! whose values are the annotation objects. The file keeps exactly that format, so the notes a
//! user wrote in the plugin are the notes the desktop app shows.
//!
//! A file that exists and cannot be read is never overwritten (the shared atomic JSON rule), and
//! the entries come back to the window as they were stored, extra keys included.

use crate::sessions::js::{js_len, js_trim};
use crate::settings::atomic_json::{read_text_lossy, update_json_file, JsonUpdate};
use serde_json::{json, Map, Value};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const MAX_ANNOTATIONS: usize = 5000;
const MAX_NOTE_LENGTH: usize = 4000;
const MAX_WORKING_DIR_LENGTH: usize = 4096;

/// Why an annotation call failed. The text is what the window shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct AnnotationError(pub String);

impl AnnotationError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl From<AnnotationError> for crate::router::HandlerError {
    fn from(error: AnnotationError) -> Self {
        Self(error.0)
    }
}

/// `ConversationAnnotationPage`
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationPage {
    pub annotations: Vec<Value>,
    pub next_offset: Option<usize>,
}

impl AnnotationPage {
    /// The page as ACK fields.
    pub fn to_fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("annotations".into(), Value::Array(self.annotations.clone()));
        fields.insert(
            "nextOffset".into(),
            self.next_offset.map_or(Value::Null, |offset| json!(offset)),
        );
        fields
    }
}

/// What `GET_CONVERSATION_ANNOTATIONS` filters and pages by.
#[derive(Debug, Clone, Default)]
pub struct AnnotationQuery {
    pub working_dir: Option<String>,
    pub session_id: Option<String>,
    pub message_uuid: Option<String>,
    pub offset: Option<f64>,
    pub limit: Option<f64>,
}

/// `^[a-zA-Z0-9_-]{1,160}$`
fn is_safe_id(text: &str) -> bool {
    crate::search::entry::is_safe_id(text)
}

/// `validateConversationTarget`: a message is named by a safe session id, a safe message uuid and
/// a plausible working directory.
fn is_valid_target(value: &Value) -> bool {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let (Some(session_id), Some(message_uuid), Some(working_dir)) =
        (text("sessionId"), text("messageUuid"), text("workingDir"))
    else {
        return false;
    };
    is_safe_id(session_id)
        && is_safe_id(message_uuid)
        && !working_dir.is_empty()
        && js_len(working_dir) <= MAX_WORKING_DIR_LENGTH
        && !working_dir.contains('\0')
}

fn annotation_key(working_dir: &str, session_id: &str, message_uuid: &str) -> String {
    json!([working_dir, session_id, message_uuid]).to_string()
}

/// `value[key]` when it is exactly the string `wanted`, or no filter was given. An empty filter
/// string is no filter (`!options.workingDir`).
fn matches(value: &Value, key: &str, wanted: Option<&str>) -> bool {
    match wanted.filter(|wanted| !wanted.is_empty()) {
        None => true,
        Some(wanted) => value.get(key).and_then(Value::as_str) == Some(wanted),
    }
}

/// `Math.floor` of a JSON number as a count, never below `min`.
fn count(value: Option<f64>, default: f64, min: f64, max: f64) -> usize {
    let number = value.filter(|n| n.is_finite()).unwrap_or(default).floor();
    number.clamp(min, max) as usize
}

/// The annotation file.
#[derive(Debug, Clone)]
pub struct ConversationAnnotationStore {
    path: PathBuf,
}

impl ConversationAnnotationStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `~/.ai-bridge/conversation-annotations.json`
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join("conversation-annotations.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The annotations that match, newest first, one page of them.
    pub async fn list(&self, query: &AnnotationQuery) -> Result<AnnotationPage, AnnotationError> {
        let unreadable = || AnnotationError::new("Could not read saved bookmarks and notes");
        let text = match read_text_lossy(&self.path).await {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(AnnotationPage {
                    annotations: Vec::new(),
                    next_offset: None,
                })
            }
            Err(_) => return Err(unreadable()),
        };
        let data: Value = serde_json::from_str(&text).map_err(|_| unreadable())?;
        let Value::Object(data) = data else {
            return Err(AnnotationError::new("Invalid annotation file"));
        };
        let mut entries: Vec<&Value> = data
            .values()
            .filter(|value| {
                is_valid_target(value)
                    && value.get("note").is_some_and(Value::is_string)
                    && value.get("bookmarked").is_some_and(Value::is_boolean)
                    && value.get("updatedAt").is_some_and(Value::is_string)
                    && matches(value, "workingDir", query.working_dir.as_deref())
                    && matches(value, "sessionId", query.session_id.as_deref())
                    && matches(value, "messageUuid", query.message_uuid.as_deref())
            })
            .collect();
        // `b.updatedAt.localeCompare(a.updatedAt)`; the timestamps are ISO strings, which order
        // the same by code point.
        fn updated(value: &Value) -> &str {
            value.get("updatedAt").and_then(Value::as_str).unwrap_or("")
        }
        entries.sort_by(|a, b| updated(b).cmp(updated(a)));
        let offset = count(query.offset, 0.0, 0.0, usize::MAX as f64);
        let limit = count(query.limit, 50.0, 1.0, 100.0);
        let annotations: Vec<Value> = entries
            .iter()
            .skip(offset)
            .take(limit)
            .map(|value| (*value).clone())
            .collect();
        let next = offset.saturating_add(limit);
        Ok(AnnotationPage {
            annotations,
            next_offset: (next < entries.len()).then_some(next),
        })
    }

    /// Save the bookmark and note of a message, or forget it when both are empty. Returns the
    /// stored annotation, or `None` when it was removed.
    ///
    /// `value` is the `SAVE_CONVERSATION_ANNOTATION` payload.
    pub async fn save(&self, value: &Value) -> Result<Option<Value>, AnnotationError> {
        if !is_valid_target(value) {
            return Err(AnnotationError::new("Invalid conversation target"));
        }
        let (Some(note), Some(bookmarked)) = (
            value.get("note").and_then(Value::as_str),
            value.get("bookmarked").and_then(Value::as_bool),
        ) else {
            return Err(AnnotationError::new(
                "A note may contain at most 4000 characters",
            ));
        };
        if js_len(note) > MAX_NOTE_LENGTH {
            return Err(AnnotationError::new(
                "A note may contain at most 4000 characters",
            ));
        }
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
        let key = annotation_key(text("workingDir"), text("sessionId"), text("messageUuid"));
        let note = js_trim(note).to_owned();
        let remove = !bookmarked && note.is_empty();
        let annotation = json!({
            "workingDir": text("workingDir"),
            "sessionId": text("sessionId"),
            "messageUuid": text("messageUuid"),
            "bookmarked": bookmarked,
            "note": note,
            "updatedAt": crate::time::iso_now(),
        });

        let stored = annotation.clone();
        let outcome = update_json_file(&self.path, move |mut current| {
            if remove {
                current.shift_remove(&key);
                return Ok(Some(current));
            }
            if !current.contains_key(&key) && current.len() >= MAX_ANNOTATIONS {
                return Err("Bookmark limit reached; remove an old bookmark first".to_owned());
            }
            current.insert(key, stored);
            Ok(Some(current))
        })
        .await;
        match outcome {
            JsonUpdate::Ok => Ok((!remove).then_some(annotation)),
            JsonUpdate::Error(error) => Err(AnnotationError::new(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Value {
        json!({ "workingDir": "/work", "sessionId": "session-a", "messageUuid": "message-a" })
    }

    fn with(base: Value, extra: Value) -> Value {
        let mut merged = base.as_object().cloned().unwrap();
        merged.extend(extra.as_object().cloned().unwrap());
        Value::Object(merged)
    }

    fn save_args(extra: Value) -> Value {
        with(target(), extra)
    }

    fn store(dir: &tempfile::TempDir) -> ConversationAnnotationStore {
        ConversationAnnotationStore::new(dir.path().join("annotations.json"))
    }

    #[tokio::test]
    async fn persists_bookmarks_and_decisions_across_store_instances_without_touching_the_transcript(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let transcript = dir.path().join("session-a.jsonl");
        std::fs::write(&transcript, "original Claude content").unwrap();
        store(&dir)
            .save(&save_args(
                json!({ "bookmarked": true, "note": " Use the local cache " }),
            ))
            .await
            .unwrap();
        let page = store(&dir).list(&AnnotationQuery::default()).await.unwrap();
        let first = &page.annotations[0];
        assert_eq!(first["workingDir"], "/work");
        assert_eq!(first["sessionId"], "session-a");
        assert_eq!(first["messageUuid"], "message-a");
        assert_eq!(first["bookmarked"], true);
        assert_eq!(first["note"], "Use the local cache");
        assert_eq!(
            std::fs::read_to_string(&transcript).unwrap(),
            "original Claude content"
        );
    }

    #[tokio::test]
    async fn serializes_concurrent_changes_and_supports_exact_message_lookup_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let other = with(
            save_args(json!({ "bookmarked": false, "note": "two" })),
            json!({ "messageUuid": "message-b" }),
        );
        let first = save_args(json!({ "bookmarked": true, "note": "one" }));
        let (one, two) = tokio::join!(store.save(&first), store.save(&other));
        one.unwrap();
        two.unwrap();

        let paged = store
            .list(&AnnotationQuery {
                limit: Some(1.0),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(paged.next_offset, Some(1));
        assert_eq!(paged.annotations.len(), 1);
        let exact = store
            .list(&AnnotationQuery {
                message_uuid: Some("message-b".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(exact.annotations[0]["note"], "two");

        store
            .save(&save_args(json!({ "bookmarked": false, "note": "" })))
            .await
            .unwrap();
        let rest = store.list(&AnnotationQuery::default()).await.unwrap();
        assert_eq!(rest.annotations.len(), 1);
        assert_eq!(rest.annotations[0]["messageUuid"], "message-b");
    }

    #[tokio::test]
    async fn rejects_traversal_identifiers_and_oversized_notes() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let error = |extra: Value| {
            let store = store.clone();
            async move { store.save(&save_args(extra)).await.unwrap_err().0 }
        };
        assert!(
            error(json!({ "sessionId": "../../outside", "bookmarked": true, "note": "" }))
                .await
                .contains("Invalid")
        );
        assert!(
            error(json!({ "messageUuid": null, "bookmarked": true, "note": "" }))
                .await
                .contains("Invalid")
        );
        assert!(
            error(json!({ "bookmarked": true, "note": "x".repeat(4001) }))
                .await
                .contains("4000")
        );
        assert!(!store.path().exists());
    }

    #[tokio::test]
    async fn refuses_to_overwrite_unreadable_annotation_data() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        std::fs::write(store.path(), "{damaged").unwrap();
        let error = store
            .save(&save_args(
                json!({ "bookmarked": true, "note": "decision" }),
            ))
            .await
            .unwrap_err();
        assert!(error.0.contains("refusing to overwrite"), "{error}");
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), "{damaged");
        // Reading it is an answer of its own.
        assert_eq!(
            store.list(&AnnotationQuery::default()).await.unwrap_err().0,
            "Could not read saved bookmarks and notes"
        );
    }

    #[tokio::test]
    async fn a_missing_file_is_an_empty_page_and_a_non_object_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let page = store.list(&AnnotationQuery::default()).await.unwrap();
        assert!(page.annotations.is_empty());
        assert_eq!(page.next_offset, None);
        std::fs::write(store.path(), "[1]").unwrap();
        assert_eq!(
            store.list(&AnnotationQuery::default()).await.unwrap_err().0,
            "Invalid annotation file"
        );
    }

    #[tokio::test]
    async fn saves_a_new_annotation_with_the_node_file_format() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let saved = store
            .save(&save_args(json!({ "bookmarked": true, "note": "" })))
            .await
            .unwrap()
            .unwrap();
        assert!(saved["updatedAt"].as_str().unwrap().ends_with('Z'));
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.ends_with("}\n"), "{text}");
        let file: Value = serde_json::from_str(&text).unwrap();
        let key = r#"["/work","session-a","message-a"]"#;
        assert_eq!(file[key], saved);
        // The keys come in the order the Node object had them.
        let keys: Vec<&String> = saved.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "workingDir",
                "sessionId",
                "messageUuid",
                "bookmarked",
                "note",
                "updatedAt"
            ]
        );
        // Removing a thing that is not there still answers `null`.
        let removed = store
            .save(&with(
                target(),
                json!({ "messageUuid": "other", "bookmarked": false, "note": "  " }),
            ))
            .await
            .unwrap();
        assert_eq!(removed, None);
    }

    #[tokio::test]
    async fn lists_newest_first_filters_by_session_and_working_directory_and_pages() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let entry = |uuid: &str, session: &str, dir_name: &str, at: &str| {
            json!({ "workingDir": dir_name, "sessionId": session, "messageUuid": uuid,
                    "bookmarked": true, "note": "", "updatedAt": at, "extra": uuid })
        };
        let mut file = Map::new();
        for (key, value) in [
            ("a", entry("m1", "s1", "/work", "2026-01-01T00:00:00.000Z")),
            ("b", entry("m2", "s1", "/work", "2026-03-01T00:00:00.000Z")),
            ("c", entry("m3", "s2", "/other", "2026-02-01T00:00:00.000Z")),
            // Not a usable annotation: no note.
            (
                "d",
                json!({ "workingDir": "/work", "sessionId": "s1", "messageUuid": "m4" }),
            ),
            ("e", json!("text")),
        ] {
            file.insert(key.into(), value);
        }
        std::fs::write(store.path(), Value::Object(file).to_string()).unwrap();

        let all = store.list(&AnnotationQuery::default()).await.unwrap();
        let order: Vec<&str> = all
            .annotations
            .iter()
            .map(|a| a["messageUuid"].as_str().unwrap())
            .collect();
        assert_eq!(order, ["m2", "m3", "m1"]);
        // The entry is returned as it was stored.
        assert_eq!(all.annotations[0]["extra"], "m2");

        let in_work = store
            .list(&AnnotationQuery {
                working_dir: Some("/work".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(in_work.annotations.len(), 2);
        let none = store
            .list(&AnnotationQuery {
                session_id: Some("s9".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(none.annotations.is_empty());
        // An empty filter is no filter.
        let unfiltered = store
            .list(&AnnotationQuery {
                session_id: Some(String::new()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(unfiltered.annotations.len(), 3);

        let second = store
            .list(&AnnotationQuery {
                offset: Some(2.0),
                limit: Some(2.0),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(second.annotations.len(), 1);
        assert_eq!(second.next_offset, None);
        let first = store
            .list(&AnnotationQuery {
                limit: Some(2.0),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(first.next_offset, Some(2));
        // Limits are clamped to 1..=100 and offsets to zero.
        let clamped = store
            .list(&AnnotationQuery {
                offset: Some(-5.0),
                limit: Some(0.0),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(clamped.annotations.len(), 1);
        assert_eq!(clamped.next_offset, Some(1));
    }

    #[tokio::test]
    async fn the_bookmark_limit_leaves_existing_entries_editable() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let mut file = Map::new();
        for index in 0..MAX_ANNOTATIONS {
            file.insert(format!("k{index}"), json!({}));
        }
        let key = r#"["/work","session-a","message-a"]"#.to_owned();
        file.insert(key, json!({}));
        file.shift_remove("k0");
        std::fs::write(store.path(), Value::Object(file).to_string()).unwrap();
        // Full: a new one is refused, the one already there is replaced.
        let refused = store
            .save(&with(
                target(),
                json!({ "messageUuid": "new", "bookmarked": true, "note": "" }),
            ))
            .await
            .unwrap_err();
        assert_eq!(
            refused.0,
            "Bookmark limit reached; remove an old bookmark first"
        );
        store
            .save(&save_args(json!({ "bookmarked": true, "note": "kept" })))
            .await
            .unwrap();
    }

    #[test]
    fn a_target_needs_safe_ids_and_a_sane_directory() {
        assert!(is_valid_target(&target()));
        for bad in [
            json!(null),
            json!({ "workingDir": "", "sessionId": "s", "messageUuid": "m" }),
            json!({ "workingDir": "/w\u{0}", "sessionId": "s", "messageUuid": "m" }),
            json!({ "workingDir": "x".repeat(4097), "sessionId": "s", "messageUuid": "m" }),
            json!({ "workingDir": "/w", "sessionId": "s/..", "messageUuid": "m" }),
            json!({ "workingDir": "/w", "sessionId": "s" }),
            json!({ "workingDir": 4, "sessionId": "s", "messageUuid": "m" }),
        ] {
            assert!(!is_valid_target(&bad), "{bad}");
        }
    }
}
