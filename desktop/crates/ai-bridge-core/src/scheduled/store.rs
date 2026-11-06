//! Persistence for scheduled-message reservations (the "send later" engine).
//!
//! Ports `backend/src/core/features/scheduled-messages-store.ts` with its test
//! (`scheduled-messages-store.test.ts`).
//!
//! ```text
//! ~/.ai-bridge/scheduled-messages.json
//!   a map keyed by sessionId to that session's reservation array:
//!   { [sessionId: string]: ScheduledMessage[] }
//! ```
//!
//! Reservations are bound to a SESSION (not an account); a session may hold several independent
//! reservations, hence the per-session array. The file is the plugin's, byte for byte: pretty
//! printed with two spaces and a trailing newline, written through a temporary file and a rename,
//! and private to the user (0600 where the platform has that).
//!
//! The entries are kept as the JSON they are. A key this build does not know, or an entry it
//! cannot make a [`ScheduledMessage`] of, goes back to the file as it came (the original-data
//! principle); the engine skips what it cannot read and the window is shown the rest.
//!
//! # Where it differs from the Node module
//!
//! Reading is as lenient as it was: a missing, unparseable or non-object file reads as no
//! reservations, so the list never fails to open. *Writing* is not. The Node module wrote on top of
//! whatever was there, so an unparseable file was silently replaced by a one-entry file; every
//! write here goes through [`update_json_file`], which refuses to overwrite a file it could not
//! parse (ARCHITECTURE section 5, rule 3). The error says so and the file is left for the user to
//! repair or delete. That is the only difference a user can see.

use super::ScheduledMessage;
use crate::settings::atomic_json::{read_text_lossy, update_json_file, JsonUpdate};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// A store operation that could not be completed. The text is what the window shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct StoreError(pub String);

impl From<StoreError> for crate::router::HandlerError {
    fn from(error: StoreError) -> Self {
        Self(error.0)
    }
}

/// The fields of a reservation that can be edited in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patch {
    pub message: Option<String>,
    pub send_at: Option<String>,
    /// Pause (`true`) or resume (`false`) a repeating message. Read by
    /// [`crate::scheduled::Scheduler::edit_scheduled_message`], which works out the next run;
    /// [`ScheduledStore::update`] leaves it alone.
    pub paused: Option<bool>,
    /// `Some(Some(repeat))` makes the message repeat that way (or changes how); `Some(None)` makes
    /// it a one-off message (then `send_at` is its time). `None` leaves it as it is. Read by the
    /// scheduler, like `paused`.
    pub repeat: Option<Option<Value>>,
    /// The permission mode the message is sent in from now on (the window's, when it was edited).
    pub input_mode: Option<String>,
}

impl Patch {
    /// Put `message`, `sendAt` and `inputMode` into an entry.
    pub(super) fn apply_fields(&self, object: &mut Map<String, Value>) {
        if let Some(mode) = &self.input_mode {
            object.insert("inputMode".into(), mode.clone().into());
        }
        if let Some(message) = &self.message {
            object.insert("message".into(), message.clone().into());
        }
        if let Some(send_at) = &self.send_at {
            object.insert("sendAt".into(), send_at.clone().into());
        }
    }
}

/// The reservations file.
#[derive(Debug, Clone)]
pub struct ScheduledStore {
    path: PathBuf,
}

fn id_of(entry: &Value) -> Option<&str> {
    entry.get("id").and_then(Value::as_str)
}

impl ScheduledStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `~/.ai-bridge/scheduled-messages.json`
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join("scheduled-messages.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The whole store; empty when the file is absent or unparseable (`readAllSchedules`). A key
    /// whose value is not an array is not a session's list and is left out.
    pub async fn read_all(&self) -> Map<String, Value> {
        let Ok(text) = read_text_lossy(&self.path).await else {
            return Map::new();
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(all)) => all
                .into_iter()
                .filter(|(_, list)| list.is_array())
                .collect(),
            _ => Map::new(),
        }
    }

    /// One session's reservations as stored (empty when the session has none).
    pub async fn read_raw_for_session(&self, session_id: &str) -> Vec<Value> {
        match self.read_all().await.remove(session_id) {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        }
    }

    /// One session's reservations the engine can work with; an entry that is not one is skipped.
    pub async fn read_for_session(&self, session_id: &str) -> Vec<ScheduledMessage> {
        self.read_raw_for_session(session_id)
            .await
            .into_iter()
            .filter_map(|entry| match serde_json::from_value(entry) {
                Ok(message) => Some(message),
                Err(error) => {
                    tracing::warn!(session_id, %error, "skipping a scheduled message that cannot be read");
                    None
                }
            })
            .collect()
    }

    /// Append one reservation to its session's array and persist.
    pub async fn add(&self, message: &ScheduledMessage) -> Result<(), StoreError> {
        let entry = serde_json::to_value(message).map_err(|e| StoreError(e.to_string()))?;
        let session_id = message.session_id.clone();
        self.write(move |mut all| {
            match all.get_mut(&session_id) {
                Some(Value::Array(list)) => list.push(entry),
                // No list yet (a value that is not one is not a session's list and is replaced,
                // as `readAllSchedules` never passed it on).
                _ => {
                    all.insert(session_id, Value::Array(vec![entry]));
                }
            }
            Ok(Some(all))
        })
        .await
    }

    /// Patch one reservation in place (message and/or sendAt) and persist. Everything else of the
    /// entry stays as it was. The updated reservation, or `None` when the session has no
    /// reservation with that id.
    pub async fn update(
        &self,
        session_id: &str,
        id: &str,
        patch: &Patch,
    ) -> Result<Option<ScheduledMessage>, StoreError> {
        self.modify(session_id, id, |object| {
            patch.apply_fields(object);
            Ok(())
        })
        .await
    }

    /// Change one entry as the JSON object it is, and persist. `change` may add, replace and remove
    /// keys; every key it leaves alone stays as it was, one this build does not know included. An
    /// error from it abandons the write. The updated reservation, or `None` when the session has no
    /// reservation with that id (`change` is not called then).
    pub async fn modify(
        &self,
        session_id: &str,
        id: &str,
        change: impl FnOnce(&mut Map<String, Value>) -> Result<(), StoreError>,
    ) -> Result<Option<ScheduledMessage>, StoreError> {
        if !self.has_session(session_id).await {
            return Ok(None);
        }
        let mut updated: Option<Value> = None;
        let slot = &mut updated;
        self.write(|mut all| {
            let Some(Value::Array(list)) = all.get_mut(session_id) else {
                return Ok(None);
            };
            let Some(entry) = list.iter_mut().find(|entry| id_of(entry) == Some(id)) else {
                return Ok(None);
            };
            if let Some(object) = entry.as_object_mut() {
                change(object).map_err(|error| error.0)?;
            }
            *slot = Some(entry.clone());
            Ok(Some(all))
        })
        .await?;
        Ok(updated.and_then(|entry| serde_json::from_value(entry).ok()))
    }

    /// Remove one reservation by id; drops the session key when it becomes empty.
    pub async fn remove(&self, session_id: &str, id: &str) -> Result<(), StoreError> {
        if !self.has_session(session_id).await {
            return Ok(());
        }
        self.write(|mut all| {
            let Some(Value::Array(list)) = all.get_mut(session_id) else {
                return Ok(None);
            };
            let before = list.len();
            list.retain(|entry| id_of(entry) != Some(id));
            if list.len() == before {
                return Ok(None);
            }
            if list.is_empty() {
                all.shift_remove(session_id);
            }
            Ok(Some(all))
        })
        .await
    }

    /// Remove every reservation for a session (it was deleted).
    pub async fn remove_for_session(&self, session_id: &str) -> Result<(), StoreError> {
        if !self.has_session(session_id).await {
            return Ok(());
        }
        self.write(|mut all| Ok(all.shift_remove(session_id).map(|_| all)))
            .await
    }

    /// Whether the store, as far as it can be read, holds a list for the session. A write that has
    /// nothing to change is not even tried, so it cannot be refused over a file nothing is in.
    async fn has_session(&self, session_id: &str) -> bool {
        self.read_all().await.contains_key(session_id)
    }

    /// Read, change and save atomically; `Ok(None)` from `mutate` is "nothing to change".
    async fn write(
        &self,
        mutate: impl FnOnce(Map<String, Value>) -> Result<Option<Map<String, Value>>, String>,
    ) -> Result<(), StoreError> {
        match update_json_file(&self.path, mutate).await {
            JsonUpdate::Ok => {
                restrict_to_user(&self.path);
                Ok(())
            }
            JsonUpdate::Error(error) => Err(StoreError(error)),
        }
    }
}

/// 0600: the file carries no secrets, but stays user-private. NTFS ignores the mode bits, as it
/// did for the Node module.
fn restrict_to_user(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduled::kind;
    use serde_json::json;

    fn message(session_id: &str, id: &str) -> ScheduledMessage {
        message_at(session_id, id, "2030-01-01T00:00:00.000Z")
    }

    fn message_at(session_id: &str, id: &str, send_at: &str) -> ScheduledMessage {
        ScheduledMessage {
            id: id.into(),
            session_id: session_id.into(),
            send_at: send_at.into(),
            message: "continue".into(),
            kind: kind::AUTO_RESUME.into(),
            created_at: "2029-12-31T00:00:00.000Z".into(),
            panel_id: None,
            ..Default::default()
        }
    }

    fn store() -> (tempfile::TempDir, ScheduledStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = ScheduledStore::in_data_dir(&dir.path().join(".ai-bridge"));
        (dir, store)
    }

    async fn ids(store: &ScheduledStore, session_id: &str) -> Vec<String> {
        store
            .read_for_session(session_id)
            .await
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    #[tokio::test]
    async fn returns_an_empty_map_when_nothing_is_saved() {
        let (_dir, store) = store();
        assert!(store.read_all().await.is_empty());
        assert!(store.read_for_session("sess-x").await.is_empty());
    }

    #[tokio::test]
    async fn adds_and_reads_back_a_reservation_for_a_session() {
        let (_dir, store) = store();
        let msg = message("sess-a", "r1");
        store.add(&msg).await.unwrap();
        assert_eq!(store.read_for_session("sess-a").await, [msg.clone()]);
        assert_eq!(
            Value::Object(store.read_all().await),
            json!({ "sess-a": [serde_json::to_value(&msg).unwrap()] })
        );
    }

    #[tokio::test]
    async fn preserves_the_entry_structure_verbatim() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        let raw = store.read_raw_for_session("sess-a").await;
        let mut keys: Vec<&str> = raw[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["createdAt", "id", "kind", "message", "sendAt", "sessionId"]
        );
    }

    #[tokio::test]
    async fn the_file_is_the_plugins_format() {
        let (_dir, store) = store();
        let mut msg = message("sess-a", "r1");
        msg.panel_id = Some("panel-1".into());
        store.add(&msg).await.unwrap();
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert_eq!(
            text,
            "{\n  \"sess-a\": [\n    {\n      \"id\": \"r1\",\n      \"sessionId\": \"sess-a\",\n      \"sendAt\": \"2030-01-01T00:00:00.000Z\",\n      \"message\": \"continue\",\n      \"kind\": \"AUTO_RESUME\",\n      \"createdAt\": \"2029-12-31T00:00:00.000Z\",\n      \"panelId\": \"panel-1\"\n    }\n  ]\n}\n"
        );
    }

    #[tokio::test]
    async fn a_file_the_plugin_wrote_is_read_and_its_unknown_keys_survive_an_edit() {
        let (_dir, store) = store();
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(
            store.path(),
            r#"{"sess-a":[{"id":"r1","sessionId":"sess-a","sendAt":"2030-01-01T00:00:00.000Z","message":"continue","kind":"USER_SCHEDULED","createdAt":"2029-12-31T00:00:00.000Z","note":"mine"}],"other":"not a list"}"#,
        )
        .unwrap();
        assert_eq!(ids(&store, "sess-a").await, ["r1"]);
        store
            .update(
                "sess-a",
                "r1",
                &Patch {
                    message: Some("edited".into()),
                    send_at: None,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(saved["sess-a"][0]["note"], "mine");
        assert_eq!(saved["sess-a"][0]["message"], "edited");
        assert_eq!(saved["other"], "not a list", "a key that is not ours stays");
    }

    #[tokio::test]
    async fn keeps_multiple_reservations_per_session_independent() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.add(&message("sess-a", "r2")).await.unwrap();
        assert_eq!(ids(&store, "sess-a").await, ["r1", "r2"]);
    }

    #[tokio::test]
    async fn isolates_reservations_between_sessions() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.add(&message("sess-b", "r2")).await.unwrap();
        assert_eq!(ids(&store, "sess-a").await, ["r1"]);
        assert_eq!(ids(&store, "sess-b").await, ["r2"]);
    }

    #[tokio::test]
    async fn remove_removes_only_the_one_reservation_by_id() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.add(&message("sess-a", "r2")).await.unwrap();
        store.remove("sess-a", "r1").await.unwrap();
        assert_eq!(ids(&store, "sess-a").await, ["r2"]);
    }

    #[tokio::test]
    async fn remove_drops_the_session_key_when_its_last_reservation_is_removed() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.remove("sess-a", "r1").await.unwrap();
        assert!(store.read_all().await.is_empty());
    }

    #[tokio::test]
    async fn remove_for_session_clears_every_reservation_for_that_session_only() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.add(&message("sess-a", "r2")).await.unwrap();
        store.add(&message("sess-b", "r3")).await.unwrap();
        store.remove_for_session("sess-a").await.unwrap();
        assert!(store.read_for_session("sess-a").await.is_empty());
        assert_eq!(ids(&store, "sess-b").await, ["r3"]);
    }

    #[tokio::test]
    async fn removing_a_non_existent_reservation_is_a_no_op() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        store.remove("sess-a", "nope").await.unwrap();
        store.remove("sess-nope", "r1").await.unwrap();
        store.remove_for_session("sess-nope").await.unwrap();
        assert_eq!(ids(&store, "sess-a").await, ["r1"]);
    }

    #[tokio::test]
    async fn a_corrupt_file_reads_as_empty_but_is_never_overwritten() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        std::fs::write(store.path(), "{not json").unwrap();
        assert!(store.read_all().await.is_empty());
        // The Node module wrote on top of it. A file that could not be read is the user's to
        // repair: the write is refused and the file is exactly as it was.
        let refused = store.add(&message("sess-b", "r2")).await.unwrap_err();
        assert!(refused.0.contains("refusing to overwrite"), "{refused}");
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), "{not json");
        // Nothing can be removed from a file that reads as empty, so nothing is attempted.
        assert!(store.remove("sess-a", "r1").await.is_ok());
        assert!(store.remove_for_session("sess-a").await.is_ok());
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), "{not json");
    }

    #[tokio::test]
    async fn persists_to_the_scheduled_messages_file_of_the_data_directory() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        assert!(
            store.path().ends_with(".ai-bridge/scheduled-messages.json")
                || store
                    .path()
                    .ends_with(".ai-bridge\\scheduled-messages.json")
        );
        let raw: Value =
            serde_json::from_str(&std::fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(raw["sess-a"][0]["id"], "r1");
    }

    #[tokio::test]
    async fn update_patches_message_and_send_at_in_place_preserving_the_other_fields() {
        let (_dir, store) = store();
        store
            .add(&message_at("sess-a", "r1", "2030-01-01T00:00:00.000Z"))
            .await
            .unwrap();
        let updated = store
            .update(
                "sess-a",
                "r1",
                &Patch {
                    message: Some("edited".into()),
                    send_at: Some("2031-02-02T02:02:00.000Z".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                updated.id.as_str(),
                updated.message.as_str(),
                updated.send_at.as_str(),
                updated.kind.as_str()
            ),
            (
                "r1",
                "edited",
                "2031-02-02T02:02:00.000Z",
                kind::AUTO_RESUME
            )
        );
        let [row] = store.read_for_session("sess-a").await.try_into().unwrap();
        assert_eq!(row.message, "edited");
        assert_eq!(row.send_at, "2031-02-02T02:02:00.000Z");
    }

    #[tokio::test]
    async fn update_returns_none_for_an_unknown_id_or_session() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        let patch = Patch {
            message: Some("x".into()),
            send_at: None,
            ..Default::default()
        };
        assert_eq!(store.update("sess-a", "nope", &patch).await.unwrap(), None);
        assert_eq!(store.update("sess-nope", "r1", &patch).await.unwrap(), None);
        // The original is untouched.
        assert_eq!(
            store.read_for_session("sess-a").await[0].message,
            "continue"
        );
    }

    #[tokio::test]
    async fn modify_changes_the_entry_as_json_and_keeps_every_key_it_leaves_alone() {
        let (_dir, store) = store();
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(
            store.path(),
            r#"{"sess-a":[{"id":"r1","sessionId":"sess-a","sendAt":"2030-01-01T00:00:00.000Z","message":"continue","kind":"USER_SCHEDULED","createdAt":"","note":"mine","paused":true}]}"#,
        )
        .unwrap();

        let updated = store
            .modify("sess-a", "r1", |object| {
                object.remove("paused");
                object.insert("lastStatus".into(), "sent".into());
                Ok(())
            })
            .await
            .unwrap()
            .unwrap();

        assert_eq!(updated.paused, None);
        assert_eq!(updated.last_status.as_deref(), Some("sent"));
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(store.path()).unwrap()).unwrap();
        assert!(saved["sess-a"][0].get("paused").is_none());
        assert_eq!(saved["sess-a"][0]["lastStatus"], "sent");
        assert_eq!(saved["sess-a"][0]["note"], "mine");
    }

    #[tokio::test]
    async fn modify_returns_none_for_an_unknown_id_or_session_and_an_error_writes_nothing() {
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        let before = std::fs::read_to_string(store.path()).unwrap();

        let unknown = store
            .modify("sess-a", "nope", |_| panic!("not called"))
            .await
            .unwrap();
        assert_eq!(unknown, None);
        let no_session = store
            .modify("sess-nope", "r1", |_| panic!("not called"))
            .await
            .unwrap();
        assert_eq!(no_session, None);

        let refused = store
            .modify("sess-a", "r1", |object| {
                object.insert("message".into(), "changed".into());
                Err(StoreError("no".into()))
            })
            .await
            .unwrap_err();
        assert_eq!(refused.0, "no");
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), before);
    }

    #[tokio::test]
    async fn a_repeating_entry_is_stored_with_its_repeat_and_keeps_its_unknown_repeat_keys() {
        let (_dir, store) = store();
        let repeating = ScheduledMessage {
            repeat: serde_json::from_value(json!({
                "frequency": "daily", "time": "09:00", "timeZone": "UTC", "later": 1
            }))
            .ok(),
            paused: Some(true),
            paused_reason: Some("failures".into()),
            last_run_at: Some("2029-12-31T09:00:00.000Z".into()),
            last_status: Some("notSent".into()),
            consecutive_failures: Some(3),
            ..message("sess-a", "r1")
        };
        store.add(&repeating).await.unwrap();
        let raw = store.read_raw_for_session("sess-a").await;
        assert_eq!(raw[0]["repeat"]["later"], 1);
        assert_eq!(raw[0]["consecutiveFailures"], 3);
        assert_eq!(store.read_for_session("sess-a").await, [repeating]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_file_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, store) = store();
        store.add(&message("sess-a", "r1")).await.unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
