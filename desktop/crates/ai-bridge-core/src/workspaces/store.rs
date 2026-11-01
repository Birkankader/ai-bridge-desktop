//! The workspaces file: `~/.ai-bridge/workspaces.json`.
//!
//! ```text
//! { "version": 1,
//!   "workspaces": [{ "id", "name", "mainProject", "linkedProjects": [], "readLinkedClaudeMd",
//!                    "createdAt", "hidden", "includesProjectChats"? }],
//!   "sessions": { "<sessionId>": "<workspaceId>" } }
//! ```
//!
//! New to the desktop app (the plugin had no workspaces), so there is no Node module to port; the
//! rules are those of the other stores in this crate:
//!
//! * Reading is as lenient as the project pins' is: a file that is missing, damaged or not an
//!   object reads as no workspaces, so a window always opens.
//! * *Writing* never is. Every change goes through
//!   [`update_json_file`](crate::settings::atomic_json::update_json_file), which writes through a
//!   temporary file and a rename and refuses to overwrite a file it could not parse (ARCHITECTURE
//!   section 5, rule 3). The error names the file; it is left for the user to repair or delete.
//! * The entries stay the JSON they are. A key this build does not know - at the top, in a
//!   workspace, or in the `sessions` map - goes back to the file as it came, and a workspace is
//!   changed key by key rather than rebuilt. A `workspaces` that is not a list, or a `sessions`
//!   that is not an object, is not ours to replace: the write is refused.

use super::{Workspace, WorkspaceError};
use crate::settings::atomic_json::{read_json_for_update, update_json_file, JsonRead, JsonUpdate};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `~/.ai-bridge/workspaces.json`
pub const WORKSPACES_FILE: &str = "workspaces.json";

/// The `version` a file this build creates carries.
const FORMAT_VERSION: u64 = 1;

/// What the file holds, as far as it can be read: every workspace as stored and the session map.
/// The shape of `GET_WORKSPACES` and of the `WORKSPACES_UPDATED` push.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// Each entry exactly as stored (unknown keys included). An entry that is not a workspace (no
    /// `id` or `mainProject`) stays in the file but is not listed.
    pub workspaces: Vec<Value>,
    /// `{ sessionId: workspaceId }`. A value that is not a string names no workspace and is left
    /// out.
    pub sessions: Map<String, Value>,
}

impl Snapshot {
    pub(crate) fn from_map(map: &Map<String, Value>) -> Self {
        let workspaces = match map.get("workspaces") {
            Some(Value::Array(list)) => list
                .iter()
                .filter(|entry| Workspace::from_value(entry).is_some())
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        let sessions = match map.get("sessions") {
            Some(Value::Object(sessions)) => sessions
                .iter()
                .filter(|(_, workspace)| workspace.is_string())
                .map(|(session, workspace)| (session.clone(), workspace.clone()))
                .collect(),
            _ => Map::new(),
        };
        Self {
            workspaces,
            sessions,
        }
    }

    /// `{ workspaces, sessions }`: the body of the `GET_WORKSPACES` ACK and of `WORKSPACES_UPDATED`.
    pub fn payload(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert("workspaces".into(), Value::Array(self.workspaces.clone()));
        payload.insert("sessions".into(), Value::Object(self.sessions.clone()));
        payload
    }

    /// Every workspace as a typed view, stored order.
    pub fn views(&self) -> Vec<Workspace> {
        self.workspaces
            .iter()
            .filter_map(Workspace::from_value)
            .collect()
    }

    pub fn workspace(&self, id: &str) -> Option<Workspace> {
        self.views().into_iter().find(|w| w.id == id)
    }

    /// The workspace a session is mapped to, when that workspace exists.
    pub fn workspace_of_session(&self, session_id: &str) -> Option<Workspace> {
        let id = self.sessions.get(session_id)?.as_str()?;
        self.workspace(id)
    }

    /// The sessions mapped to `workspace_id`.
    pub fn session_ids_of(&self, workspace_id: &str) -> HashSet<String> {
        self.sessions
            .iter()
            .filter(|(_, workspace)| workspace.as_str() == Some(workspace_id))
            .map(|(session, _)| session.clone())
            .collect()
    }

    /// The sessions mapped to a workspace the UI lists. They are listed under the workspace only;
    /// those of a hidden workspace (or of one that no longer exists) stay in their project's list.
    pub fn visible_session_ids(&self) -> HashSet<String> {
        let visible: HashSet<String> = self
            .views()
            .into_iter()
            .filter(|w| !w.hidden)
            .map(|w| w.id)
            .collect();
        self.sessions
            .iter()
            .filter(|(_, workspace)| workspace.as_str().is_some_and(|id| visible.contains(id)))
            .map(|(session, _)| session.clone())
            .collect()
    }
}

/// The file's content while one change is made to it. Handed to the closure of
/// [`WorkspaceStore::update`], which runs between the read and the atomic write.
pub struct Document {
    map: Map<String, Value>,
}

impl Document {
    /// Work on the workspace list and the session map together. Both are taken out of the document
    /// for the call and put back where they were, so the other keys and the order of all keys are
    /// untouched. A document that has neither gets both. An entry of the wrong type is an error
    /// (see the module comment), and nothing is written.
    pub fn with_parts<R>(
        &mut self,
        change: impl FnOnce(&mut Vec<Value>, &mut Map<String, Value>) -> Result<R, WorkspaceError>,
    ) -> Result<R, WorkspaceError> {
        let mut list = match self.map.get_mut("workspaces") {
            Some(Value::Array(list)) => std::mem::take(list),
            Some(_) => return Err(not_ours("workspaces", "a list")),
            None => Vec::new(),
        };
        let mut sessions = match self.map.get_mut("sessions") {
            Some(Value::Object(sessions)) => std::mem::take(sessions),
            Some(_) => {
                // Put the list back before giving up; the document is dropped anyway, but a
                // half-emptied one should never be readable.
                self.map.insert("workspaces".into(), Value::Array(list));
                return Err(not_ours("sessions", "an object"));
            }
            None => Map::new(),
        };
        let result = change(&mut list, &mut sessions);
        self.map.insert("workspaces".into(), Value::Array(list));
        self.map.insert("sessions".into(), Value::Object(sessions));
        result
    }
}

fn not_ours(key: &str, expected: &str) -> WorkspaceError {
    WorkspaceError(format!(
        "refusing to change {WORKSPACES_FILE}: \"{key}\" in it is not {expected}. Repair or delete the file."
    ))
}

/// The map as it is written: `version` first when the file had none, and both containers present.
fn finished(mut map: Map<String, Value>) -> Map<String, Value> {
    if !map.contains_key("version") {
        let mut with_version = Map::new();
        with_version.insert("version".into(), FORMAT_VERSION.into());
        with_version.append(&mut map);
        map = with_version;
    }
    map.entry("workspaces")
        .or_insert_with(|| Value::Array(Vec::new()));
    map.entry("sessions")
        .or_insert_with(|| Value::Object(Map::new()));
    map
}

/// What [`WorkspaceStore::update`] did.
pub struct Change<R> {
    /// What the change closure answered.
    pub value: R,
    /// Whether the file was written. A change that leaves the content as it was is not written.
    pub changed: bool,
    /// The content after the change (as it is now when `changed` is false).
    pub snapshot: Snapshot,
}

/// The workspaces file.
#[derive(Debug, Clone)]
pub struct WorkspaceStore {
    path: PathBuf,
}

impl WorkspaceStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `~/.ai-bridge/workspaces.json`
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join(WORKSPACES_FILE))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file as far as it can be read; nothing when it is absent or damaged (and a log line for
    /// the damaged one). Safe HERE because the result is only shown or consulted: the write path
    /// does not use it.
    pub async fn read(&self) -> Snapshot {
        match read_json_for_update(&self.path).await {
            JsonRead::Ok(map) => Snapshot::from_map(&map),
            JsonRead::Unreadable { reason } => {
                tracing::error!(file = %self.path.display(), %reason, "could not read the workspaces file");
                Snapshot::default()
            }
        }
    }

    /// Read, change and save atomically. `change` sees the document and answers what the caller
    /// needs; an `Err` from it, or a file that cannot be read, aborts with the file as it was. A
    /// change that leaves the content equal is not written (no new file for a no-op).
    pub async fn update<R: Send>(
        &self,
        change: impl FnOnce(&mut Document) -> Result<R, WorkspaceError> + Send,
    ) -> Result<Change<R>, WorkspaceError> {
        let mut outcome: Option<Result<Change<R>, WorkspaceError>> = None;
        let slot = &mut outcome;
        let written = update_json_file(&self.path, move |current| {
            let before = finished(current.clone());
            let mut document = Document { map: current };
            match change(&mut document) {
                Err(error) => {
                    *slot = Some(Err(error));
                    Ok(None)
                }
                Ok(value) => {
                    let after = finished(document.map);
                    let changed = after != before;
                    *slot = Some(Ok(Change {
                        value,
                        changed,
                        snapshot: Snapshot::from_map(&after),
                    }));
                    Ok(changed.then_some(after))
                }
            }
        })
        .await;
        match written {
            JsonUpdate::Error(error) => Err(WorkspaceError(error)),
            JsonUpdate::Ok => outcome.unwrap_or_else(|| {
                Err(WorkspaceError(
                    "the workspaces file was not updated".to_owned(),
                ))
            }),
        }
    }
}
