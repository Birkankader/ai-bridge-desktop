//! Workspaces: one main project plus linked projects, driven as one chat (ARCHITECTURE sections 8
//! and 9.4; the model is in `docs/desktop/design/workspaces-brief.md`).
//!
//! The CLI equivalent of a workspace chat is `cd <main project>; claude --add-dir <linked>...`,
//! with `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1` when "read linked CLAUDE.md" is on. The
//! chat's working directory is the main project (its transcripts live there), which is why the main
//! project never changes; the linked projects can.
//!
//! | Module | What |
//! |---|---|
//! | [`store`] | `~/.ai-bridge/workspaces.json`: atomic writes, unknown keys kept, a file that cannot be read is never overwritten |
//! | [`git`] | the branch and changed-file count of a project (`GET_GIT_STATE`) |
//! | [`tidy`] | the start-up tidy: sessions that have no transcript, and hidden workspaces with no session |
//! | this file | [`WorkspaceService`]: create, update, delete, link a project, map a session; the launch plan the chat driver reads |
//!
//! Every change is followed by a `WORKSPACES_UPDATED` push to all windows, with the same
//! `{ workspaces, sessions }` body as `GET_WORKSPACES`. The chat driver does not need to be told
//! that a list changed: it reads the stored mapping whenever it launches or re-checks a session's
//! CLI ([`WorkspaceService::launch_for`]), and the launch plan is part of the CLI's launch
//! fingerprint, so a changed list restarts the CLI with `--resume` at the next message the way a
//! changed permission mode does.

pub mod git;
pub mod store;
#[cfg(test)]
mod tests;
pub mod tidy;

pub use git::{git_state, GitState};
pub use store::{Document, Snapshot, WorkspaceStore, WORKSPACES_FILE};
pub use tidy::{tidy_at_start, Tidied};

use crate::chat::argv::{add_dir_args, LINKED_CLAUDE_MD_ENV};
use crate::projects::working_dir::{is_same_working_dir, working_dir_name};
use crate::protocol::{Envelope, MessageType};
use crate::router::{HandlerError, Sink};
use crate::time::iso_now;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// A workspace operation that was refused. The text is what the window shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct WorkspaceError(pub String);

impl From<WorkspaceError> for HandlerError {
    fn from(error: WorkspaceError) -> Self {
        Self(error.0)
    }
}

impl From<&str> for WorkspaceError {
    fn from(message: &str) -> Self {
        Self(message.to_owned())
    }
}

/// One stored workspace, read the way the webview reads it: only an `id` and a `mainProject` are
/// required, and everything else gets a safe value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub main_project: String,
    pub linked_projects: Vec<String>,
    pub read_linked_claude_md: bool,
    pub created_at: String,
    pub hidden: bool,
    /// This workspace IS its main project from now on, as the sidebar's environment: every chat of
    /// the main project that is not in another listed workspace is listed here too, and joins it at
    /// its next send. Absent in every workspace made another way, and once the user opens the
    /// folder on its own again ([`WorkspaceChanges::includes_project_chats`]).
    pub includes_project_chats: bool,
}

impl Workspace {
    /// The workspace an entry of the file stands for, or `None` for an entry that is not one.
    pub fn from_value(entry: &Value) -> Option<Self> {
        let entry = entry.as_object()?;
        let text = |key: &str| entry.get(key).and_then(Value::as_str);
        let id = text("id").filter(|id| !id.is_empty())?;
        let main_project = text("mainProject").filter(|path| !path.is_empty())?;
        Some(Self {
            id: id.to_owned(),
            name: text("name").unwrap_or_default().to_owned(),
            main_project: main_project.to_owned(),
            linked_projects: entry
                .get("linkedProjects")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            // Only an explicit `false` turns it off, as in the webview.
            read_linked_claude_md: entry.get("readLinkedClaudeMd") != Some(&Value::Bool(false)),
            created_at: text("createdAt").unwrap_or_default().to_owned(),
            hidden: entry.get("hidden") == Some(&Value::Bool(true)),
            includes_project_chats: entry.get("includesProjectChats") == Some(&Value::Bool(true)),
        })
    }
}

/// What a chat's CLI is started with because its session belongs to a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceLaunch {
    pub workspace_id: String,
    /// One `--add-dir` each, in the workspace's order.
    pub linked_projects: Vec<String>,
    pub read_linked_claude_md: bool,
}

impl WorkspaceLaunch {
    /// `--add-dir <path>` per linked project.
    pub fn args(&self) -> Vec<String> {
        add_dir_args(&self.linked_projects)
    }

    /// The variables the CLI is started with besides the user's own.
    pub fn env(&self) -> Vec<(String, String)> {
        if self.read_linked_claude_md {
            vec![(LINKED_CLAUDE_MD_ENV.to_owned(), "1".to_owned())]
        } else {
            Vec::new()
        }
    }

    /// What decides whether a live CLI still matches the workspace: the list and the switch. The
    /// workspace's id is not part of it - two workspaces that launch alike need no restart between
    /// them. Added to the CLI's launch fingerprint, and only for a session that has a workspace,
    /// so the fingerprint of every other session is what it always was.
    pub fn fingerprint(&self) -> Value {
        json!({ "workspace": { "addDirs": self.linked_projects, "linkedClaudeMd": self.read_linked_claude_md } })
    }
}

/// `CREATE_WORKSPACE`
#[derive(Debug, Clone)]
pub struct NewWorkspace {
    pub name: String,
    pub main_project: String,
    pub linked_projects: Vec<String>,
    /// Default true.
    pub read_linked_claude_md: Option<bool>,
    /// See [`Workspace::includes_project_chats`]. A main project can have one such workspace.
    pub includes_project_chats: bool,
}

/// `UPDATE_WORKSPACE`: only what is given changes.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceChanges {
    pub id: String,
    pub name: Option<String>,
    /// Not changeable; a value that differs from the stored one is refused.
    pub main_project: Option<String>,
    pub linked_projects: Option<Vec<String>>,
    pub read_linked_claude_md: Option<bool>,
    /// See [`Workspace::includes_project_chats`]. Off, the folder is an environment of its own
    /// again: the workspace keeps the chats mapped to it, and the folder's other chats go back to
    /// the folder. On is refused while another workspace includes the same folder's chats.
    pub includes_project_chats: Option<bool>,
}

/// `LINK_PROJECT`
#[derive(Debug, Clone)]
pub struct LinkRequest {
    pub session_id: String,
    pub working_dir: String,
    pub project: String,
    pub save_as_workspace: bool,
    pub name: Option<String>,
}

fn refuse<T>(message: impl Into<String>) -> Result<T, WorkspaceError> {
    Err(WorkspaceError(message.into()))
}

/// The name as stored: trimmed, and not empty.
fn clean_name(name: &str) -> Result<String, WorkspaceError> {
    let name = name.trim();
    if name.is_empty() {
        return refuse("The environment needs a name.");
    }
    Ok(name.to_owned())
}

/// A path that must be an existing folder (`what` names its role in the message).
async fn require_folder(what: &str, path: &str) -> Result<(), WorkspaceError> {
    if path.trim().is_empty() {
        return refuse(format!("{what} is empty."));
    }
    match tokio::fs::metadata(Path::new(path)).await {
        Ok(meta) if meta.is_dir() => Ok(()),
        _ => refuse(format!("{what} is not an existing folder: {path}")),
    }
}

/// The linked projects of a workspace whose main project is `main`: the main project may not be
/// among them, and a folder listed twice (however it is spelled, see [`is_same_working_dir`]) is
/// listed once, in the position of its first mention. The same treatment the project pins get.
fn linked_without_duplicates(
    main: &str,
    linked: Vec<String>,
) -> Result<Vec<String>, WorkspaceError> {
    let mut kept: Vec<String> = Vec::new();
    for path in linked {
        if is_same_working_dir(&path, main) {
            return refuse("The main project cannot also be a linked project.");
        }
        if !kept.iter().any(|known| is_same_working_dir(known, &path)) {
            kept.push(path);
        }
    }
    Ok(kept)
}

/// `<main> + <linked>, <linked>` from the folder names: what a workspace made by linking is called
/// when the user gave it no name.
fn default_name(main: &str, linked: &[String]) -> String {
    let linked: Vec<String> = linked.iter().map(|path| working_dir_name(path)).collect();
    format!("{} + {}", working_dir_name(main), linked.join(", "))
}

fn id_of(entry: &Value) -> Option<&str> {
    entry.get("id").and_then(Value::as_str)
}

/// Where the entry with this `id` stands in the list.
fn position_of(list: &[Value], id: &str) -> Option<usize> {
    list.iter().position(|entry| id_of(entry) == Some(id))
}

/// A workspace entry with its keys in the order the file documents.
fn workspace_entry(
    name: String,
    main_project: String,
    linked_projects: Vec<String>,
    read_linked_claude_md: bool,
    hidden: bool,
) -> Value {
    json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "name": name,
        "mainProject": main_project,
        "linkedProjects": linked_projects,
        "readLinkedClaudeMd": read_linked_claude_md,
        "createdAt": iso_now(),
        "hidden": hidden,
    })
}

/// Change a key of a stored entry in place (a new key goes last; the others keep their place).
fn set(entry: &mut Value, key: &str, value: Value) {
    if let Some(object) = entry.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
}

/// The workspaces: their file, and the push that follows every change to it.
pub struct WorkspaceService {
    store: WorkspaceStore,
    sink: Arc<dyn Sink>,
    /// Held from the write to the push, so the pushes leave in the order the changes were saved
    /// (each carries the whole list, and the window keeps the last one it hears).
    commits: tokio::sync::Mutex<()>,
    /// Set by the first [`tidy_at_start`], which runs once per run of the app.
    tidied: AtomicBool,
}

impl WorkspaceService {
    pub fn new(data_dir: &Path, sink: Arc<dyn Sink>) -> Self {
        Self {
            store: WorkspaceStore::in_data_dir(data_dir),
            sink,
            commits: tokio::sync::Mutex::new(()),
            tidied: AtomicBool::new(false),
        }
    }

    pub fn store(&self) -> &WorkspaceStore {
        &self.store
    }

    /// `GET_WORKSPACES`: everything stored, hidden workspaces included.
    pub async fn snapshot(&self) -> Snapshot {
        self.store.read().await
    }

    /// Save a change and, when the file did change, tell every window.
    async fn commit<R: Send>(
        &self,
        change: impl FnOnce(&mut Document) -> Result<R, WorkspaceError> + Send,
    ) -> Result<R, WorkspaceError> {
        let _in_order = self.commits.lock().await;
        let done = self.store.update(change).await?;
        if done.changed {
            let push =
                Envelope::broadcast(MessageType::WORKSPACES_UPDATED, done.snapshot.payload());
            if let Err(error) = self.sink.broadcast(push) {
                tracing::warn!(%error, "could not tell the windows the workspaces changed");
            }
        }
        Ok(done.value)
    }

    // --- the workspaces ------------------------------------------------------------------------

    /// `CREATE_WORKSPACE`. The name is trimmed and not empty, every path is an existing folder, the
    /// main project is not among the linked ones, and a folder listed twice is listed once.
    pub async fn create(&self, input: NewWorkspace) -> Result<Value, WorkspaceError> {
        let name = clean_name(&input.name)?;
        require_folder("The main project", &input.main_project).await?;
        for path in &input.linked_projects {
            require_folder("A linked project", path).await?;
        }
        let linked = linked_without_duplicates(&input.main_project, input.linked_projects)?;
        let main_project = input.main_project.clone();
        let mut workspace = workspace_entry(
            name,
            input.main_project,
            linked,
            input.read_linked_claude_md.unwrap_or(true),
            false,
        );
        if input.includes_project_chats {
            set(&mut workspace, "includesProjectChats", true.into());
        }
        self.commit(move |document| {
            document.with_parts(|list, _| {
                let taken = list.iter().filter_map(Workspace::from_value).any(|known| {
                    known.includes_project_chats
                        && is_same_working_dir(&known.main_project, &main_project)
                });
                if input.includes_project_chats && taken {
                    return refuse("This folder already belongs to an environment.");
                }
                list.push(workspace.clone());
                Ok(workspace)
            })
        })
        .await
    }

    /// `UPDATE_WORKSPACE`: the name, the linked projects (the whole new list), the CLAUDE.md
    /// switch and whether it includes its project's chats. The main project cannot change, because
    /// the sessions live there.
    ///
    /// The window sends the whole list whatever it changes, so only a folder that is NEW to the
    /// list has to exist: one that was already linked and is gone for now (an unmounted drive)
    /// stays, and does not stop a rename. A change that changes nothing writes nothing.
    pub async fn update(&self, input: WorkspaceChanges) -> Result<Value, WorkspaceError> {
        if input.id.is_empty() {
            return refuse("id is required.");
        }
        let name = input.name.as_deref().map(clean_name).transpose()?;
        let stored = self.snapshot().await.workspace(&input.id);
        for path in input.linked_projects.iter().flatten() {
            let already_linked = stored.as_ref().is_some_and(|workspace| {
                workspace
                    .linked_projects
                    .iter()
                    .any(|known| is_same_working_dir(known, path))
            });
            if !already_linked {
                require_folder("A linked project", path).await?;
            }
        }
        self.commit(move |document| {
            document.with_parts(|list, _| {
                let Some(at) = position_of(list, &input.id) else {
                    return refuse("This environment no longer exists.");
                };
                let Some(current) = Workspace::from_value(&list[at]) else {
                    return refuse("This environment cannot be read.");
                };
                if let Some(main) = &input.main_project {
                    if !is_same_working_dir(main, &current.main_project) {
                        return refuse(
                            "The main project of an environment cannot change: its chats are stored there.",
                        );
                    }
                }
                if input.includes_project_chats == Some(true) {
                    let taken = list.iter().enumerate().any(|(index, entry)| {
                        index != at
                            && Workspace::from_value(entry).is_some_and(|known| {
                                known.includes_project_chats
                                    && is_same_working_dir(&known.main_project, &current.main_project)
                            })
                    });
                    if taken {
                        return refuse("This folder already belongs to an environment.");
                    }
                }
                let linked = input
                    .linked_projects
                    .map(|list| linked_without_duplicates(&current.main_project, list))
                    .transpose()?;
                let entry = &mut list[at];
                match input.includes_project_chats {
                    Some(true) => set(entry, "includesProjectChats", true.into()),
                    // Absent, as on every workspace that was not made from its folder.
                    Some(false) => {
                        if let Some(object) = entry.as_object_mut() {
                            object.shift_remove("includesProjectChats");
                        }
                    }
                    None => {}
                }
                if let Some(name) = name {
                    set(entry, "name", name.into());
                }
                if let Some(linked) = linked {
                    set(entry, "linkedProjects", json!(linked));
                }
                if let Some(read) = input.read_linked_claude_md {
                    set(entry, "readLinkedClaudeMd", read.into());
                }
                Ok(entry.clone())
            })
        })
        .await
    }

    /// `DELETE_WORKSPACE`: the workspace and its entries of the session map. Its chats are listed
    /// under the main project again; nothing on disk is deleted. A workspace that is not there is
    /// not an error.
    pub async fn delete(&self, id: &str) -> Result<(), WorkspaceError> {
        self.commit(|document| {
            document.with_parts(|list, sessions| {
                list.retain(|entry| id_of(entry) != Some(id));
                sessions.retain(|_, workspace| workspace.as_str() != Some(id));
                Ok(())
            })
        })
        .await
    }

    /// `LINK_PROJECT`: add `project` to the workspace the session is in, or, for a session that is
    /// in none, make one (main project = the chat's directory, linked = `[project]`) and put the
    /// session in it. Visible when `save_as_workspace`, hidden otherwise; `save_as_workspace` on a
    /// session whose workspace is hidden makes it visible under `name`. Answers the workspace.
    pub async fn link_project(&self, input: LinkRequest) -> Result<Value, WorkspaceError> {
        if input.session_id.is_empty() {
            return refuse("sessionId is required.");
        }
        require_folder("The chat's project", &input.working_dir).await?;
        require_folder("The project to link", &input.project).await?;
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        self.commit(move |document| {
            document.with_parts(|list, sessions| {
                let mapped = sessions
                    .get(&input.session_id)
                    .and_then(Value::as_str)
                    .and_then(|id| position_of(list, id));
                let Some(at) = mapped else {
                    if is_same_working_dir(&input.project, &input.working_dir) {
                        return refuse("The main project cannot also be a linked project.");
                    }
                    let linked = vec![input.project.clone()];
                    let workspace = workspace_entry(
                        name.unwrap_or_else(|| default_name(&input.working_dir, &linked)),
                        input.working_dir.clone(),
                        linked,
                        true,
                        !input.save_as_workspace,
                    );
                    if let Some(id) = id_of(&workspace) {
                        sessions.insert(input.session_id.clone(), id.into());
                    }
                    list.push(workspace.clone());
                    return Ok(workspace);
                };

                let entry = &mut list[at];
                let Some(current) = Workspace::from_value(entry) else {
                    return refuse("This chat's environment cannot be read.");
                };
                if !is_same_working_dir(&current.main_project, &input.working_dir) {
                    return refuse(
                        "This chat belongs to an environment whose main project is another folder.",
                    );
                }
                if is_same_working_dir(&input.project, &current.main_project) {
                    return refuse("This is already the main project of the environment.");
                }
                let mut linked = current.linked_projects.clone();
                if !linked
                    .iter()
                    .any(|known| is_same_working_dir(known, &input.project))
                {
                    linked.push(input.project.clone());
                    set(entry, "linkedProjects", json!(linked));
                }
                if input.save_as_workspace && current.hidden {
                    set(entry, "hidden", false.into());
                    let saved_name =
                        name.unwrap_or_else(|| default_name(&current.main_project, &linked));
                    set(entry, "name", saved_name.into());
                }
                Ok(entry.clone())
            })
        })
        .await
    }

    // --- sessions ------------------------------------------------------------------------------

    /// A session sends for the first time in a workspace: map it there. A session that is already
    /// mapped keeps its mapping whatever `workspace_id` says (the stored one decides from the first
    /// send on). `Ok(false)` when there is nothing to map to: no such workspace, or its main
    /// project is not the chat's directory - the chat then runs as a plain project chat.
    pub async fn map_session(
        &self,
        session_id: &str,
        workspace_id: &str,
        working_dir: &str,
    ) -> Result<bool, WorkspaceError> {
        self.commit(|document| {
            document.with_parts(|list, sessions| {
                let stored = sessions.get(session_id).and_then(Value::as_str);
                if stored.is_some_and(|id| position_of(list, id).is_some()) {
                    return Ok(true);
                }
                let target = list
                    .iter()
                    .filter_map(Workspace::from_value)
                    .find(|workspace| workspace.id == workspace_id);
                match target {
                    Some(workspace)
                        if is_same_working_dir(&workspace.main_project, working_dir) =>
                    {
                        sessions.insert(session_id.to_owned(), workspace_id.into());
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            })
        })
        .await
    }

    /// A branch of a conversation (`FORK_SESSION`) belongs where the conversation does.
    pub async fn copy_mapping(&self, from: &str, to: &str) -> Result<(), WorkspaceError> {
        let snapshot = self.snapshot().await;
        let Some(workspace) = snapshot.sessions.get(from).cloned() else {
            return Ok(());
        };
        self.commit(|document| {
            document.with_parts(|_, sessions| {
                sessions.insert(to.to_owned(), workspace);
                Ok(())
            })
        })
        .await
    }

    /// The session was deleted: its entry leaves the map. Nothing is written for a session that
    /// has none.
    pub async fn forget_session(&self, session_id: &str) -> Result<(), WorkspaceError> {
        self.forget_sessions(&[session_id.to_owned()]).await
    }

    /// Several sessions were deleted (`DELETE_PROJECT`): their entries leave the map in one
    /// write. The workspaces stay. Nothing is written when none of them has an entry.
    pub async fn forget_sessions(&self, session_ids: &[String]) -> Result<(), WorkspaceError> {
        let snapshot = self.snapshot().await;
        if !session_ids
            .iter()
            .any(|id| snapshot.sessions.contains_key(id))
        {
            return Ok(());
        }
        self.commit(|document| {
            document.with_parts(|_, sessions| {
                for id in session_ids {
                    sessions.shift_remove(id.as_str());
                }
                Ok(())
            })
        })
        .await
    }

    /// What the CLI of this session is started with: the workspace the stored mapping puts it in,
    /// else (for a session that has not sent yet, so has no mapping) the workspace the window
    /// named, when the chat's directory is that workspace's main project. `None` for a plain
    /// project chat. Reads the file each time, so a change made by another window or by hand is
    /// seen at the next launch check; a file that cannot be read is no workspace.
    ///
    /// A linked project whose folder is not there at this moment (an unmounted drive, a folder
    /// moved away) is left out of the launch with a warning and stays in the store. The plan - and
    /// so the launch fingerprint - is made of the folders that exist, so a folder that comes back
    /// restarts the CLI with it at the next message, and one that goes away restarts it without.
    pub async fn launch_for(
        &self,
        session_id: &str,
        working_dir: &str,
        named: Option<&str>,
    ) -> Option<WorkspaceLaunch> {
        let snapshot = self.snapshot().await;
        let workspace = snapshot.workspace_of_session(session_id).or_else(|| {
            named
                .and_then(|id| snapshot.workspace(id))
                .filter(|workspace| is_same_working_dir(&workspace.main_project, working_dir))
        })?;
        let mut linked_projects = Vec::new();
        for project in workspace.linked_projects {
            match tokio::fs::metadata(Path::new(&project)).await {
                Ok(meta) if meta.is_dir() => linked_projects.push(project),
                _ => tracing::warn!(
                    session_id,
                    workspace = %workspace.id,
                    %project,
                    "a linked project's folder is missing; starting the CLI without it"
                ),
            }
        }
        Some(WorkspaceLaunch {
            workspace_id: workspace.id,
            linked_projects,
            read_linked_claude_md: workspace.read_linked_claude_md,
        })
    }
}
