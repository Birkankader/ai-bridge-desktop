//! Keeping `workspaces.json` from filling with chats that were never written down.
//!
//! `LINK_PROJECT` accepts the id of a new chat that has not sent anything yet, and maps it to a
//! workspace (a hidden one when the chat was only linked, not saved). If the user never sends, the
//! chat has no transcript, and nothing ever removes its entry or its hidden workspace.
//!
//! Once, when the app starts ([`Services::start`] spawns it), the entries that have no chat behind
//! them are dropped:
//!
//! 1. a mapped session whose transcript is neither in the main project's Claude folder nor among
//!    the harness session files is forgotten;
//! 2. a **hidden** workspace that has no mapped session left is deleted.
//!
//! A workspace the user can see in the rail is never deleted here, whatever it holds. A file that
//! cannot be read is left alone (like every write, [`WorkspaceStore::update`] refuses it), and
//! unknown keys go back as they came. The tidy only drops what it can be sure of, so it does
//! nothing when it cannot trust where the Claude chats are:
//!
//! * **The settings file has a problem** (unreadable, or it does not parse): the lookup of the
//!   Claude folder falls back to the defaults, which would put the chats of a user with a
//!   `CLAUDE_CONFIG_DIR` override "nowhere". Nothing is judged. The same goes for one project
//!   whose own settings file has a problem.
//! * **The main project has no sessions folder** under the Claude folder the lookup found (an
//!   unplugged drive, a folder that was moved): its sessions are not judged. A project with chats
//!   has that folder.
//!
//! [`Services::start`]: crate::services::Services::start
//! [`WorkspaceStore::update`]: super::WorkspaceStore::update

use super::{Workspace, WorkspaceError, WorkspaceService};
use crate::services::Services;
use crate::sessions::locations::SessionLocations;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

/// What a tidy removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tidied {
    /// Entries of the session map.
    pub sessions: usize,
    /// Hidden workspaces.
    pub workspaces: usize,
}

impl WorkspaceService {
    /// Forget the sessions in `without_transcript` and then delete the hidden workspaces that no
    /// session is mapped to. A session that is not in the map, and one that is mapped to something
    /// that is not a workspace id, are left as they are. Nothing is written when nothing goes.
    pub async fn forget_unused(
        &self,
        without_transcript: &HashSet<String>,
    ) -> Result<Tidied, WorkspaceError> {
        self.commit(|document| {
            document.with_parts(|list, sessions| {
                let mut tidied = Tidied::default();
                for session_id in without_transcript {
                    if sessions.shift_remove(session_id.as_str()).is_some() {
                        tidied.sessions += 1;
                    }
                }
                let mapped: HashSet<&str> = sessions.values().filter_map(Value::as_str).collect();
                let before = list.len();
                list.retain(|entry| match Workspace::from_value(entry) {
                    Some(workspace) => !workspace.hidden || mapped.contains(workspace.id.as_str()),
                    // Not a workspace this build can read: not ours to remove.
                    None => true,
                });
                tidied.workspaces = before - list.len();
                Ok(tidied)
            })
        })
        .await
    }
}

/// The start-up tidy (see the module comment). The first call does the work; later calls do
/// nothing. Never fails: what cannot be done is logged and left for the next start.
pub async fn tidy_at_start(services: &Services) -> Tidied {
    let service = &services.workspaces;
    if service.tidied.swap(true, Ordering::SeqCst) {
        return Tidied::default();
    }
    let snapshot = service.snapshot().await;
    if snapshot.sessions.is_empty() && snapshot.views().iter().all(|workspace| !workspace.hidden) {
        return Tidied::default();
    }
    // The Claude folder comes from the settings. A settings file that cannot be read gives the
    // defaults, and the defaults do not say where the chats of an override are.
    if let Some(problem) = services.settings.refresh_problem().await {
        tracing::warn!(
            reason = %problem.reason,
            "the settings file has a problem; the workspaces file is not tidied this time"
        );
        return Tidied::default();
    }
    let main_of: HashMap<String, String> = snapshot
        .views()
        .into_iter()
        .map(|workspace| (workspace.id, workspace.main_project))
        .collect();

    // One look-up table per main project: the Claude folder depends on the project's settings.
    // `None` for a project whose sessions cannot be judged.
    let mut locations: HashMap<String, Option<SessionLocations>> = HashMap::new();
    let mut without_transcript = HashSet::new();
    for (session_id, workspace_id) in &snapshot.sessions {
        let Some(main) = workspace_id.as_str().and_then(|id| main_of.get(id)) else {
            continue;
        };
        if !locations.contains_key(main) {
            let found = judging_locations(services, main).await;
            locations.insert(main.clone(), found);
        }
        let Some(found) = &locations[main] else {
            continue;
        };
        if !found.resolve_session_file(main, session_id).await.exists
            && !services.native.store.exists(main, session_id)
        {
            without_transcript.insert(session_id.clone());
        }
    }

    match service.forget_unused(&without_transcript).await {
        Ok(tidied) => {
            if tidied != Tidied::default() {
                tracing::info!(
                    sessions = tidied.sessions,
                    workspaces = tidied.workspaces,
                    "dropped workspace entries that have no chat behind them"
                );
            }
            tidied
        }
        Err(error) => {
            tracing::warn!(%error, "could not tidy the workspaces file");
            Tidied::default()
        }
    }
}

/// Where to look for the chats of `main`, or `None` when a missing transcript there would say
/// nothing: the project's own settings file has a problem (its `CLAUDE_CONFIG_DIR` may be lost), or
/// the project has no sessions folder under the Claude folder (a drive that is not plugged in, a
/// folder that moved).
async fn judging_locations(services: &Services, main: &str) -> Option<SessionLocations> {
    if let Some(reason) = services.settings.project_file_problem(main).await {
        tracing::warn!(
            project = main,
            %reason,
            "the project's settings file has a problem; its chats are not judged"
        );
        return None;
    }
    let found = SessionLocations::for_request(services, Some(main)).await;
    let sessions_dir = found.claude_sessions_path(main);
    let there = tokio::fs::metadata(&sessions_dir)
        .await
        .is_ok_and(|meta| meta.is_dir());
    if !there {
        tracing::info!(
            project = main,
            folder = %sessions_dir.display(),
            "the project has no sessions folder; its chats are not judged"
        );
        return None;
    }
    Some(found)
}
