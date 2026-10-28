//! The project picker's handlers: `getProjects.ts`, `projectFavorite.ts`, `projectMeta.ts`,
//! `deleteProject.ts`.

use super::fields;
use crate::projects::{get_projects_list, project_sessions_path, ProjectsStore};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;
use std::path::{Component, Path};

/// `GET_PROJECTS`: `PROJECTS_LIST { projects, homeDir, userName, favoritePaths, projectMeta }`,
/// then `ACK { requestId }`.
///
/// The project picker has no active project, so the GLOBAL Claude config directory is used.
/// The home directory travels alongside the list, never folded into the entries: `path` stays
/// exactly as the CLI recorded it and the webview shortens it to `~` for display only. Pinned paths
/// and aliases ride along for the same reason: they are not a property of any one entry.
/// `userName` is the operating-system login name (`""` when nothing is known) that the sidebar's
/// user menu shows; the sidebar already asks for this list, so it rides along instead of costing a
/// request of its own.
pub(super) async fn get_projects(ctx: Ctx, request: Envelope) -> HandlerResult {
    let config_dir = ctx.services.settings.claude_config_dir(None).await;
    let projects = get_projects_list(&config_dir).await;
    let projects_file = ctx.services.paths.projects_file();
    let store = ProjectsStore::new(&projects_file);
    let favorite_paths = store.read_favorite_paths().await;
    let project_meta = store.read_project_meta().await;

    ctx.send(
        MessageType::PROJECTS_LIST,
        fields([
            (
                "projects",
                serde_json::to_value(projects).unwrap_or_default(),
            ),
            (
                "homeDir",
                ctx.services.paths.home().display().to_string().into(),
            ),
            ("userName", ctx.services.paths.user_name().into()),
            (
                "favoritePaths",
                serde_json::to_value(favorite_paths).unwrap_or_default(),
            ),
            (
                "projectMeta",
                serde_json::to_value(project_meta).unwrap_or_default(),
            ),
        ]),
    );
    ctx.ack(&request, Default::default());
    Ok(())
}

fn ok_or_error(ok: bool) -> Value {
    if ok { "ok" } else { "error" }.into()
}

/// `SET_PROJECT_FAVORITE`: pin or unpin one project and answer with the full list as it now stands,
/// so the webview reflects the saved result instead of guessing. If saving fails the status is
/// `error`, so the star it drew optimistically can be reverted.
pub(super) async fn set_project_favorite(ctx: Ctx, request: Envelope) -> HandlerResult {
    let path = request.payload_str("path").unwrap_or("");
    let favorite = request.payload_bool("favorite") == Some(true);
    let projects_file = ctx.services.paths.projects_file();
    let result = ProjectsStore::new(&projects_file)
        .set_favorite(path, favorite)
        .await;
    ctx.ack(
        &request,
        fields([
            ("status", ok_or_error(result.ok)),
            (
                "favoritePaths",
                serde_json::to_value(result.favorite_paths).unwrap_or_default(),
            ),
        ]),
    );
    Ok(())
}

/// `SET_PROJECT_META`: set or clear a project's display alias and/or description; answers with the
/// full overlay, like [`set_project_favorite`].
pub(super) async fn set_project_meta(ctx: Ctx, request: Envelope) -> HandlerResult {
    let path = request.payload_str("path").unwrap_or("");
    let projects_file = ctx.services.paths.projects_file();
    let result = ProjectsStore::new(&projects_file)
        .set_project_meta(
            path,
            request.payload_str("name"),
            request.payload_str("description"),
        )
        .await;
    ctx.ack(
        &request,
        fields([
            ("status", ok_or_error(result.ok)),
            (
                "projectMeta",
                serde_json::to_value(result.project_meta).unwrap_or_default(),
            ),
        ]),
    );
    Ok(())
}

/// `DELETE_PROJECT`: remove the folder under `<claude config dir>/projects` that holds the
/// project's session transcripts, and its harness conversations. This never touches the working
/// directory itself - only Claude Code's own records of having worked there - which is why a
/// project whose directory is already gone from disk can still be deleted (#392 item 6).
pub(super) async fn delete_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    let error = |message: &str| fields([("status", "error".into()), ("error", message.into())]);
    let Some(path) = request.payload_non_empty_str("path") else {
        ctx.ack(&request, error("Missing path"));
        return Ok(());
    };

    let config_dir = ctx.services.settings.claude_config_dir(None).await;
    let sessions_dir = project_sessions_path(&config_dir, path);

    // normalize_project_path collapses every non-alphanumeric character to '-', so a traversal
    // segment cannot survive encoding in the first place - but this still guards the case where
    // that stops being true, matching the check deleteSessionHandler applies to session files.
    let projects_root = config_dir.join("projects");
    let escapes = match sessions_dir.strip_prefix(&projects_root) {
        Ok(relative) => {
            relative.as_os_str().is_empty()
                || relative
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
        }
        Err(_) => true,
    };
    if escapes {
        ctx.ack(&request, error("Invalid path"));
        return Ok(());
    }

    // force: a project already gone (or never written) is not an error - nothing left to do.
    let harness_dir = ctx
        .services
        .paths
        .data_dir()
        .join("harness-sessions")
        .join(crate::projects::normalize_project_path(path));
    // The conversations that go with the folders, so their places in workspaces can go too.
    let mut sessions = session_ids_in(&sessions_dir).await;
    sessions.extend(session_ids_in(&harness_dir).await);
    let outcome = async {
        remove_dir_if_present(&sessions_dir).await?;
        remove_dir_if_present(&harness_dir).await
    }
    .await;
    match outcome {
        Ok(()) => {
            // A workspace itself stays: it names projects, and the project is only forgotten by
            // Claude. A file that cannot be written is only logged; the conversations are gone.
            if let Err(error) = ctx.services.workspaces.forget_sessions(&sessions).await {
                tracing::warn!(%error, "could not drop the deleted project's chats from their workspaces");
            }
            ctx.ack(&request, fields([("status", "ok".into())]));
        }
        Err(e) => ctx.ack(&request, error(&e.to_string())),
    }
    Ok(())
}

/// The ids of the conversations stored in `dir` (the stems of its `.jsonl` files); none when the
/// folder is not there.
async fn session_ids_in(dir: &Path) -> Vec<String> {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".jsonl") {
            ids.push(id.to_owned());
        }
    }
    ids
}

async fn remove_dir_if_present(dir: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(dir).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};

    fn ack(rig: &TestRig, request_id: &str) -> Value {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK" && e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no ACK for {request_id}"))
            .payload
            .unwrap()
    }

    fn write_transcript(rig: &TestRig, folder: &str, cwd: &str) {
        let dir = rig.paths.home().join(".claude/projects").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("s1.jsonl"),
            json!({ "type": "user", "cwd": cwd }).to_string(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn get_projects_sends_the_list_then_a_bare_ack() {
        let rig = TestRig::new();
        write_transcript(&rig, "-work-app", "/work/app");
        let router = rig.router();
        router
            .handle("main", envelope("GET_PROJECTS", Some("r1"), json!({})))
            .await;

        let sent = rig.sink.sent_to("main");
        let kinds: Vec<_> = sent.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, vec!["PROJECTS_LIST", "ACK"]);

        let list = &sent[0];
        assert_eq!(list.request_id, None, "the list is a push, not the answer");
        let payload = list.payload.as_ref().unwrap();
        let keys: Vec<_> = payload.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            vec![
                "projects",
                "homeDir",
                "userName",
                "favoritePaths",
                "projectMeta"
            ]
        );
        assert_eq!(payload["projects"][0]["path"], "/work/app");
        assert_eq!(payload["projects"][0]["name"], "app");
        assert_eq!(payload["projects"][0]["sessionCount"], 1);
        assert_eq!(
            payload["homeDir"],
            json!(rig.paths.home().display().to_string())
        );
        // The login name comes from the real environment, so only its shape is pinned here; the
        // rule behind it is tested in paths.rs. A machine that knows nothing sends "", never null.
        assert!(payload["userName"].is_string());
        assert_eq!(payload["userName"], json!(rig.paths.user_name()));
        assert_eq!(payload["favoritePaths"], json!([]));
        assert_eq!(payload["projectMeta"], json!([]));

        assert_eq!(sent[1].payload, Some(json!({ "requestId": "r1" })));
        assert_eq!(sent[1].request_id.as_deref(), Some("r1"));
    }

    #[tokio::test]
    async fn get_projects_uses_the_global_claude_config_dir_override() {
        let rig = TestRig::new();
        let elsewhere = rig.project_dir("elsewhere");
        let dir = std::path::Path::new(&elsewhere).join("projects/-x");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.jsonl"),
            json!({ "cwd": "/x/from-elsewhere" }).to_string(),
        )
        .unwrap();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_CLAUDE_CONFIG_DIR",
                    Some("s"),
                    json!({ "value": elsewhere }),
                ),
            )
            .await;
        router
            .handle("main", envelope("GET_PROJECTS", Some("r1"), json!({})))
            .await;
        let list = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "PROJECTS_LIST")
            .unwrap();
        assert_eq!(
            list.payload.unwrap()["projects"][0]["path"],
            "/x/from-elsewhere"
        );
    }

    #[tokio::test]
    async fn pins_and_aliases_come_back_on_the_next_list() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SET_PROJECT_FAVORITE",
                    Some("f1"),
                    json!({ "path": "/work/app", "favorite": true }),
                ),
            )
            .await;
        assert_eq!(
            ack(&rig, "f1"),
            json!({ "requestId": "f1", "status": "ok", "favoritePaths": ["/work/app"] })
        );

        router
            .handle(
                "main",
                envelope(
                    "SET_PROJECT_META",
                    Some("m1"),
                    json!({ "path": "/work/app", "name": " App ", "description": "notes" }),
                ),
            )
            .await;
        assert_eq!(
            ack(&rig, "m1"),
            json!({ "requestId": "m1", "status": "ok", "projectMeta": [{ "path": "/work/app", "name": "App", "description": "notes" }] })
        );

        router
            .handle("main", envelope("GET_PROJECTS", Some("r1"), json!({})))
            .await;
        let list = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "PROJECTS_LIST")
            .unwrap();
        let payload = list.payload.unwrap();
        assert_eq!(payload["favoritePaths"], json!(["/work/app"]));
        assert_eq!(payload["projectMeta"][0]["name"], "App");

        router
            .handle(
                "main",
                envelope(
                    "SET_PROJECT_FAVORITE",
                    Some("f2"),
                    json!({ "path": "/work/app", "favorite": false }),
                ),
            )
            .await;
        assert_eq!(ack(&rig, "f2")["favoritePaths"], json!([]));
    }

    #[tokio::test]
    async fn a_pin_that_could_not_be_saved_answers_error_so_the_star_reverts() {
        let rig = TestRig::new();
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(rig.paths.projects_file(), "{broken").unwrap();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SET_PROJECT_FAVORITE",
                    Some("f1"),
                    json!({ "path": "/a", "favorite": true }),
                ),
            )
            .await;
        assert_eq!(
            ack(&rig, "f1"),
            json!({ "requestId": "f1", "status": "error", "favoritePaths": [] })
        );
        assert_eq!(
            std::fs::read_to_string(rig.paths.projects_file()).unwrap(),
            "{broken"
        );
    }

    // The deletion the picker offers is of Claude Code's own records, never the working directory.
    #[tokio::test]
    async fn delete_project_removes_the_sessions_folder_and_the_harness_conversations_only() {
        let rig = TestRig::new();
        let working_dir = rig.project_dir("my-app");
        let folder = rig
            .paths
            .home()
            .join(".claude/projects")
            .join(crate::projects::normalize_project_path(&working_dir));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.jsonl"), "{}").unwrap();
        let harness = rig
            .paths
            .data_dir()
            .join("harness-sessions")
            .join(crate::projects::normalize_project_path(&working_dir));
        std::fs::create_dir_all(&harness).unwrap();
        std::fs::write(harness.join("h.jsonl"), "{}").unwrap();
        let other = rig.paths.home().join(".claude/projects/-other");
        std::fs::create_dir_all(&other).unwrap();

        let router = rig.router();
        router
            .handle(
                "main",
                envelope("DELETE_PROJECT", Some("d1"), json!({ "path": working_dir })),
            )
            .await;

        assert_eq!(
            ack(&rig, "d1"),
            json!({ "requestId": "d1", "status": "ok" })
        );
        assert!(!folder.exists() && !harness.exists());
        assert!(other.exists(), "another project is untouched");
        assert!(
            std::path::Path::new(&working_dir).exists(),
            "the working directory is untouched"
        );
    }

    #[tokio::test]
    async fn delete_project_succeeds_for_a_project_that_is_already_gone() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "DELETE_PROJECT",
                    Some("d1"),
                    json!({ "path": "/Users/me/gone-from-disk" }),
                ),
            )
            .await;
        assert_eq!(ack(&rig, "d1")["status"], "ok");
    }

    #[tokio::test]
    async fn delete_project_without_a_path_is_an_error_ack() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("DELETE_PROJECT", Some("d1"), json!({})))
            .await;
        assert_eq!(
            ack(&rig, "d1"),
            json!({ "requestId": "d1", "status": "error", "error": "Missing path" })
        );
    }
}
