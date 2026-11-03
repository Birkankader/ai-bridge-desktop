//! The workspace handlers (ARCHITECTURE section 9.4): `GET_WORKSPACES`, `CREATE_WORKSPACE`,
//! `UPDATE_WORKSPACE`, `DELETE_WORKSPACE`, `LINK_PROJECT` and `GET_GIT_STATE`.
//!
//! New to the desktop app, so there is no Node handler to follow; the answers are the ones the
//! protocol table fixes. Success is `ACK { status: "ok", ... }`. A request that cannot be done -
//! a missing field, a folder that is not there, a workspace that no longer exists, a file that
//! cannot be read - is `ACK { status: "error", error }`, which is what the webview reads.
//! `WORKSPACES_UPDATED` goes to every window from the service, after each change it makes.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::workspaces::{
    git_state, LinkRequest, NewWorkspace, WorkspaceChanges, WorkspaceError, WorkspaceService,
};
use serde_json::{Map, Value};

/// `ACK { requestId, status: "error", error }`
fn error_ack(ctx: &Ctx, request: &Envelope, message: impl std::fmt::Display) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", message.to_string().into()),
        ]),
    );
}

fn service(ctx: &Ctx) -> &WorkspaceService {
    &ctx.services.workspaces
}

/// `payload[key]` as a list of folder paths: `None` when it is absent, an error when it is
/// anything but a list of strings.
fn paths_in(request: &Envelope, key: &str) -> Result<Option<Vec<String>>, WorkspaceError> {
    match request.payload_value(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()
            .map(Some)
            .ok_or_else(|| WorkspaceError(format!("{key} must be a list of folder paths."))),
        Some(_) => Err(WorkspaceError(format!(
            "{key} must be a list of folder paths."
        ))),
    }
}

/// `{ status: "ok", workspace }`, or the error ack.
fn answer_workspace(ctx: &Ctx, request: &Envelope, outcome: Result<Value, WorkspaceError>) {
    match outcome {
        Ok(workspace) => ctx.ack(
            request,
            fields([("status", "ok".into()), ("workspace", workspace)]),
        ),
        Err(error) => error_ack(ctx, request, error),
    }
}

/// `GET_WORKSPACES`: `ACK { status: "ok", workspaces, sessions }` - every workspace as stored,
/// hidden ones included (the UI keeps them out of its lists), and the whole `{ sessionId:
/// workspaceId }` map. A file that cannot be read answers empty.
pub(super) async fn get_workspaces(ctx: Ctx, request: Envelope) -> HandlerResult {
    let snapshot = service(&ctx).snapshot().await;
    let mut body: Map<String, Value> = Map::new();
    body.insert("status".into(), "ok".into());
    body.extend(snapshot.payload());
    ctx.ack(&request, body);
    Ok(())
}

/// `CREATE_WORKSPACE`: `{ name, mainProject, linkedProjects, readLinkedClaudeMd?, includesProjectChats? }`.
pub(super) async fn create_workspace(ctx: Ctx, request: Envelope) -> HandlerResult {
    let linked_projects = match paths_in(&request, "linkedProjects") {
        Ok(paths) => paths.unwrap_or_default(),
        Err(error) => {
            error_ack(&ctx, &request, error);
            return Ok(());
        }
    };
    let input = NewWorkspace {
        name: request.payload_str("name").unwrap_or_default().to_owned(),
        main_project: request
            .payload_str("mainProject")
            .unwrap_or_default()
            .to_owned(),
        linked_projects,
        read_linked_claude_md: request.payload_bool("readLinkedClaudeMd"),
        includes_project_chats: request.payload_bool("includesProjectChats") == Some(true),
    };
    answer_workspace(&ctx, &request, service(&ctx).create(input).await);
    Ok(())
}

/// `UPDATE_WORKSPACE`: `{ id, name?, linkedProjects?, readLinkedClaudeMd?, includesProjectChats? }`.
/// A `mainProject` that is not the stored one is refused.
pub(super) async fn update_workspace(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request.payload_non_empty_str("id") else {
        error_ack(&ctx, &request, "id is required.");
        return Ok(());
    };
    let linked_projects = match paths_in(&request, "linkedProjects") {
        Ok(paths) => paths,
        Err(error) => {
            error_ack(&ctx, &request, error);
            return Ok(());
        }
    };
    let changes = WorkspaceChanges {
        id: id.to_owned(),
        name: request.payload_str("name").map(str::to_owned),
        main_project: request.payload_str("mainProject").map(str::to_owned),
        linked_projects,
        read_linked_claude_md: request.payload_bool("readLinkedClaudeMd"),
        includes_project_chats: request.payload_bool("includesProjectChats"),
    };
    answer_workspace(&ctx, &request, service(&ctx).update(changes).await);
    Ok(())
}

/// `DELETE_WORKSPACE`: `{ id }` -> `ACK { status: "ok" }`.
pub(super) async fn delete_workspace(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request.payload_non_empty_str("id") else {
        error_ack(&ctx, &request, "id is required.");
        return Ok(());
    };
    match service(&ctx).delete(id).await {
        Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
        Err(error) => error_ack(&ctx, &request, error),
    }
    Ok(())
}

/// `LINK_PROJECT`: `{ sessionId, workingDir, project, saveAsWorkspace?, name? }`.
pub(super) async fn link_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(session_id), Some(working_dir), Some(project)) = (
        request.payload_non_empty_str("sessionId"),
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("project"),
    ) else {
        error_ack(
            &ctx,
            &request,
            "sessionId, workingDir and project are required.",
        );
        return Ok(());
    };
    let input = LinkRequest {
        session_id: session_id.to_owned(),
        working_dir: working_dir.to_owned(),
        project: project.to_owned(),
        save_as_workspace: request.payload_bool("saveAsWorkspace") == Some(true),
        name: request.payload_str("name").map(str::to_owned),
    };
    answer_workspace(&ctx, &request, service(&ctx).link_project(input).await);
    Ok(())
}

/// `GET_GIT_STATE`: `{ workingDir }` -> `ACK { status: "ok", branch, changedFiles }`. A folder that
/// is not a repository (or no `git`) is `{ branch: null, changedFiles: 0 }`, not an error.
pub(super) async fn get_git_state(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        error_ack(&ctx, &request, "workingDir is required.");
        return Ok(());
    };
    let state = git_state(working_dir).await;
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            (
                "branch",
                state.branch.map_or(Value::Null, |branch| branch.into()),
            ),
            ("changedFiles", state.changed_files.into()),
        ]),
    );
    Ok(())
}
