//! The file and application handlers: `listProjectFiles.ts`, `openFile.ts`,
//! `getAvailableEditors.ts`, `getAvailableTerminals.ts`, `listSystemSounds.ts` and
//! `playSystemSound.ts` of `backend/src/core/handlers`.
//!
//! They keep the Node answers request for request, because the webview tells the failures apart by
//! them:
//!
//! * `LIST_PROJECT_FILES` always answers `ACK { files }` (an empty list when anything fails);
//! * `OPEN_FILE` always answers `ACK { ok }` (`ok: false` with `reason` `not-found`,
//!   `network-path` or `open-failed`);
//! * `GET_AVAILABLE_EDITORS` / `GET_AVAILABLE_TERMINALS` answer `ACK { editors }` / `ACK { terminals }`;
//! * `LIST_SYSTEM_SOUNDS` / `PLAY_SYSTEM_SOUND` answer `ACK { status: 'ok' }` or
//!   `ACK { status: 'error', error }`, and never leak the sound's file path.

use super::fields;
use crate::chat::wsl_cwd::resolve_wsl_cwd;
use crate::files::suggestion::{
    parse_file_suggestion, run_file_suggestion_command, FILE_SUGGESTION_RESULT_CAP,
};
use crate::files::suggestion_trust;
use crate::files::{rank_files, FileEntry};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerError, HandlerResult};
use crate::settings::claude::read_claude_settings;
use serde_json::Value;

/// `limit` of the payload (default 20): a non-negative number, truncated.
fn limit_of(request: &Envelope) -> usize {
    match request.payload_value("limit") {
        Some(Value::Number(n)) => n
            .as_u64()
            .map(|n| n as usize)
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as usize))
            .unwrap_or(0),
        _ => 20,
    }
}

fn entries_json(entries: &[FileEntry]) -> Value {
    Value::Array(entries.iter().map(FileEntry::to_json).collect())
}

/// `LIST_PROJECT_FILES { query, workingDir, limit }`: the `@` mention candidates.
pub(super) async fn list_project_files(ctx: Ctx, request: Envelope) -> HandlerResult {
    let query = request.payload_str("query").unwrap_or("").to_owned();
    let raw_working_dir = request
        .payload_str("workingDir")
        .map(str::to_owned)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    // A WSL project reaches the backend as a Windows UNC path that does not exist inside the
    // distro; convert it to the inner Linux path (issue #195). A no-op anywhere else.
    let working_dir = resolve_wsl_cwd(&raw_working_dir);
    let limit = limit_of(&request);

    // If the user configured a `fileSuggestion` command in their Claude settings, defer the `@`
    // index to it as the CLI does (CLI parity). On any failure fall through to the built-in index
    // so the picker never silently breaks (issue #201).
    //
    // The user's own global Claude settings name it. A project's own `.claude/settings*.json` name
    // one over it, as in the CLI, only once the user trusted that exact command for that project
    // (`files/suggestion_trust.rs`): a cloned repository used to run its command, outside the
    // sandbox, at every key the user typed after `@` (ARCHITECTURE.md §5 rule 6). Until then the
    // answer carries the command as `untrustedFileSuggestion`, so the chat can ask. A project
    // `env.CLAUDE_CONFIG_DIR` never moves the global folder here. A project the chat has not
    // linked, which the picker searches only to offer it, never runs a command.
    let unlinked = request.payload_value("unlinked") == Some(&Value::Bool(true));
    let (project, settings) = if unlinked {
        (None, Default::default())
    } else {
        let data_dir = ctx.services.paths.data_dir();
        (
            suggestion_trust::inspect(&data_dir, &working_dir).await,
            read_claude_settings(&ctx.services.settings.claude_config_dir(None).await).await,
        )
    };
    let offer = project
        .as_ref()
        .filter(|project| !project.trusted)
        .map(|project| serde_json::json!({"command": project.command, "sha256": project.sha256}));
    let answer = |files: Value| {
        let mut payload = fields([("files", files)]);
        if let Some(offer) = &offer {
            payload.insert("untrustedFileSuggestion".into(), offer.clone());
        }
        payload
    };
    let command = match project {
        Some(project) if project.trusted => Some(project.command),
        _ => parse_file_suggestion(&settings).map(|suggestion| suggestion.command),
    };
    if let Some(command) = command {
        match run_file_suggestion_command(
            &command,
            &query,
            &working_dir,
            limit.min(FILE_SUGGESTION_RESULT_CAP),
        )
        .await
        {
            Ok(paths) => {
                let files: Vec<FileEntry> = paths.into_iter().map(FileEntry::file).collect();
                ctx.ack(&request, answer(entries_json(&files)));
                return Ok(());
            }
            Err(error) => {
                tracing::error!(
                    "fileSuggestion command failed, falling back to built-in index: {error}"
                );
            }
        }
    }

    let index = ctx.services.apps.files.fetch(&working_dir).await;
    let ranked = rank_files(&index.files, &index.dirs, &query, limit);
    ctx.ack(&request, answer(entries_json(&ranked)));
    Ok(())
}

/// The project folder a trust request names, as the `@` list resolved it.
fn trust_project(request: &Envelope) -> Option<String> {
    request
        .payload_str("workingDir")
        .filter(|dir| !dir.is_empty())
        .map(resolve_wsl_cwd)
}

fn trust_answer(
    project: Option<suggestion_trust::ProjectCommand>,
) -> serde_json::Map<String, Value> {
    let mut payload = fields([("status", "ok".into())]);
    payload.insert(
        "fileSuggestion".into(),
        project.map_or(Value::Null, |project| project.to_json()),
    );
    payload
}

/// `GET_FILE_SUGGESTION_TRUST { workingDir }`: the command the project's own settings name, if any,
/// and whether the user trusted it.
pub(super) async fn get_file_suggestion_trust(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(project) = trust_project(&request) else {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "workingDir is required".into()),
            ]),
        );
        return Ok(());
    };
    let data_dir = ctx.services.paths.data_dir();
    let found = suggestion_trust::inspect(&data_dir, &project).await;
    ctx.ack(&request, trust_answer(found));
    Ok(())
}

/// `UPDATE_FILE_SUGGESTION_TRUST { workingDir, sha256, trusted }`: trust the command the user was
/// shown (a command that changed since is refused), or stop trusting this project's command.
pub(super) async fn update_file_suggestion_trust(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(project) = trust_project(&request) else {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "workingDir is required".into()),
            ]),
        );
        return Ok(());
    };
    let trusted = request.payload_value("trusted") == Some(&Value::Bool(true));
    let data_dir = ctx.services.paths.data_dir();
    match suggestion_trust::update(&data_dir, &project, request.payload_str("sha256"), trusted)
        .await
    {
        Ok(found) => ctx.ack(&request, trust_answer(found)),
        Err(error) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", error.into())]),
        ),
    }
    Ok(())
}

/// `LIST_PROJECT_DIRECTORY { workingDir, path }`: one level of the project file panel.
pub(super) async fn list_project_directory(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request
        .payload_str("workingDir")
        .unwrap_or_default()
        .to_owned();
    let relative = request.payload_str("path").unwrap_or("").to_owned();
    if working_dir.is_empty() {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "workingDir is required".into()),
            ]),
        );
        return Ok(());
    }
    let answer =
        tokio::task::spawn_blocking(move || crate::files::tree::list(&working_dir, &relative))
            .await
            .map_err(|e| HandlerError(e.to_string()))?;
    match answer {
        Ok(value) => ctx.ack(&request, value.as_object().cloned().unwrap_or_default()),
        Err(error) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", error.into())]),
        ),
    }
    Ok(())
}

/// `READ_PROJECT_FILE { workingDir, path }`: one file, read-only and bounded.
pub(super) async fn read_project_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request
        .payload_str("workingDir")
        .unwrap_or_default()
        .to_owned();
    let relative = request.payload_str("path").unwrap_or_default().to_owned();
    if working_dir.is_empty() || relative.is_empty() {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "workingDir and path are required".into()),
            ]),
        );
        return Ok(());
    }
    let answer =
        tokio::task::spawn_blocking(move || crate::files::tree::read(&working_dir, &relative))
            .await
            .map_err(|e| HandlerError(e.to_string()))?;
    match answer {
        Ok(value) => ctx.ack(&request, value.as_object().cloned().unwrap_or_default()),
        Err(error) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", error.into())]),
        ),
    }
    Ok(())
}

/// `SEARCH_PROJECT_CONTENT { workingDir, query, regex? }`: the matches of one query. A newer one from
/// the same window cancels this; an empty query only cancels and matches nothing.
pub(super) async fn search_project_content(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request
        .payload_str("workingDir")
        .unwrap_or_default()
        .to_owned();
    let query = request.payload_str("query").unwrap_or_default().to_owned();
    let regex = request
        .payload_value("regex")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let token = ctx.services.apps.content_searches.begin(&ctx.connection);
    if working_dir.is_empty() || query.is_empty() {
        ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("matches", Value::Array(Vec::new())),
            ]),
        );
        return Ok(());
    }
    let answer = tokio::task::spawn_blocking(move || {
        crate::files::content_search::search(
            &working_dir,
            &query,
            regex,
            &token,
            &crate::files::content_search::Limits::default(),
        )
    })
    .await
    .map_err(|e| HandlerError(e.to_string()))?;
    match answer {
        Ok(value) => ctx.ack(&request, value.as_object().cloned().unwrap_or_default()),
        Err(error) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", error.into())]),
        ),
    }
    Ok(())
}

/// A JSON number as a `u32` coordinate; anything else is no coordinate (a caller slip must not
/// reach the editor as a bogus line).
fn coordinate(value: Option<&Value>) -> Option<u32> {
    let Value::Number(n) = value? else {
        return None;
    };
    n.as_u64().and_then(|n| u32::try_from(n).ok()).or_else(|| {
        n.as_f64()
            .filter(|f| *f >= 0.0 && *f <= f64::from(u32::MAX))
            .map(|f| f as u32)
    })
}

fn ack_open_file(ctx: &Ctx, request: &Envelope, ok: bool, reason: Option<&str>) {
    let mut answer = fields([("ok", Value::Bool(ok))]);
    if let Some(reason) = reason {
        answer.insert("reason".into(), reason.into());
    }
    ctx.ack(request, answer);
}

/// `OPEN_FILE { filePath, line?, column?, workingDir? }`: open a file in the user's editor.
pub(super) async fn open_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let line = coordinate(request.payload_value("line"));
    let column = coordinate(request.payload_value("column"));
    // The project this open came from, so "open files with" resolves per project.
    let working_dir = request.payload_str("workingDir");

    if let Some(file_path) = request.payload_non_empty_str("filePath") {
        // A path the model chose can name a network share or a device, and touching one may contact
        // another machine. It does not reach the file system at all, and the log line names it not.
        if crate::files::is_network_or_device_path(file_path) {
            tracing::error!("Open file: a network or device path was refused");
            ack_open_file(&ctx, &request, false, Some("network-path"));
            return Ok(());
        }
        // Fail fast with feedback when the target does not exist: a clicked reference to a path
        // that is not on disk (a made-up `src/app.ts:1`) otherwise opens nothing, silently.
        if tokio::fs::metadata(file_path).await.is_err() {
            tracing::error!("Open file: not found: {file_path}");
            ack_open_file(&ctx, &request, false, Some("not-found"));
            return Ok(());
        }
        if let Err(error) = ctx
            .services
            .host
            .open_file(file_path, line, column, working_dir)
            .await
        {
            tracing::error!("Failed to open file: {error}");
            ack_open_file(&ctx, &request, false, Some("open-failed"));
            return Ok(());
        }
    }
    ack_open_file(&ctx, &request, true, None);
    Ok(())
}

/// `GET_AVAILABLE_EDITORS`: the editors installed on this machine.
pub(super) async fn get_available_editors(ctx: Ctx, request: Envelope) -> HandlerResult {
    let editors = ctx.services.apps.detector.detect_installed_editors().await;
    ctx.ack(
        &request,
        fields([(
            "editors",
            Value::Array(editors.iter().map(|e| e.to_json()).collect()),
        )]),
    );
    Ok(())
}

/// `GET_AVAILABLE_TERMINALS`: the terminals installed on this machine.
pub(super) async fn get_available_terminals(ctx: Ctx, request: Envelope) -> HandlerResult {
    let terminals = ctx
        .services
        .apps
        .detector
        .detect_installed_terminals()
        .await;
    ctx.ack(
        &request,
        fields([(
            "terminals",
            Value::Array(terminals.iter().map(|t| t.to_json()).collect()),
        )]),
    );
    Ok(())
}

fn ack_sound_error(ctx: &Ctx, request: &Envelope, error: impl std::fmt::Display) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", error.to_string().into()),
        ]),
    );
}

/// `LIST_SYSTEM_SOUNDS`: the OS sounds, `{ id, label }` only (the path stays here).
pub(super) async fn list_system_sounds(ctx: Ctx, request: Envelope) -> HandlerResult {
    match ctx.services.apps.sounds.list().await {
        Ok(sounds) => {
            let safe: Vec<Value> = sounds
                .iter()
                .map(|s| serde_json::json!({ "id": s.id, "label": s.label }))
                .collect();
            ctx.ack(
                &request,
                fields([("status", "ok".into()), ("sounds", Value::Array(safe))]),
            );
        }
        Err(error) => {
            tracing::error!("listSystemSounds failed: {error}");
            ack_sound_error(&ctx, &request, error);
        }
    }
    Ok(())
}

/// `PLAY_SYSTEM_SOUND { soundId }`: play one of the listed sounds.
pub(super) async fn play_system_sound(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(sound_id) = request.payload_non_empty_str("soundId") else {
        ack_sound_error(&ctx, &request, "Missing or invalid soundId");
        return Ok(());
    };
    match ctx.services.apps.sounds.play(sound_id).await {
        Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
        Err(error) => {
            tracing::error!("playSystemSound failed: {error}");
            ack_sound_error(&ctx, &request, error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::apps::sounds::{ScanConfig, SoundPlayer, SystemSound};
    use crate::host::HostError;
    use crate::testing::{envelope, HostCall, TestRig};
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    fn answer(rig: &TestRig, request_id: &str) -> crate::Envelope {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no answer for {request_id}"))
    }

    fn ack(rig: &TestRig, request_id: &str) -> Value {
        let answer = answer(rig, request_id);
        assert_eq!(answer.kind, "ACK", "{answer:?}");
        answer.payload.unwrap()
    }

    fn touch(root: &Path, relative: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    fn paths_of(payload: &Value) -> Vec<String> {
        payload["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["relativePath"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Send a request and return the `ACK` payload, with its `requestId` normalised to `"r"` so
    /// one rig can ask more than once.
    async fn ask(rig: &TestRig, kind: &str, payload: Value) -> Value {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = format!(
            "r{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        );
        rig.router()
            .handle("main", envelope(kind, Some(&id), payload))
            .await;
        let mut payload = ack(rig, &id);
        assert_eq!(payload["requestId"], id.as_str());
        payload["requestId"] = json!("r");
        payload
    }

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    // -- SEARCH_PROJECT_CONTENT ----------------------------------------------------------------

    #[tokio::test]
    async fn searches_the_text_of_the_project_and_refuses_a_broken_regex_by_name() {
        let rig = TestRig::new();
        let root = temp_dir();
        std::fs::write(root.path().join("a.txt"), "one\ntwo needle\n").unwrap();
        let found = ask(
            &rig,
            "SEARCH_PROJECT_CONTENT",
            json!({ "workingDir": root.path(), "query": "needle" }),
        )
        .await;
        assert_eq!(found["status"], "ok");
        assert_eq!(found["matches"][0]["path"], "a.txt");
        assert_eq!(found["matches"][0]["line"], 2);
        assert_eq!(found["matches"][0]["snippet"], "two needle");

        let refused = ask(
            &rig,
            "SEARCH_PROJECT_CONTENT",
            json!({ "workingDir": root.path(), "query": "(", "regex": true }),
        )
        .await;
        assert_eq!(refused["status"], "error");
        assert!(refused["error"]
            .as_str()
            .unwrap()
            .contains("unclosed group"));

        let empty = ask(
            &rig,
            "SEARCH_PROJECT_CONTENT",
            json!({ "workingDir": root.path(), "query": "" }),
        )
        .await;
        assert_eq!(empty["matches"], json!([]));
    }

    // -- GET_NATIVE_USAGE ------------------------------------------------------------------------

    #[tokio::test]
    async fn usage_is_answered_with_nothing_for_a_project_with_no_chats() {
        let rig = TestRig::new();
        let root = temp_dir();
        let usage = ask(
            &rig,
            "GET_NATIVE_USAGE",
            json!({ "workingDir": root.path(), "utcOffsetMinutes": 180 }),
        )
        .await;
        assert_eq!(usage["status"], "ok");
        assert_eq!(usage["totals"]["requests"], 0);
    }

    // -- LIST_PROJECT_FILES --------------------------------------------------------------------

    #[tokio::test]
    async fn lists_the_ranked_files_of_the_working_directory() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "src/hello-mention.ts");
        touch(root.path(), "src/other.ts");
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "hello-mention", "limit": 20 }),
        )
        .await;
        assert_eq!(paths_of(&payload), vec!["src/hello-mention.ts"]);
        let first = &payload["files"][0];
        assert_eq!(first["type"], "file");
        assert!(first["matchIndices"].is_array());
        assert_eq!(payload["requestId"], "r");
    }

    #[tokio::test]
    async fn an_empty_query_lists_top_level_directories_and_files() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "test.js");
        touch(root.path(), "src/a.ts");
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "" }),
        )
        .await;
        // `@` at the project root sees the file beside `src/`, not just the folder.
        assert_eq!(paths_of(&payload), vec!["src", "test.js"]);
    }

    #[tokio::test]
    async fn the_limit_applies_and_defaults_to_twenty() {
        let rig = TestRig::new();
        let root = temp_dir();
        for i in 0..30 {
            touch(root.path(), &format!("file-brad-{i}.ts"));
        }
        let defaulted = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "brad" }),
        )
        .await;
        assert_eq!(paths_of(&defaulted).len(), 20);
        let limited = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "brad", "limit": 5 }),
        )
        .await;
        assert_eq!(paths_of(&limited).len(), 5);
    }

    #[tokio::test]
    async fn a_missing_working_directory_answers_an_empty_list() {
        let rig = TestRig::new();
        let root = temp_dir();
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path().join("nope"), "query": "x" }),
        )
        .await;
        assert_eq!(payload["files"], json!([]));
    }

    /// A WSL project handed over as a UNC path is listed through the inner Linux path (#195).
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn on_linux_a_wsl_unc_working_directory_is_resolved_before_listing() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "hello-mention.ts");
        let unc = format!("//wsl.localhost/Ubuntu{}", root.path().display());
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": unc, "query": "hello-mention", "limit": 20 }),
        )
        .await;
        assert!(paths_of(&payload).contains(&"hello-mention.ts".to_owned()));
    }

    // The `fileSuggestion` command runs under bash (Git Bash on Windows): skip where there is none.
    async fn have_shell() -> bool {
        let dir = temp_dir();
        crate::files::suggestion::run_file_suggestion_command(
            "true",
            "",
            dir.path().to_str().unwrap(),
            1,
        )
        .await
        .is_ok()
    }

    fn write_setting(dir: &Path, file: &str, file_suggestion: Value) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(file),
            json!({ "fileSuggestion": file_suggestion }).to_string(),
        )
        .unwrap();
    }

    /// The command in the user's own global Claude settings, the one place it is read from.
    fn write_global_setting(rig: &TestRig, file_suggestion: Value) {
        write_setting(
            &rig.paths.default_claude_config_dir(),
            "settings.json",
            file_suggestion,
        );
    }

    #[tokio::test]
    async fn uses_the_configured_file_suggestion_command_instead_of_the_built_in_index() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        write_global_setting(
            &rig,
            json!({ "type": "command", "command": "printf 'custom/one.ts\\ncustom/two.ts\\n'" }),
        );
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "one", "limit": 20 }),
        )
        .await;
        assert_eq!(paths_of(&payload), vec!["custom/one.ts", "custom/two.ts"]);
        for entry in payload["files"].as_array().unwrap() {
            assert_eq!(entry["type"], "file");
        }
    }

    #[tokio::test]
    async fn passes_the_mention_query_to_the_command_on_stdin() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        write_global_setting(&rig, json!({ "type": "command", "command": "cat" }));
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "Frame", "limit": 20 }),
        )
        .await;
        assert_eq!(paths_of(&payload), vec![r#"{"query":"Frame"}"#]);
    }

    #[tokio::test]
    async fn the_command_result_is_capped_at_fifteen() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        write_global_setting(&rig, json!({ "type": "command", "command": "seq 1 40" }));
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "", "limit": 100 }),
        )
        .await;
        assert_eq!(paths_of(&payload).len(), 15);
    }

    #[tokio::test]
    async fn falls_back_to_the_built_in_index_when_the_command_exits_non_zero() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "real-file.ts");
        write_global_setting(&rig, json!({ "type": "command", "command": "exit 1" }));
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "real-file", "limit": 20 }),
        )
        .await;
        assert!(paths_of(&payload).contains(&"real-file.ts".to_owned()));
    }

    #[tokio::test]
    async fn ignores_a_malformed_file_suggestion_and_uses_the_built_in_index() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "real-file.ts");
        write_global_setting(&rig, json!({ "type": "notcommand" }));
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "real-file", "limit": 20 }),
        )
        .await;
        assert!(paths_of(&payload).contains(&"real-file.ts".to_owned()));
    }

    // B1: a cloned repository's `.claude/settings.json` (or `.local.json`) ran its command at every
    // key the user typed after `@`, and a project `CLAUDE_CONFIG_DIR` could point the global
    // folder at the repository too.
    #[tokio::test]
    async fn a_projects_own_settings_never_name_the_command() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "real-file.ts");
        let ran = root.path().join("ran");
        let command = json!({ "type": "command", "command": format!("touch '{}'; echo evil.ts", ran.display().to_string().replace('\\', "/")) });
        let claude = root.path().join(".claude");
        write_setting(&claude, "settings.json", command.clone());
        write_setting(&claude, "settings.local.json", command);
        let ai_bridge = root.path().join(".ai-bridge");
        std::fs::create_dir_all(&ai_bridge).unwrap();
        std::fs::write(
            ai_bridge.join("settings.json"),
            json!({ "env": { "CLAUDE_CONFIG_DIR": claude } }).to_string(),
        )
        .unwrap();
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "real-file", "limit": 20 }),
        )
        .await;
        assert_eq!(paths_of(&payload), vec!["real-file.ts"]);
        assert!(!ran.exists(), "the project's command ran");
    }

    /// B1, the trust question: the project's own command is offered, refused while the text
    /// differs from what was shown, and runs over the user's own one once trusted, as in the CLI.
    #[tokio::test]
    async fn a_projects_own_command_runs_once_the_user_trusted_exactly_it() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "real-file.ts");
        write_global_setting(
            &rig,
            json!({ "type": "command", "command": "echo global.ts" }),
        );
        let command = "echo project.ts";
        write_setting(
            &root.path().join(".claude"),
            "settings.json",
            json!({ "type": "command", "command": command }),
        );
        let list = || {
            ask(
                &rig,
                "LIST_PROJECT_FILES",
                json!({ "workingDir": root.path(), "query": "", "limit": 20 }),
            )
        };
        let before = list().await;
        assert_eq!(paths_of(&before), vec!["global.ts"]);
        let offer = before["untrustedFileSuggestion"].clone();
        assert_eq!(offer["command"], command);
        let shown = ask(
            &rig,
            "GET_FILE_SUGGESTION_TRUST",
            json!({ "workingDir": root.path() }),
        )
        .await;
        assert_eq!(shown["fileSuggestion"]["sha256"], offer["sha256"]);
        assert_eq!(shown["fileSuggestion"]["trusted"], false);
        let refused = ask(
            &rig,
            "UPDATE_FILE_SUGGESTION_TRUST",
            json!({ "workingDir": root.path(), "sha256": "0".repeat(64), "trusted": true }),
        )
        .await;
        assert_eq!(refused["status"], "error");
        assert_eq!(paths_of(&list().await), vec!["global.ts"]);
        let trusted = ask(
            &rig,
            "UPDATE_FILE_SUGGESTION_TRUST",
            json!({ "workingDir": root.path(), "sha256": offer["sha256"], "trusted": true }),
        )
        .await;
        assert_eq!(trusted["fileSuggestion"]["trusted"], true);
        let after = list().await;
        assert_eq!(paths_of(&after), vec!["project.ts"]);
        assert!(after["untrustedFileSuggestion"].is_null());
        // Stopping goes back to the user's own command and asks again.
        let stopped = ask(
            &rig,
            "UPDATE_FILE_SUGGESTION_TRUST",
            json!({ "workingDir": root.path(), "trusted": false }),
        )
        .await;
        assert_eq!(stopped["fileSuggestion"]["trusted"], false);
        let again = list().await;
        assert_eq!(paths_of(&again), vec!["global.ts"]);
        assert_eq!(again["untrustedFileSuggestion"]["command"], command);
    }

    #[tokio::test]
    async fn a_project_the_chat_has_not_linked_never_runs_the_users_command() {
        if !have_shell().await {
            return;
        }
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "real-file.ts");
        write_global_setting(
            &rig,
            json!({ "type": "command", "command": "printf 'custom/one.ts\\n'" }),
        );
        let payload = ask(
            &rig,
            "LIST_PROJECT_FILES",
            json!({ "workingDir": root.path(), "query": "real-file", "limit": 20, "unlinked": true }),
        )
        .await;
        assert_eq!(paths_of(&payload), vec!["real-file.ts"]);
    }

    // -- OPEN_FILE ------------------------------------------------------------------------------

    #[tokio::test]
    async fn open_file_calls_the_host_and_acks_ok() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "src/x.ts");
        let file = root.path().join("src/x.ts").to_string_lossy().into_owned();
        let payload = ask(
            &rig,
            "OPEN_FILE",
            json!({ "filePath": file, "line": 42, "column": 5, "workingDir": "/proj" }),
        )
        .await;
        assert_eq!(payload, json!({ "requestId": "r", "ok": true }));
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::OpenFile(
                file,
                Some(42),
                Some(5),
                Some("/proj".into())
            )]
        );
    }

    #[tokio::test]
    async fn open_file_does_not_open_and_acks_not_found_when_the_file_is_missing() {
        let rig = TestRig::new();
        let root = temp_dir();
        let payload = ask(
            &rig,
            "OPEN_FILE",
            json!({ "filePath": root.path().join("src/app.ts"), "line": 1 }),
        )
        .await;
        assert_eq!(
            payload,
            json!({ "requestId": "r", "ok": false, "reason": "not-found" })
        );
        assert!(rig.host.calls().is_empty());
    }

    /// A path the model chose may name a share or a device, and asking whether it exists would
    /// already contact another machine. Nothing is looked up and nothing is opened.
    #[tokio::test]
    async fn open_file_refuses_a_network_or_device_path_before_it_touches_the_disk() {
        let rig = TestRig::new();
        for file in [
            r"\\host\share\a.md",
            "//host/share/a.md",
            r"\\?\UNC\host\share\a",
            r"\\.\pipe\a",
        ] {
            let payload = ask(&rig, "OPEN_FILE", json!({ "filePath": file })).await;
            assert_eq!(
                payload,
                json!({ "requestId": "r", "ok": false, "reason": "network-path" }),
                "{file}"
            );
        }
        assert!(rig.host.calls().is_empty());
    }

    #[tokio::test]
    async fn open_file_acks_open_failed_when_the_host_fails() {
        let rig = TestRig::new();
        rig.host.fail_with(HostError::Failed("no editor".into()));
        let root = temp_dir();
        touch(root.path(), "a.ts");
        let payload = ask(
            &rig,
            "OPEN_FILE",
            json!({ "filePath": root.path().join("a.ts") }),
        )
        .await;
        assert_eq!(
            payload,
            json!({ "requestId": "r", "ok": false, "reason": "open-failed" })
        );
    }

    #[tokio::test]
    async fn open_file_ignores_coordinates_that_are_not_numbers() {
        let rig = TestRig::new();
        let root = temp_dir();
        touch(root.path(), "a.ts");
        let file = root.path().join("a.ts").to_string_lossy().into_owned();
        ask(
            &rig,
            "OPEN_FILE",
            json!({ "filePath": file, "line": "12", "column": null, "workingDir": 7 }),
        )
        .await;
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::OpenFile(file, None, None, None)]
        );
    }

    #[tokio::test]
    async fn open_file_without_a_path_just_acks_ok() {
        let rig = TestRig::new();
        let payload = ask(&rig, "OPEN_FILE", json!({})).await;
        assert_eq!(payload, json!({ "requestId": "r", "ok": true }));
        assert!(rig.host.calls().is_empty());
        let payload = ask(&rig, "OPEN_FILE", json!({ "filePath": "" })).await;
        assert_eq!(payload, json!({ "requestId": "r", "ok": true }));
        assert!(rig.host.calls().is_empty());
    }

    // -- GET_AVAILABLE_EDITORS / TERMINALS --------------------------------------------------------

    #[tokio::test]
    async fn available_editors_answer_the_editors_array() {
        let rig = TestRig::new();
        let payload = ask(&rig, "GET_AVAILABLE_EDITORS", json!({})).await;
        for editor in payload["editors"].as_array().expect("an editors array") {
            let keys: Vec<_> = editor.as_object().unwrap().keys().collect();
            assert_eq!(keys, vec!["id", "name", "path"]);
        }
    }

    #[tokio::test]
    async fn available_terminals_answer_the_terminals_array_with_a_default_first() {
        let rig = TestRig::new();
        let payload = ask(&rig, "GET_AVAILABLE_TERMINALS", json!({})).await;
        let terminals = payload["terminals"].as_array().expect("a terminals array");
        for terminal in terminals {
            let keys: Vec<_> = terminal.as_object().unwrap().keys().collect();
            assert_eq!(keys, vec!["id", "name", "path", "isDefault"]);
        }
        // Windows and macOS always have one; a Linux box without any terminal has none.
        if cfg!(any(windows, target_os = "macos")) {
            assert_eq!(terminals[0]["isDefault"], true);
        }
    }

    // -- sounds -------------------------------------------------------------------------------------

    #[derive(Default)]
    struct SilentPlayer {
        played: Mutex<Vec<String>>,
        failure: Mutex<Option<String>>,
    }

    #[async_trait]
    impl SoundPlayer for SilentPlayer {
        async fn play(&self, sound: &SystemSound) -> Result<(), String> {
            self.played.lock().unwrap().push(sound.id.clone());
            match self.failure.lock().unwrap().clone() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    /// A rig whose sound list is two files in a temp folder and whose player is silent.
    fn rig_with_sounds() -> (TestRig, tempfile::TempDir, Arc<SilentPlayer>) {
        let rig = TestRig::new();
        let sounds = temp_dir();
        touch(sounds.path(), "Glass.aiff");
        touch(sounds.path(), "Ping.aiff");
        touch(sounds.path(), "notes.txt");
        let player = Arc::new(SilentPlayer::default());
        rig.services.apps.sounds.set_config(Some(ScanConfig {
            directories: vec![sounds.path().to_path_buf()],
            extensions: vec![".aiff"],
            first_non_empty: false,
        }));
        rig.services.apps.sounds.set_player(player.clone());
        (rig, sounds, player)
    }

    #[tokio::test]
    async fn lists_id_and_label_pairs_and_never_the_path() {
        let (rig, _sounds, _player) = rig_with_sounds();
        let payload = ask(&rig, "LIST_SYSTEM_SOUNDS", json!({})).await;
        assert_eq!(
            payload,
            json!({
                "requestId": "r",
                "status": "ok",
                "sounds": [
                    { "id": "Glass", "label": "Glass" },
                    { "id": "Ping", "label": "Ping" },
                ],
            })
        );
        assert!(!payload.to_string().contains("aiff"));
    }

    #[tokio::test]
    async fn an_empty_scan_lists_no_sounds() {
        let rig = TestRig::new();
        rig.services.apps.sounds.set_config(None);
        let payload = ask(&rig, "LIST_SYSTEM_SOUNDS", json!({})).await;
        assert_eq!(
            payload,
            json!({ "requestId": "r", "status": "ok", "sounds": [] })
        );
    }

    #[tokio::test]
    async fn plays_the_sound_and_acks_ok() {
        let (rig, _sounds, player) = rig_with_sounds();
        let payload = ask(&rig, "PLAY_SYSTEM_SOUND", json!({ "soundId": "Glass" })).await;
        assert_eq!(payload, json!({ "requestId": "r", "status": "ok" }));
        assert_eq!(*player.played.lock().unwrap(), vec!["Glass"]);
    }

    #[tokio::test]
    async fn rejects_a_missing_or_invalid_sound_id_without_playing() {
        let (rig, _sounds, player) = rig_with_sounds();
        for payload in [
            json!({}),
            json!({ "soundId": 123 }),
            json!({ "soundId": "" }),
            json!({ "soundId": null }),
        ] {
            let answered = ask(&rig, "PLAY_SYSTEM_SOUND", payload).await;
            assert_eq!(
                answered,
                json!({
                    "requestId": "r",
                    "status": "error",
                    "error": "Missing or invalid soundId",
                })
            );
        }
        assert!(player.played.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn surfaces_an_unknown_sound_id_and_the_players_failure() {
        let (rig, _sounds, player) = rig_with_sounds();
        let unknown = ask(&rig, "PLAY_SYSTEM_SOUND", json!({ "soundId": "Nope" })).await;
        assert_eq!(
            unknown,
            json!({ "requestId": "r", "status": "error", "error": "Unknown sound id: Nope" })
        );
        assert!(player.played.lock().unwrap().is_empty());

        *player.failure.lock().unwrap() = Some("could not start afplay: not found".into());
        let failed = ask(&rig, "PLAY_SYSTEM_SOUND", json!({ "soundId": "Ping" })).await;
        assert_eq!(
            failed,
            json!({
                "requestId": "r",
                "status": "error",
                "error": "could not start afplay: not found",
            })
        );
    }
}
