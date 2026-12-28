//! Per-user state about projects, kept apart from the projects themselves.
//!
//! Ports `backend/src/core/features/projects-store.ts` and `projects-store.test.ts`.
//!
//! ```text
//! ~/.ai-bridge/projects.json
//!   { "favoritePaths": ["/Users/me/app"], "projectMeta": [{ "path": "...", "name": "...", "description": "..." }],
//!     "addedProjects": [{ "path": "...", "addedAt": "..." }], "hiddenPaths": ["..."],
//!     "projectCommands": [{ "path": "...", "commands": [{ "id": "...", "name": "...", "command": "..." }] }] }
//! ```
//!
//! Most of the project list is derived from where chats are stored (`~/.claude/projects` belongs to
//! the CLI); this file holds what the user decided ABOUT those projects, and the folders the user
//! added before they had a chat. A missing or damaged file costs the pins and the added folders, not
//! the projects that have chats. Keys written by a version that knew more than this one are kept on
//! every write.

use super::commands::{checked, ProjectCommand, MAX_COMMANDS};
use super::working_dir::is_same_working_dir;
use crate::settings::atomic_json::{read_json_for_update, update_json_file, JsonRead};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;

/// A display-only alias and/or note for one project, keyed by its working directory. Neither field
/// ever reaches the real filesystem or `~/.claude/projects`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectMetaEntry {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Drop entries that are not usable paths, and collapse duplicates. Unpinning removes matches once,
/// so two copies of one path in a hand-edited file would leave a star that needs two clicks.
pub fn normalize_favorite_paths(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    let mut paths: Vec<String> = Vec::new();
    for path in list {
        let Some(path) = path.as_str().filter(|p| !p.is_empty()) else {
            continue;
        };
        if paths.iter().any(|known| is_same_working_dir(known, path)) {
            continue;
        }
        paths.push(path.to_owned());
    }
    paths
}

fn non_blank(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Drop entries that name no usable path or carry neither field, and collapse duplicates (first
/// occurrence wins) so a damaged file cannot show two conflicting aliases for one directory.
pub fn normalize_project_meta(value: Option<&Value>) -> Vec<ProjectMetaEntry> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    let mut entries: Vec<ProjectMetaEntry> = Vec::new();
    for raw in list {
        let Some(raw) = raw.as_object() else { continue };
        let Some(path) = raw
            .get("path")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        else {
            continue;
        };
        if entries
            .iter()
            .any(|known| is_same_working_dir(&known.path, path))
        {
            continue;
        }
        let name = non_blank(raw.get("name"));
        let description = non_blank(raw.get("description"));
        if name.is_none() && description.is_none() {
            continue;
        }
        entries.push(ProjectMetaEntry {
            path: path.to_owned(),
            name,
            description,
        });
    }
    entries
}

fn meta_to_value(entries: &[ProjectMetaEntry]) -> Value {
    serde_json::to_value(entries).unwrap_or_else(|_| Value::Array(Vec::new()))
}

/// A folder the user put on the project list; it may have no chat yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedProject {
    pub path: String,
    pub added_at: String,
}

/// Drop entries that name no usable path, and collapse duplicates (first occurrence wins).
fn normalize_added_projects(value: Option<&Value>) -> Vec<AddedProject> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    let mut entries: Vec<AddedProject> = Vec::new();
    for raw in list {
        let Some(path) = raw
            .get("path")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        else {
            continue;
        };
        if entries
            .iter()
            .any(|known| is_same_working_dir(&known.path, path))
        {
            continue;
        }
        entries.push(AddedProject {
            path: path.to_owned(),
            added_at: raw
                .get("addedAt")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        });
    }
    entries
}

fn added_to_value(entries: &[AddedProject]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|entry| serde_json::json!({ "path": entry.path, "addedAt": entry.added_at }))
            .collect(),
    )
}

fn paths_to_value(paths: Vec<String>) -> Value {
    Value::Array(paths.into_iter().map(Value::String).collect())
}

/// What the user decided about chats, kept here for the same reason as the pins of projects: it is
/// a fact about the user, not about the chat, so no transcript or journal is written for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMarks {
    /// Chats the user pinned, in pinning order.
    pub pinned_sessions: Vec<String>,
    /// When each chat was last on screen.
    pub seen_sessions: Map<String, Value>,
    /// Since when activity counts as unread for a chat with no entry above. Without it every chat
    /// of the history would be unread the first time.
    pub seen_since: Option<String>,
    /// The chats the user archived, and when. Only the session rail leaves them out; nothing in the
    /// chat itself changes.
    pub archived_sessions: Map<String, Value>,
    /// Where each pinned chat is and what it was called when it was pinned
    /// (`{ workingDir, title?, workspace? }`), so the rail can list pinned chats together, above the
    /// environments, without loading every environment. Only for chats that are pinned now.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub pinned_session_places: Map<String, Value>,
}

const PLACE_TEXT_LIMIT: usize = 4096;

/// A pinned chat's place as the rail sent it, with only the fields the rail reads: a folder, and
/// optionally a title and a workspace id. `None` when there is no usable folder.
pub fn normalize_pin_place(value: &Value) -> Option<Value> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty() && text.len() <= PLACE_TEXT_LIMIT)
    };
    let mut place = Map::new();
    place.insert("workingDir".into(), text("workingDir")?.into());
    for key in ["title", "workspace"] {
        if let Some(found) = text(key) {
            place.insert(key.into(), found.into());
        }
    }
    Some(Value::Object(place))
}

/// The stored places of the chats that are pinned now.
fn normalize_pin_places(value: Option<&Value>, pinned: &[String]) -> Map<String, Value> {
    let Some(Value::Object(places)) = value else {
        return Map::new();
    };
    pinned
        .iter()
        .filter_map(|id| Some((id.clone(), normalize_pin_place(places.get(id)?)?)))
        .collect()
}

/// Drop what is not a usable id, and collapse duplicates.
fn normalize_session_ids(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    let mut ids: Vec<String> = Vec::new();
    for id in list {
        if let Some(id) = id.as_str().filter(|id| !id.is_empty()) {
            if !ids.iter().any(|known| known == id) {
                ids.push(id.to_owned());
            }
        }
    }
    ids
}

fn normalize_seen_sessions(value: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(seen)) = value else {
        return Map::new();
    };
    seen.iter()
        .filter(|(id, at)| !id.is_empty() && at.as_str().is_some_and(|at| !at.is_empty()))
        .map(|(id, at)| (id.clone(), at.clone()))
        .collect()
}

/// The same shape as the seen times: a chat id and the time it was archived.
fn normalize_archived_sessions(value: Option<&Value>) -> Map<String, Value> {
    normalize_seen_sessions(value)
}

fn session_marks_of(file: &Map<String, Value>) -> SessionMarks {
    let pinned_sessions = normalize_session_ids(file.get("pinnedSessions"));
    SessionMarks {
        pinned_session_places: normalize_pin_places(
            file.get("pinnedSessionPlaces"),
            &pinned_sessions,
        ),
        pinned_sessions,
        seen_sessions: normalize_seen_sessions(file.get("seenSessions")),
        archived_sessions: normalize_archived_sessions(file.get("archivedSessions")),
        seen_since: file
            .get("seenSince")
            .and_then(Value::as_str)
            .filter(|at| !at.is_empty())
            .map(str::to_owned),
    }
}

/// The user's commands of one folder in a `projectCommands` list.
fn commands_of(list: Option<&Value>, path: &str) -> Vec<ProjectCommand> {
    list.and_then(Value::as_array)
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| names_folder(entry, path))?
                .get("commands")?
                .as_array()
        })
        .map(|commands| {
            commands
                .iter()
                .filter_map(ProjectCommand::from_value)
                .take(MAX_COMMANDS)
                .collect()
        })
        .unwrap_or_default()
}

fn names_folder(entry: &Value, path: &str) -> bool {
    entry
        .get("path")
        .and_then(Value::as_str)
        .is_some_and(|known| is_same_working_dir(known, path))
}

/// The stored pins and aliases of one `projects.json`.
pub struct ProjectsStore<'a> {
    file: &'a Path,
}

pub struct SetFavoriteResult {
    pub ok: bool,
    pub favorite_paths: Vec<String>,
}

pub struct SetMetaResult {
    pub ok: bool,
    pub project_meta: Vec<ProjectMetaEntry>,
}

impl<'a> ProjectsStore<'a> {
    pub fn new(file: &'a Path) -> Self {
        Self { file }
    }

    /// The whole file when it reads; `None` (and a log line) when it exists but does not. Falling
    /// back to nothing is safe HERE because the result is only displayed: the picker shows an
    /// unpinned list rather than failing to open. The write path must not reuse this fallback.
    async fn read_for_display(&self) -> Option<Map<String, Value>> {
        match read_json_for_update(self.file).await {
            JsonRead::Ok(map) => Some(map),
            JsonRead::Unreadable { reason } => {
                tracing::error!(file = %self.file.display(), %reason, "could not read the projects file");
                None
            }
        }
    }

    pub async fn read_favorite_paths(&self) -> Vec<String> {
        match self.read_for_display().await {
            Some(map) => normalize_favorite_paths(map.get("favoritePaths")),
            None => Vec::new(),
        }
    }

    pub async fn read_project_meta(&self) -> Vec<ProjectMetaEntry> {
        match self.read_for_display().await {
            Some(map) => normalize_project_meta(map.get("projectMeta")),
            None => Vec::new(),
        }
    }

    pub async fn read_added_projects(&self) -> Vec<AddedProject> {
        match self.read_for_display().await {
            Some(map) => normalize_added_projects(map.get("addedProjects")),
            None => Vec::new(),
        }
    }

    pub async fn read_hidden_paths(&self) -> Vec<String> {
        match self.read_for_display().await {
            Some(map) => normalize_favorite_paths(map.get("hiddenPaths")),
            None => Vec::new(),
        }
    }

    /// The chat marks as they stand. The first read also starts the unread clock, so what happened
    /// before this release counts as read and what happens after it does not. When that cannot be
    /// written the answer has no `seenSince`, which the window reads as nothing unread yet.
    pub async fn read_session_marks(&self, now: &str) -> SessionMarks {
        let mut marks = SessionMarks::default();
        let outcome = update_json_file(self.file, |mut current| {
            marks = session_marks_of(&current);
            if marks.seen_since.is_some() {
                return Ok(None);
            }
            marks.seen_since = Some(now.to_owned());
            current.insert("seenSince".into(), now.into());
            Ok(Some(current))
        })
        .await;
        if !outcome.is_ok() {
            return match self.read_for_display().await {
                Some(map) => {
                    let mut marks = session_marks_of(&map);
                    marks.seen_since = None;
                    marks
                }
                None => SessionMarks::default(),
            };
        }
        marks
    }

    /// Pin or unpin one chat. False when the file could not be written.
    pub async fn set_session_pinned(&self, session_id: &str, pinned: bool) -> bool {
        self.set_session_pinned_at(session_id, pinned, None, None)
            .await
    }

    /// [`Self::set_session_pinned`], with where the chat is (`{ workingDir, title?, workspace? }`).
    /// A chat that is already pinned takes a new place (its title changed, or an older release
    /// pinned it without one). Unpinning forgets the place. A chat pinned now goes last, or before
    /// the pinned chat `before`, where an undo puts it back.
    pub async fn set_session_pinned_at(
        &self,
        session_id: &str,
        pinned: bool,
        place: Option<&Value>,
        before: Option<&str>,
    ) -> bool {
        let place = place.and_then(normalize_pin_place);
        update_json_file(self.file, |mut current| {
            let mut ids = normalize_session_ids(current.get("pinnedSessions"));
            let mut places = match current.get("pinnedSessionPlaces") {
                Some(Value::Object(places)) => places.clone(),
                _ => Map::new(),
            };
            let was_pinned = ids.iter().any(|id| id == session_id);
            let mut changed = was_pinned != pinned;
            if pinned {
                if !was_pinned {
                    let at = ids.iter().position(|id| Some(id.as_str()) == before);
                    ids.insert(at.unwrap_or(ids.len()), session_id.to_owned());
                }
                if let Some(place) = place {
                    if places.get(session_id) != Some(&place) {
                        places.insert(session_id.to_owned(), place);
                        changed = true;
                    }
                }
            } else {
                ids.retain(|id| id != session_id);
                changed |= places.remove(session_id).is_some();
            }
            if !changed {
                return Ok(None);
            }
            current.insert("pinnedSessions".into(), paths_to_value(ids));
            if current.contains_key("pinnedSessionPlaces") || !places.is_empty() {
                current.insert("pinnedSessionPlaces".into(), Value::Object(places));
            }
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// Remember when a chat was last on screen. False when the file could not be written.
    pub async fn set_session_seen(&self, session_id: &str, seen_at: &str) -> bool {
        update_json_file(self.file, |mut current| {
            let mut seen = normalize_seen_sessions(current.get("seenSessions"));
            if seen.get(session_id).and_then(Value::as_str) == Some(seen_at) {
                return Ok(None);
            }
            seen.insert(session_id.to_owned(), seen_at.into());
            current.insert("seenSessions".into(), Value::Object(seen));
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// Archive a chat (`Some(time it was archived)`) or bring it back (`None`). Archiving also
    /// unpins it, in the same write. A chat already in the wanted state is left alone (no write, and
    /// the time it was archived is kept). False when the file could not be written.
    pub async fn set_session_archived(&self, session_id: &str, archived_at: Option<&str>) -> bool {
        update_json_file(self.file, |mut current| {
            let mut archived = normalize_archived_sessions(current.get("archivedSessions"));
            let mut ids = normalize_session_ids(current.get("pinnedSessions"));
            let was_archived = archived.contains_key(session_id);
            match archived_at {
                Some(at) => {
                    let was_pinned = ids.iter().any(|id| id == session_id);
                    if was_archived && !was_pinned {
                        return Ok(None);
                    }
                    if !was_archived {
                        archived.insert(session_id.to_owned(), at.into());
                    }
                    ids.retain(|id| id != session_id);
                    current.insert("pinnedSessions".into(), paths_to_value(ids));
                }
                None => {
                    if !was_archived {
                        return Ok(None);
                    }
                    archived.remove(session_id);
                }
            }
            current.insert("archivedSessions".into(), Value::Object(archived));
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// The archived chats and when each was archived, read only (this never writes, so it is safe
    /// for a listing). An unreadable file means nothing is archived.
    pub async fn read_archived_sessions(&self) -> Map<String, Value> {
        match self.read_for_display().await {
            Some(map) => normalize_archived_sessions(map.get("archivedSessions")),
            None => Map::new(),
        }
    }

    /// A deleted chat leaves no mark behind. False when the file could not be written.
    pub async fn forget_session(&self, session_id: &str) -> bool {
        update_json_file(self.file, |mut current| {
            let mut ids = normalize_session_ids(current.get("pinnedSessions"));
            let mut seen = normalize_seen_sessions(current.get("seenSessions"));
            let mut archived = normalize_archived_sessions(current.get("archivedSessions"));
            let was_pinned = ids.iter().any(|id| id == session_id);
            if !was_pinned && !seen.contains_key(session_id) && !archived.contains_key(session_id) {
                return Ok(None);
            }
            ids.retain(|id| id != session_id);
            seen.remove(session_id);
            archived.remove(session_id);
            current.insert("pinnedSessions".into(), paths_to_value(ids));
            current.insert("seenSessions".into(), Value::Object(seen));
            if current.contains_key("archivedSessions") || !archived.is_empty() {
                current.insert("archivedSessions".into(), Value::Object(archived));
            }
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// Put one folder on the list and take it off the hidden list. A folder that is already on it
    /// keeps the date it was first added. False when the file could not be written.
    pub async fn add_project(&self, path: &str, added_at: &str) -> bool {
        update_json_file(self.file, |mut current| {
            let mut added = normalize_added_projects(current.get("addedProjects"));
            let hidden = normalize_favorite_paths(current.get("hiddenPaths"));
            let visible: Vec<String> = hidden
                .iter()
                .filter(|known| !is_same_working_dir(known, path))
                .cloned()
                .collect();
            let known = added
                .iter()
                .any(|entry| is_same_working_dir(&entry.path, path));
            if known && visible.len() == hidden.len() {
                return Ok(None);
            }
            if !known {
                added.push(AddedProject {
                    path: path.to_owned(),
                    added_at: added_at.to_owned(),
                });
            }
            current.insert("addedProjects".into(), added_to_value(&added));
            current.insert("hiddenPaths".into(), paths_to_value(visible));
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// Take one folder off the list: it joins the hidden list and leaves the added one. Nothing else
    /// about the folder or its chats changes. False when the file could not be written.
    pub async fn hide_project(&self, path: &str) -> bool {
        update_json_file(self.file, |mut current| {
            let added = normalize_added_projects(current.get("addedProjects"));
            let mut hidden = normalize_favorite_paths(current.get("hiddenPaths"));
            let kept: Vec<AddedProject> = added
                .iter()
                .filter(|entry| !is_same_working_dir(&entry.path, path))
                .cloned()
                .collect();
            let already = hidden.iter().any(|known| is_same_working_dir(known, path));
            if already && kept.len() == added.len() {
                return Ok(None);
            }
            if !already {
                hidden.push(path.to_owned());
            }
            current.insert("addedProjects".into(), added_to_value(&kept));
            current.insert("hiddenPaths".into(), paths_to_value(hidden));
            Ok(Some(current))
        })
        .await
        .is_ok()
    }

    /// Pin or unpin one working directory, reporting the list as it now stands.
    ///
    /// The read-modify-write goes through the strict atomic update, which refuses to write over a
    /// file it could not read (issue #386): this replaces the whole `favoritePaths` array, so an
    /// unreadable file treated as empty would turn into a wiped list of pins. Sameness is decided
    /// by [`is_same_working_dir`], not string equality: the same directory can arrive spelled
    /// differently later, which would leave a star that pins but never unpins.
    pub async fn set_favorite(&self, path: &str, favorite: bool) -> SetFavoriteResult {
        if path.is_empty() {
            return SetFavoriteResult {
                ok: true,
                favorite_paths: self.read_favorite_paths().await,
            };
        }
        let mut resulting: Vec<String> = Vec::new();
        let outcome = update_json_file(self.file, |mut current| {
            let existing = normalize_favorite_paths(current.get("favoritePaths"));
            let pinned = existing
                .iter()
                .any(|known| is_same_working_dir(known, path));
            if favorite == pinned {
                // Already in the wanted state; leave the file alone.
                resulting = existing;
                return Ok(None);
            }
            resulting = if favorite {
                let mut next = existing;
                next.push(path.to_owned());
                next
            } else {
                existing
                    .into_iter()
                    .filter(|known| !is_same_working_dir(known, path))
                    .collect()
            };
            // `current` keeps any other key a newer version of this app wrote.
            current.insert(
                "favoritePaths".into(),
                Value::Array(resulting.iter().cloned().map(Value::String).collect()),
            );
            Ok(Some(current))
        })
        .await;
        if outcome.is_ok() {
            SetFavoriteResult {
                ok: true,
                favorite_paths: resulting,
            }
        } else {
            SetFavoriteResult {
                ok: false,
                favorite_paths: self.read_favorite_paths().await,
            }
        }
    }

    /// The commands the user keeps for one folder.
    pub async fn read_commands(&self, path: &str) -> Vec<ProjectCommand> {
        match self.read_for_display().await {
            Some(map) => commands_of(map.get("projectCommands"), path),
            None => Vec::new(),
        }
    }

    /// Keep one more command for a folder, after the ones it has. Answers the folder's commands as
    /// they now stand, or why nothing was kept.
    pub async fn add_command(
        &self,
        path: &str,
        name: &str,
        command: &str,
    ) -> Result<Vec<ProjectCommand>, String> {
        let (name, command) = checked(name, command)?;
        self.change_commands(path, |commands| {
            if commands.len() >= MAX_COMMANDS {
                return Err(format!("A project keeps at most {MAX_COMMANDS} commands"));
            }
            commands.push(ProjectCommand {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.clone(),
                command: command.clone(),
            });
            Ok(())
        })
        .await
    }

    /// Forget one command of a folder. One that is gone already is not an error.
    pub async fn delete_command(
        &self,
        path: &str,
        id: &str,
    ) -> Result<Vec<ProjectCommand>, String> {
        self.change_commands(path, |commands| {
            commands.retain(|command| command.id != id);
            Ok(())
        })
        .await
    }

    async fn change_commands(
        &self,
        path: &str,
        change: impl Fn(&mut Vec<ProjectCommand>) -> Result<(), String>,
    ) -> Result<Vec<ProjectCommand>, String> {
        let mut result: Result<Vec<ProjectCommand>, String> = Ok(Vec::new());
        let outcome = update_json_file(self.file, |mut current| {
            let before = commands_of(current.get("projectCommands"), path);
            let mut commands = before.clone();
            if let Err(reason) = change(&mut commands) {
                result = Err(reason);
                return Ok(None);
            }
            result = Ok(commands.clone());
            if commands == before {
                return Ok(None);
            }
            let mut entries: Vec<Value> = match current.get("projectCommands") {
                Some(Value::Array(entries)) => entries.clone(),
                _ => Vec::new(),
            };
            entries.retain(|entry| !names_folder(entry, path));
            if !commands.is_empty() {
                entries.push(serde_json::json!({ "path": path, "commands": commands }));
            }
            current.insert("projectCommands".into(), Value::Array(entries));
            Ok(Some(current))
        })
        .await;
        if outcome.is_ok() {
            result
        } else {
            Err("The commands could not be saved".into())
        }
    }

    /// Set (or clear) one project's alias and description, reporting the full overlay as it now
    /// stands. Clearing both fields removes the entry rather than leaving an empty shell behind.
    pub async fn set_project_meta(
        &self,
        path: &str,
        name: Option<&str>,
        description: Option<&str>,
    ) -> SetMetaResult {
        if path.is_empty() {
            return SetMetaResult {
                ok: true,
                project_meta: self.read_project_meta().await,
            };
        }
        let name = name.map(str::trim).filter(|s| !s.is_empty());
        let description = description.map(str::trim).filter(|s| !s.is_empty());

        let mut resulting: Vec<ProjectMetaEntry> = Vec::new();
        let outcome = update_json_file(self.file, |mut current| {
            let existing = normalize_project_meta(current.get("projectMeta"));
            let existing_entry = existing
                .iter()
                .find(|entry| is_same_working_dir(&entry.path, path));
            let next_entry = ProjectMetaEntry {
                path: path.to_owned(),
                name: name.map(str::to_owned),
                description: description.map(str::to_owned),
            };
            let has_content = next_entry.name.is_some() || next_entry.description.is_some();
            let unchanged = if has_content {
                existing_entry.is_some_and(|e| {
                    e.name == next_entry.name && e.description == next_entry.description
                })
            } else {
                existing_entry.is_none()
            };
            if unchanged {
                resulting = existing;
                return Ok(None);
            }
            let mut without_this: Vec<ProjectMetaEntry> = existing
                .into_iter()
                .filter(|entry| !is_same_working_dir(&entry.path, path))
                .collect();
            if has_content {
                without_this.push(next_entry);
            }
            resulting = without_this;
            current.insert("projectMeta".into(), meta_to_value(&resulting));
            Ok(Some(current))
        })
        .await;
        if outcome.is_ok() {
            SetMetaResult {
                ok: true,
                project_meta: resulting,
            }
        } else {
            SetMetaResult {
                ok: false,
                project_meta: self.read_project_meta().await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".ai-bridge").join("projects.json");
        (dir, file)
    }

    fn stored(file: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    // ── commands ─────────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn commands_belong_to_their_folder_and_leave_the_rest_of_the_file_alone() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"favoritePaths":["/a"],"later":1}"#).unwrap();
        let store = ProjectsStore::new(&file);
        let one = store.add_command("/a", " Test ", "npm test").await.unwrap();
        assert_eq!((one[0].name.as_str(), one.len()), ("Test", 1));
        store.add_command("/b", "Build", "make").await.unwrap();
        let two = store.add_command("/a", "Lint", "eslint .").await.unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(store.read_commands("/b").await[0].command, "make");
        let left = store.delete_command("/a", &one[0].id).await.unwrap();
        assert_eq!(left, two[1..]);
        // Nothing left means no entry, and what the file held besides is still there.
        store.delete_command("/a", &left[0].id).await.unwrap();
        let file = stored(&file);
        assert_eq!(file["projectCommands"].as_array().unwrap().len(), 1);
        assert_eq!(
            (&file["favoritePaths"][0], &file["later"]),
            (&json!("/a"), &json!(1))
        );
    }

    #[tokio::test]
    async fn a_command_that_cannot_be_kept_is_refused_and_an_unreadable_file_is_not_written() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        assert!(store.add_command("/a", "Test", "a\nb").await.is_err());
        for index in 0..MAX_COMMANDS {
            store
                .add_command("/a", &format!("c{index}"), "x")
                .await
                .unwrap();
        }
        assert!(store.add_command("/a", "more", "x").await.is_err());
        std::fs::write(&file, "{ broken").unwrap();
        assert!(store.add_command("/a", "Test", "x").await.is_err());
        assert!(store.read_commands("/a").await.is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    }

    // ── chat marks ────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn the_first_read_starts_the_unread_clock_and_later_reads_keep_it() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        let first = store.read_session_marks("2026-11-02T10:00:00Z").await;
        assert_eq!(first.seen_since.as_deref(), Some("2026-11-02T10:00:00Z"));
        assert!(first.pinned_sessions.is_empty() && first.seen_sessions.is_empty());
        let later = store.read_session_marks("2027-01-01T00:00:00Z").await;
        assert_eq!(later.seen_since.as_deref(), Some("2026-11-02T10:00:00Z"));
    }

    #[tokio::test]
    async fn pins_and_seen_times_survive_and_a_deleted_chat_leaves_nothing() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"favoritePaths":["/a"],"future":1}"#).unwrap();
        let store = ProjectsStore::new(&file);
        assert!(store.set_session_pinned("s1", true).await);
        assert!(store.set_session_pinned("s2", true).await);
        assert!(store.set_session_pinned("s1", true).await);
        assert!(store.set_session_seen("s1", "2026-11-02T10:00:00Z").await);
        let marks = store.read_session_marks("2026-11-02T11:00:00Z").await;
        assert_eq!(marks.pinned_sessions, vec!["s1", "s2"]);
        assert_eq!(marks.seen_sessions["s1"], json!("2026-11-02T10:00:00Z"));

        assert!(store.set_session_pinned("s2", false).await);
        assert!(store.forget_session("s1").await);
        let saved = stored(&file);
        assert_eq!(saved["pinnedSessions"], json!([]));
        assert_eq!(saved["seenSessions"], json!({}));
        assert_eq!(saved["favoritePaths"], json!(["/a"]));
        assert_eq!(saved["future"], json!(1));
    }

    #[tokio::test]
    async fn a_chat_pinned_again_goes_back_before_the_one_it_stood_before() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        for id in ["s1", "s2", "s3"] {
            assert!(store.set_session_pinned(id, true).await);
        }
        assert!(store.set_session_pinned("s1", false).await);
        assert!(
            store
                .set_session_pinned_at("s1", true, None, Some("s2"))
                .await
        );
        let order = || async { store.read_session_marks("t").await.pinned_sessions };
        assert_eq!(order().await, vec!["s1", "s2", "s3"]);
        // One that is pinned keeps its turn, and after a chat that is gone there is only the end.
        assert!(
            store
                .set_session_pinned_at("s1", true, None, Some("s3"))
                .await
        );
        assert_eq!(order().await, vec!["s1", "s2", "s3"]);
        assert!(store.set_session_pinned("s1", false).await);
        assert!(
            store
                .set_session_pinned_at("s1", true, None, Some("gone"))
                .await
        );
        assert_eq!(order().await, vec!["s2", "s3", "s1"]);
    }

    #[tokio::test]
    async fn a_pinned_chat_keeps_where_it_is_until_it_is_unpinned() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        let place =
            json!({"workingDir":" /p/app ","title":"Fix login","workspace":"ws-1","other":true});
        assert!(
            store
                .set_session_pinned_at("s1", true, Some(&place), None)
                .await
        );
        assert!(store.set_session_pinned("s2", true).await);
        let marks = store.read_session_marks("t").await;
        assert_eq!(marks.pinned_sessions, vec!["s1", "s2"]);
        // Only the fields the rail reads are kept, and a chat pinned without a place has none.
        assert_eq!(
            Value::Object(marks.pinned_session_places.clone()),
            json!({"s1":{"workingDir":"/p/app","title":"Fix login","workspace":"ws-1"}})
        );
        // A chat that is already pinned takes a new title; the same place again writes nothing.
        let renamed = json!({"workingDir":"/p/app","title":"Fix the login page"});
        assert!(
            store
                .set_session_pinned_at("s1", true, Some(&renamed), None)
                .await
        );
        let before = std::fs::read(&file).unwrap();
        assert!(
            store
                .set_session_pinned_at("s1", true, Some(&renamed), None)
                .await
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(
            store.read_session_marks("t").await.pinned_session_places["s1"]["title"],
            "Fix the login page"
        );
        // A place with no folder is no place, and it does not unpin anything.
        assert!(
            store
                .set_session_pinned_at("s2", true, Some(&json!({"title":"x"})), None)
                .await
        );
        assert!(!store
            .read_session_marks("t")
            .await
            .pinned_session_places
            .contains_key("s2"));
        assert!(store.set_session_pinned("s1", false).await);
        let marks = store.read_session_marks("t").await;
        assert_eq!(marks.pinned_sessions, vec!["s2"]);
        assert!(marks.pinned_session_places.is_empty());
        assert_eq!(stored(&file)["pinnedSessionPlaces"], json!({}));
        // With no places the marks read as they always did: the key is left out.
        assert!(serde_json::to_value(&marks)
            .unwrap()
            .get("pinnedSessionPlaces")
            .is_none());
    }

    #[tokio::test]
    async fn archiving_a_chat_keeps_its_time_unpins_it_and_is_undone_by_unarchiving() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        assert!(store.set_session_pinned("s1", true).await);
        assert!(store.set_session_pinned("s2", true).await);
        assert!(
            store
                .set_session_archived("s1", Some("2026-11-05T10:00:00Z"))
                .await
        );
        let marks = store.read_session_marks("2026-11-05T11:00:00Z").await;
        assert_eq!(marks.pinned_sessions, vec!["s2"]);
        assert_eq!(marks.archived_sessions["s1"], json!("2026-11-05T10:00:00Z"));

        // Archiving again keeps the first time and writes nothing.
        let before = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert!(
            store
                .set_session_archived("s1", Some("2026-11-05T12:00:00Z"))
                .await
        );
        assert_eq!(
            store.read_archived_sessions().await["s1"],
            json!("2026-11-05T10:00:00Z")
        );
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before
        );

        assert!(store.set_session_archived("s1", None).await);
        assert!(store.read_archived_sessions().await.is_empty());
        // Unarchiving a chat that is not archived writes nothing.
        assert!(store.set_session_archived("nope", None).await);
        assert_eq!(stored(&file)["pinnedSessions"], json!(["s2"]));
    }

    #[tokio::test]
    async fn forgetting_a_chat_drops_its_archive_mark() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        assert!(store.set_session_archived("s1", Some("t")).await);
        assert!(store.set_session_archived("s2", Some("t")).await);
        assert!(store.forget_session("s1").await);
        assert_eq!(stored(&file)["archivedSessions"], json!({ "s2": "t" }));
    }

    #[tokio::test]
    async fn the_archive_of_a_damaged_file_reads_as_nothing_and_is_not_written_over_it() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{broken").unwrap();
        let store = ProjectsStore::new(&file);
        assert!(store.read_archived_sessions().await.is_empty());
        assert!(!store.set_session_archived("s1", Some("t")).await);
        assert!(!store.set_session_archived("s1", None).await);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
    }

    #[tokio::test]
    async fn marks_of_a_damaged_file_read_as_nothing_and_are_not_written_over_it() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{broken").unwrap();
        let store = ProjectsStore::new(&file);
        assert_eq!(
            store.read_session_marks("2026-11-02T10:00:00Z").await,
            SessionMarks::default()
        );
        assert!(!store.set_session_pinned("s1", true).await);
        assert!(!store.set_session_seen("s1", "2026-11-02T10:00:00Z").await);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
    }

    #[tokio::test]
    async fn stored_marks_are_read_past_junk() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            r#"{"pinnedSessions":["a","",5,"a","b"],"seenSessions":{"a":"t","b":7,"":"t"},"seenSince":"t0","archivedSessions":{"a":"t","b":7,"":"t","c":""}}"#,
        )
        .unwrap();
        let marks = ProjectsStore::new(&file).read_session_marks("t1").await;
        assert_eq!(marks.archived_sessions.len(), 1);
        assert_eq!(marks.archived_sessions["a"], json!("t"));
        assert_eq!(marks.pinned_sessions, vec!["a", "b"]);
        assert_eq!(marks.seen_sessions.len(), 1);
        assert_eq!(marks.seen_since.as_deref(), Some("t0"));
    }

    // ── favorites ─────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn reports_no_pins_when_the_file_has_never_been_written() {
        let (_dir, file) = fixture();
        assert!(ProjectsStore::new(&file)
            .read_favorite_paths()
            .await
            .is_empty());
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn reads_back_stored_pins() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"favoritePaths":["/a","/b"]}"#).unwrap();
        assert_eq!(
            ProjectsStore::new(&file).read_favorite_paths().await,
            vec!["/a", "/b"]
        );
    }

    #[tokio::test]
    async fn shows_an_unpinned_list_rather_than_failing_on_a_damaged_file() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{broken").unwrap();
        assert!(ProjectsStore::new(&file)
            .read_favorite_paths()
            .await
            .is_empty());
    }

    #[tokio::test]
    async fn creates_the_file_on_the_first_pin_and_appends_in_pinning_order() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        let first = store.set_favorite("/Users/me/app", true).await;
        assert!(first.ok);
        assert_eq!(first.favorite_paths, vec!["/Users/me/app"]);
        assert_eq!(stored(&file), json!({ "favoritePaths": ["/Users/me/app"] }));
        let second = store.set_favorite("/Users/me/other", true).await;
        assert_eq!(
            second.favorite_paths,
            vec!["/Users/me/app", "/Users/me/other"]
        );
    }

    #[tokio::test]
    async fn removes_a_pin_and_leaves_a_sibling_alone() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_favorite("/a/app", true).await;
        store.set_favorite("/a/app-two", true).await;
        let result = store.set_favorite("/a/app", false).await;
        assert!(result.ok);
        assert_eq!(result.favorite_paths, vec!["/a/app-two"]);
        assert_eq!(stored(&file), json!({ "favoritePaths": ["/a/app-two"] }));
    }

    #[tokio::test]
    async fn leaves_the_file_alone_when_the_pin_is_already_in_the_wanted_state() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_favorite("/a", true).await;
        let before = std::fs::metadata(&file).unwrap().modified().unwrap();
        let result = store.set_favorite("/a", true).await;
        assert!(result.ok && result.favorite_paths == vec!["/a"]);
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before
        );
        // and unpinning something never pinned does not create anything either
        assert!(store.set_favorite("/never", false).await.ok);
    }

    #[tokio::test]
    async fn unpins_a_windows_path_whose_case_differs_from_the_stored_spelling() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_favorite("C:\\Users\\Me\\App", true).await;
        let result = store.set_favorite("c:\\users\\me\\app", false).await;
        assert!(result.favorite_paths.is_empty());
    }

    #[tokio::test]
    async fn unpins_the_same_directory_spelled_with_the_other_separator() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_favorite("C:\\work\\app", true).await;
        assert!(store
            .set_favorite("C:/work/app", false)
            .await
            .favorite_paths
            .is_empty());
    }

    #[tokio::test]
    async fn does_not_pin_the_same_directory_twice_under_two_spellings() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_favorite("C:\\work\\app", true).await;
        let result = store.set_favorite("C:/work/app/", true).await;
        assert_eq!(result.favorite_paths, vec!["C:\\work\\app"]);
    }

    #[tokio::test]
    async fn keeps_keys_written_by_a_version_that_knew_more_than_this_one() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"folders":[{"id":1}],"favoritePaths":["/a"]}"#).unwrap();
        let store = ProjectsStore::new(&file);
        store.set_favorite("/b", true).await;
        store.set_project_meta("/b", Some("Bee"), None).await;
        let saved = stored(&file);
        assert_eq!(saved["folders"], json!([{ "id": 1 }]));
        assert_eq!(saved["favoritePaths"], json!(["/a", "/b"]));
    }

    #[tokio::test]
    async fn refuses_to_write_over_a_file_it_could_not_read() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{\"favoritePaths\":[\"/a\"]}{").unwrap();
        let store = ProjectsStore::new(&file);
        let result = store.set_favorite("/b", true).await;
        assert!(!result.ok);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "{\"favoritePaths\":[\"/a\"]}{"
        );
        // JSON that is not an object is refused too.
        std::fs::write(&file, "[\"/a\"]").unwrap();
        assert!(!store.set_favorite("/b", true).await.ok);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[\"/a\"]");
    }

    #[tokio::test]
    async fn ignores_an_empty_path_rather_than_storing_one() {
        let (_dir, file) = fixture();
        let result = ProjectsStore::new(&file).set_favorite("", true).await;
        assert!(result.ok && result.favorite_paths.is_empty());
        assert!(!file.exists());
    }

    #[test]
    fn normalize_favorite_paths_drops_junk_and_collapses_duplicates() {
        assert!(normalize_favorite_paths(None).is_empty());
        assert!(normalize_favorite_paths(Some(&json!("x"))).is_empty());
        assert_eq!(
            normalize_favorite_paths(Some(&json!(["/a", "", 5, null, "/b"]))),
            vec!["/a", "/b"]
        );
        assert_eq!(
            normalize_favorite_paths(Some(&json!(["C:\\a", "c:/A/", "/a"]))),
            vec!["C:\\a", "/a"]
        );
    }

    // ── project meta ──────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn creates_an_entry_with_just_a_name_or_just_a_description() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        let named = store.set_project_meta("/a", Some("Alpha"), None).await;
        assert!(named.ok);
        assert_eq!(
            named.project_meta,
            vec![ProjectMetaEntry {
                path: "/a".into(),
                name: Some("Alpha".into()),
                description: None
            }]
        );
        assert_eq!(
            stored(&file),
            json!({ "projectMeta": [{ "path": "/a", "name": "Alpha" }] })
        );
        let described = store.set_project_meta("/b", None, Some("Notes")).await;
        assert_eq!(described.project_meta.len(), 2);
        assert_eq!(
            stored(&file)["projectMeta"][1],
            json!({ "path": "/b", "description": "Notes" })
        );
    }

    #[tokio::test]
    async fn stores_both_fields_trimmed() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        let result = store
            .set_project_meta("/a", Some("  Alpha  "), Some("\n note \t"))
            .await;
        assert_eq!(result.project_meta[0].name.as_deref(), Some("Alpha"));
        assert_eq!(result.project_meta[0].description.as_deref(), Some("note"));
    }

    #[tokio::test]
    async fn updates_an_existing_entry_rather_than_duplicating_it() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_project_meta("/a", Some("One"), None).await;
        let result = store.set_project_meta("/a", Some("Two"), None).await;
        assert_eq!(result.project_meta.len(), 1);
        assert_eq!(result.project_meta[0].name.as_deref(), Some("Two"));
    }

    #[tokio::test]
    async fn removes_the_entry_once_both_fields_are_cleared_and_clears_one_field_at_a_time() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store
            .set_project_meta("/a", Some("Alpha"), Some("Notes"))
            .await;
        let partly = store.set_project_meta("/a", None, Some("Notes")).await;
        assert_eq!(partly.project_meta[0].name, None);
        assert_eq!(partly.project_meta[0].description.as_deref(), Some("Notes"));
        let cleared = store.set_project_meta("/a", Some("  "), Some("")).await;
        assert!(cleared.ok && cleared.project_meta.is_empty());
        assert_eq!(stored(&file)["projectMeta"], json!([]));
    }

    #[tokio::test]
    async fn leaves_other_projects_untouched() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store.set_project_meta("/a", Some("A"), None).await;
        store.set_project_meta("/b", Some("B"), None).await;
        let result = store.set_project_meta("/a", Some("A2"), None).await;
        assert_eq!(result.project_meta.len(), 2);
        assert!(result
            .project_meta
            .iter()
            .any(|e| e.path == "/b" && e.name.as_deref() == Some("B")));
    }

    #[tokio::test]
    async fn does_not_rewrite_the_file_when_nothing_changed_nor_create_one_for_a_no_op_clear() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        assert!(store.set_project_meta("/never", None, None).await.ok);
        assert!(!file.exists());
        store.set_project_meta("/a", Some("A"), None).await;
        let before = std::fs::metadata(&file).unwrap().modified().unwrap();
        store.set_project_meta("/a", Some("A"), None).await;
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before
        );
    }

    #[tokio::test]
    async fn meta_refuses_to_write_over_a_file_it_could_not_read() {
        let (_dir, file) = fixture();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{broken").unwrap();
        let result = ProjectsStore::new(&file)
            .set_project_meta("/a", Some("A"), None)
            .await;
        assert!(!result.ok && result.project_meta.is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
    }

    #[tokio::test]
    async fn matches_an_existing_entry_across_a_different_path_spelling() {
        let (_dir, file) = fixture();
        let store = ProjectsStore::new(&file);
        store
            .set_project_meta("C:\\work\\app", Some("App"), None)
            .await;
        let result = store
            .set_project_meta("c:/work/app", Some("App 2"), None)
            .await;
        assert_eq!(result.project_meta.len(), 1);
        assert_eq!(result.project_meta[0].name.as_deref(), Some("App 2"));
    }

    #[tokio::test]
    async fn an_overlay_that_was_never_written_or_is_damaged_reads_as_empty() {
        let (_dir, file) = fixture();
        assert!(ProjectsStore::new(&file)
            .read_project_meta()
            .await
            .is_empty());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "nope").unwrap();
        assert!(ProjectsStore::new(&file)
            .read_project_meta()
            .await
            .is_empty());
    }

    #[test]
    fn normalize_project_meta_drops_unusable_entries_and_keeps_the_first_duplicate() {
        let normalized = normalize_project_meta(Some(&json!([
            { "path": "/a", "name": "  A  " },
            { "name": "no path" },
            { "path": "", "name": "empty path" },
            { "path": "/b" },
            { "path": "/c", "name": "   ", "description": "" },
            { "path": "/a", "name": "dup" },
            "junk"
        ])));
        assert_eq!(
            normalized,
            vec![ProjectMetaEntry {
                path: "/a".into(),
                name: Some("A".into()),
                description: None
            }]
        );
        assert!(normalize_project_meta(Some(&json!({}))).is_empty());
    }
}
