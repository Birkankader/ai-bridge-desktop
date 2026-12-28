//! The project picker's handlers: `getProjects.ts`, `projectFavorite.ts`, `projectMeta.ts`,
//! `deleteProject.ts`.

use super::fields;
use crate::projects::working_dir::{plain_working_dir, working_dir_name};
use crate::projects::{
    get_projects_list, merge_projects, project_sessions_path, ProjectCommand, ProjectDeletion,
    ProjectEntry, ProjectsStore,
};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::time::{iso_from_millis, iso_now};
use serde_json::Value;
use std::path::{Component, Path};

/// Every folder the app knows, as the user sees the list: those with Claude chats, those with
/// built-in agent chats and those the user added, without the ones the user took off it. The
/// built-in agent records a folder canonicalized, which on Windows means `\\?\C:\repo`; the list
/// holds what the user would write, because this path is what the window then opens and shows.
async fn known_projects(ctx: &Ctx) -> Vec<ProjectEntry> {
    let config_dir = ctx.services.settings.claude_config_dir(None).await;
    let mut entries = get_projects_list(&config_dir).await;
    for project in ctx.services.native.store.projects() {
        entries.push(ProjectEntry {
            name: working_dir_name(&project.cwd),
            path: plain_working_dir(&project.cwd),
            session_count: project.session_count,
            last_modified: iso_from_millis(project.last_ms),
            created_at: iso_from_millis(project.created_ms),
        });
    }
    let projects_file = ctx.services.paths.projects_file();
    let store = ProjectsStore::new(&projects_file);
    for added in store.read_added_projects().await {
        entries.push(ProjectEntry {
            name: working_dir_name(&added.path),
            path: added.path,
            session_count: 0,
            last_modified: added.added_at.clone(),
            created_at: added.added_at,
        });
    }
    merge_projects(entries, &store.read_hidden_paths().await)
}

/// `{ status, projects }`: the outcome of a change to the list, and the list as it now stands.
async fn answer_with_projects(ctx: &Ctx, request: &Envelope, ok: bool) {
    let projects = known_projects(ctx).await;
    ctx.ack(
        request,
        fields([
            ("status", ok_or_error(ok)),
            (
                "projects",
                serde_json::to_value(projects).unwrap_or_default(),
            ),
        ]),
    );
}

/// A stable, separate working folder lets all runtimes resume these chats across app restarts.
pub(super) async fn open_chat_without_folder(ctx: Ctx, request: Envelope) -> HandlerResult {
    let path = ctx.services.paths.chat_dir();
    match tokio::fs::create_dir_all(&path).await {
        Ok(()) => ctx.ack(
            &request,
            fields([("path", path.to_string_lossy().into_owned().into())]),
        ),
        Err(error) => ctx.ack(&request, fields([("error", error.to_string().into())])),
    }
    Ok(())
}

/// `ADD_PROJECT`: put an existing folder on the list, chats or not, and off the hidden list.
pub(super) async fn add_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    let error = |message: &str| fields([("status", "error".into()), ("error", message.into())]);
    let Some(path) = request.payload_non_empty_str("path") else {
        ctx.ack(&request, error("Missing path"));
        return Ok(());
    };
    if !tokio::fs::metadata(Path::new(path))
        .await
        .is_ok_and(|meta| meta.is_dir())
    {
        ctx.ack(&request, error("This folder does not exist."));
        return Ok(());
    }
    let projects_file = ctx.services.paths.projects_file();
    let ok = ProjectsStore::new(&projects_file)
        .add_project(path, &iso_now())
        .await;
    answer_with_projects(&ctx, &request, ok).await;
    Ok(())
}

/// `HIDE_PROJECT`: take a folder off the list. Its chats stay where they are.
pub(super) async fn hide_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(path) = request.payload_non_empty_str("path") else {
        ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", "Missing path".into())]),
        );
        return Ok(());
    };
    let projects_file = ctx.services.paths.projects_file();
    let ok = ProjectsStore::new(&projects_file).hide_project(path).await;
    answer_with_projects(&ctx, &request, ok).await;
    Ok(())
}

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
    let projects = known_projects(&ctx).await;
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

/// `{ status: 'ok', commands }` with the folder's commands as they now stand, or why not.
fn ack_commands(ctx: &Ctx, request: &Envelope, result: Result<Vec<ProjectCommand>, String>) {
    ctx.ack(
        request,
        match result {
            Ok(commands) => fields([
                ("status", "ok".into()),
                (
                    "commands",
                    serde_json::to_value(commands).unwrap_or_default(),
                ),
            ]),
            Err(error) => fields([("status", "error".into()), ("error", error.into())]),
        },
    );
}

/// `GET_PROJECT_COMMANDS { workingDir }`: the user's own commands of the folder, and the ones its
/// build files suggest (`found`). Reads only; no command runs.
pub(super) async fn get_project_commands(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(dir) = request.payload_non_empty_str("workingDir") else {
        ack_commands(&ctx, &request, Err("workingDir is required".into()));
        return Ok(());
    };
    let projects_file = ctx.services.paths.projects_file();
    let commands = ProjectsStore::new(&projects_file).read_commands(dir).await;
    let folder = std::path::PathBuf::from(dir);
    let found = tokio::task::spawn_blocking(move || crate::projects::commands::detect(&folder))
        .await
        .unwrap_or_default();
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            (
                "commands",
                serde_json::to_value(commands).unwrap_or_default(),
            ),
            ("found", serde_json::to_value(found).unwrap_or_default()),
        ]),
    );
    Ok(())
}

/// `ADD_PROJECT_COMMAND { workingDir, name, command }`: keep one more command of the user's own.
pub(super) async fn add_project_command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let projects_file = ctx.services.paths.projects_file();
    let result = match request.payload_non_empty_str("workingDir") {
        Some(dir) => {
            ProjectsStore::new(&projects_file)
                .add_command(
                    dir,
                    request.payload_str("name").unwrap_or(""),
                    request.payload_str("command").unwrap_or(""),
                )
                .await
        }
        None => Err("workingDir is required".into()),
    };
    ack_commands(&ctx, &request, result);
    Ok(())
}

/// `DELETE_PROJECT_COMMAND { workingDir, id }`: forget one of them.
pub(super) async fn delete_project_command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let projects_file = ctx.services.paths.projects_file();
    let result = match (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("id"),
    ) {
        (Some(dir), Some(id)) => {
            ProjectsStore::new(&projects_file)
                .delete_command(dir, id)
                .await
        }
        _ => Err("workingDir and id are required".into()),
    };
    ack_commands(&ctx, &request, result);
    Ok(())
}

/// The chat records `DELETE_PROJECT` would remove for the `path` a request names, or the error it
/// is answered with. Read only.
async fn project_deletion(ctx: &Ctx, request: &Envelope) -> Result<ProjectDeletion, &'static str> {
    let path = request
        .payload_non_empty_str("path")
        .ok_or("Missing path")?;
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
        return Err("Invalid path");
    }
    let harness_root = crate::harness::sessions::harness_sessions_root(&ctx.services.paths);
    Ok(ProjectDeletion::plan(&config_dir, &harness_root, path).await)
}

/// `PREVIEW_DELETE_PROJECT`: what `DELETE_PROJECT` would remove for `{ path }`, so the confirmation
/// can say it: ACK `{ status: 'ok', chats: [{ agent, count }], kept }`. `kept` counts the records in
/// the same folders that stay because they do not name this project. Changes nothing.
pub(super) async fn preview_delete_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    match project_deletion(&ctx, &request).await {
        Ok(deletion) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                (
                    "chats",
                    serde_json::to_value(deletion.chats()).unwrap_or_default(),
                ),
                ("kept", deletion.kept().into()),
            ]),
        ),
        Err(message) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", message.into())]),
        ),
    }
    Ok(())
}

/// `DELETE_PROJECT`: remove the project's chat records - Claude Code's transcripts under
/// `<claude config dir>/projects` and the external agents' under `~/.ai-bridge/harness-sessions` -
/// that name its folder ([`ProjectDeletion`]). A record that names another folder whose storage name
/// is the same, or names none, is kept. This never touches the working directory itself, which is
/// why a project whose directory is already gone from disk can still be deleted (#392 item 6).
pub(super) async fn delete_project(ctx: Ctx, request: Envelope) -> HandlerResult {
    let error = |message: &str| fields([("status", "error".into()), ("error", message.into())]);
    let deletion = match project_deletion(&ctx, &request).await {
        Ok(deletion) => deletion,
        Err(message) => {
            ctx.ack(&request, error(message));
            return Ok(());
        }
    };
    // force: a project already gone (or never written) is not an error - nothing left to do.
    match deletion.apply().await {
        Ok(()) => {
            // A workspace itself stays: it names projects, and the project is only forgotten by
            // Claude. A file that cannot be written is only logged; the conversations are gone.
            let sessions = deletion.session_ids();
            if let Err(error) = ctx.services.workspaces.forget_sessions(&sessions).await {
                tracing::warn!(%error, "could not drop the deleted project's chats from their workspaces");
            }
            ctx.ack(&request, fields([("status", "ok".into())]));
        }
        Err(e) => ctx.ack(&request, error(&e.to_string())),
    }
    Ok(())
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
        std::fs::write(
            folder.join("a.jsonl"),
            json!({ "type": "user", "cwd": working_dir }).to_string(),
        )
        .unwrap();
        let harness = rig
            .paths
            .data_dir()
            .join("harness-sessions")
            .join(crate::projects::normalize_project_path(&working_dir));
        std::fs::create_dir_all(&harness).unwrap();
        std::fs::write(
            harness.join("h.jsonl"),
            json!({ "type": "harness-session", "harness": "opencode", "sessionId": "h", "cwd": working_dir })
                .to_string(),
        )
        .unwrap();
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

    // Two folders whose names flatten to one storage name share Claude's folder and the harness
    // folder. Deleting one project removes its own chats only; the other project's chats and a record
    // that names no folder stay. The confirmation is told the same thing first.
    #[tokio::test]
    async fn delete_project_removes_only_the_chats_that_name_the_project() {
        let rig = TestRig::new();
        let (first, second) = (r"D:\p\a-b", r"D:\p\a_b");
        let storage = crate::projects::normalize_project_path(first);
        assert_eq!(storage, crate::projects::normalize_project_path(second));
        let claude = rig.paths.home().join(".claude/projects").join(&storage);
        let harness = rig.paths.data_dir().join("harness-sessions").join(&storage);
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&harness).unwrap();
        let write = |file: std::path::PathBuf, line: Value| {
            std::fs::write(file, format!("{line}\n")).unwrap();
        };
        write(
            claude.join("first.jsonl"),
            json!({ "type": "user", "cwd": first }),
        );
        write(
            harness.join("second.jsonl"),
            json!({ "type": "harness-session", "harness": "opencode", "sessionId": "second", "cwd": second }),
        );
        write(claude.join("unknown.jsonl"), json!({ "type": "summary" }));

        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "PREVIEW_DELETE_PROJECT",
                    Some("p1"),
                    json!({ "path": first }),
                ),
            )
            .await;
        assert_eq!(
            ack(&rig, "p1"),
            json!({ "requestId": "p1", "status": "ok", "chats": [{ "agent": "claude", "count": 1 }], "kept": 2 })
        );
        assert!(
            claude.join("first.jsonl").exists(),
            "a preview deletes nothing"
        );

        router
            .handle(
                "main",
                envelope("DELETE_PROJECT", Some("d1"), json!({ "path": first })),
            )
            .await;
        assert_eq!(ack(&rig, "d1")["status"], "ok");
        assert!(!claude.join("first.jsonl").exists());
        assert!(
            harness.join("second.jsonl").exists(),
            "the other project's chat"
        );
        assert!(
            claude.join("unknown.jsonl").exists(),
            "a record of no known folder"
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

    fn paths_of(answer: &Value) -> Vec<String> {
        answer["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|project| project["path"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn an_added_folder_is_listed_with_no_chats_and_hiding_it_keeps_the_chats_of_others() {
        let rig = TestRig::new();
        write_transcript(&rig, "-work-app", "/work/app");
        let folder = rig.paths.home().join("fresh");
        std::fs::create_dir_all(&folder).unwrap();
        let fresh = folder.to_string_lossy().into_owned();
        let router = rig.router();

        router
            .handle(
                "main",
                envelope("ADD_PROJECT", Some("a1"), json!({ "path": fresh })),
            )
            .await;
        let added = ack(&rig, "a1");
        assert_eq!(added["status"], "ok");
        assert_eq!(paths_of(&added), [fresh.clone(), "/work/app".to_owned()]);
        let row = &added["projects"][0];
        assert_eq!(row["name"], "fresh");
        assert_eq!(row["sessionCount"], 0);
        assert!(row["lastModified"]
            .as_str()
            .is_some_and(|date| !date.is_empty()));

        router
            .handle(
                "main",
                envelope("HIDE_PROJECT", Some("h1"), json!({ "path": "/work/app" })),
            )
            .await;
        assert_eq!(paths_of(&ack(&rig, "h1")), [fresh.clone()]);
        assert!(
            rig.paths
                .home()
                .join(".claude/projects/-work-app/s1.jsonl")
                .is_file(),
            "hiding deletes nothing"
        );

        // Adding it back brings it, and its chats, back. It has to be a real folder to be added.
        let app = rig.paths.home().join("app");
        std::fs::create_dir_all(&app).unwrap();
        router
            .handle(
                "main",
                envelope("HIDE_PROJECT", Some("h2"), json!({ "path": fresh })),
            )
            .await;
        assert_eq!(paths_of(&ack(&rig, "h2")), Vec::<String>::new());
        router
            .handle(
                "main",
                envelope("ADD_PROJECT", Some("a2"), json!({ "path": fresh })),
            )
            .await;
        assert_eq!(paths_of(&ack(&rig, "a2")), [fresh]);
    }

    #[tokio::test]
    async fn adding_a_folder_that_is_not_there_is_refused() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "ADD_PROJECT",
                    Some("a1"),
                    json!({ "path": "/nowhere/at/all" }),
                ),
            )
            .await;
        assert_eq!(
            ack(&rig, "a1"),
            json!({ "requestId": "a1", "status": "error", "error": "This folder does not exist." })
        );
    }

    #[tokio::test]
    async fn a_folder_the_built_in_agent_recorded_canonicalized_is_one_row_as_the_user_writes_it() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("both");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        let dir = rig
            .services
            .native
            .store
            .directory(&cwd, "11111111-1111-4111-8111-111111111111")
            .unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        std::fs::write(
            dir.join("metadata.json"),
            json!({ "cwd": format!(r"\\?\{cwd}"), "createdAt": "2026-01-01T00:00:00.000Z" })
                .to_string(),
        )
        .unwrap();

        let router = rig.router();
        router
            .handle(
                "main",
                envelope("ADD_PROJECT", Some("a1"), json!({ "path": cwd })),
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
        let payload = list.payload.unwrap();
        let projects = payload["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0]["path"], cwd);
        assert_eq!(projects[0]["name"], "both");
        assert_eq!(projects[0]["sessionCount"], 1);
    }

    #[tokio::test]
    async fn a_folder_with_only_built_in_agent_chats_is_listed() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("native-only");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        let session = "11111111-1111-4111-8111-111111111111";
        let store = &rig.services.native.store;
        let dir = store.directory(&cwd, session).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("journal.jsonl"), "").unwrap();
        std::fs::write(
            dir.join("metadata.json"),
            json!({ "cwd": cwd, "createdAt": "2026-01-01T00:00:00.000Z" }).to_string(),
        )
        .unwrap();
        // A delegated task's record is not a chat of the folder.
        let child = store
            .directory(&cwd, "22222222-2222-4222-8222-222222222222")
            .unwrap();
        std::fs::create_dir_all(&child).unwrap();
        std::fs::write(child.join("journal.jsonl"), "").unwrap();
        std::fs::write(
            child.join("metadata.json"),
            json!({ "cwd": cwd, "delegation": {} }).to_string(),
        )
        .unwrap();

        let router = rig.router();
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
        assert_eq!(payload["projects"][0]["path"], cwd);
        assert_eq!(payload["projects"][0]["sessionCount"], 1);
        assert_eq!(
            payload["projects"][0]["createdAt"],
            "2026-01-01T00:00:00.000Z"
        );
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
