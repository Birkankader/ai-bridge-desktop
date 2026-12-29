//! The session handlers: `getSessions.ts`, `loadSession.ts` + `loadAndSendSession.ts`,
//! `loadPromptHistory.ts`, `deleteSession.ts` and `renameSession.ts`.
//!
//! The ACK/ERROR split is Node's, exactly: a request that is missing what it needs is answered
//! with `ERROR { requestId, error }` where Node did (`GET_SESSIONS`, `LOAD_SESSION`) and with
//! `ACK { requestId, status: "error", error }` where Node did (the rest). Payloads that come from
//! Claude's files stay [`serde_json::Value`], entry for entry.
//!
//! `workingDir` in a request selects that project's Claude config dir
//! (`AppSettings::claude_config_dir(Some(workingDir))`), so a project that overrides
//! `CLAUDE_CONFIG_DIR` in its settings reads its own sessions.

use super::fields;
use crate::native::store::JournalPage;
use crate::projects::working_dir::is_same_working_dir;
use crate::projects::ProjectsStore;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerError, HandlerResult};
use crate::sessions::children::{claude_children, count_claude_children, harness_children};
use crate::sessions::list::{get_sessions_list_where, SessionListOptions, SessionSortKey};
use crate::sessions::load_messages::PaginatedSessionMessages;
use crate::sessions::nested::get_nested_sessions_list_where;
use crate::sessions::prompt_history;
use crate::sessions::title_overrides::{
    remove_session_title_override, write_session_title_override,
};
use crate::sessions::updated::{sessions_updated_payload, ACTION_DELETE, ACTION_RENAME};
use crate::sessions::wsl_path::is_wsl_unc_path;
use crate::sessions::SessionLocations;
use crate::tasks::workflow::reconstruct_workflow_tasks;
use crate::time::iso_now;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Component, Path};

/// What a project inside WSL is told when the app runs on Windows and cannot reach its sessions.
const WSL_HOST_MISMATCH_REASON: &str = "This project is inside WSL, so the Windows app cannot list its past conversations. Open the project from a Windows drive, or use Claude Code in your WSL shell.";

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

/// `typeof payload[key] === 'number'`, as a count: fractions drop, negatives are zero.
fn count_field(request: &Envelope, key: &str) -> Option<usize> {
    let number = request.payload_value(key)?.as_f64()?;
    Some(number.max(0.0) as usize)
}

/// A session id names a file, so it must be a plain file name: no separators, no `..`, and on
/// Windows no drive or stream colon (`path.basename(id) === id`).
fn is_plain_file_name(session_id: &str) -> bool {
    let drive_or_stream = cfg!(windows) && session_id.contains(':');
    !(session_id.contains("..") || session_id.contains(['/', '\\']) || drive_or_stream)
}

/// Whether `file` is a direct child of `dir` once both are resolved.
fn stays_inside(dir: &Path, file: &Path) -> bool {
    file.strip_prefix(dir).is_ok_and(|relative| {
        !relative.as_os_str().is_empty()
            && relative
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
    })
}

/// A Windows-native app cannot reach a WSL project's session files. The project root arrives as a
/// UNC path (`\\wsl.localhost\Ubuntu\home\user\proj`), which (1) encodes differently than the Linux
/// path the in-distro CLI used to name `~/.claude/projects/<encoded>`, and (2) resolves `~/.claude`
/// to the Windows home, not the WSL one - so the lookup would always miss and return an empty list
/// with no explanation. Chat is already blocked on this exact condition with the same guidance
/// (WSL_HOST_MISMATCH in the session driver), so say it here too instead of failing silently
/// (issue #175).
fn is_wsl_host_mismatch(working_dir: &str, windows_host: bool) -> bool {
    windows_host && is_wsl_unc_path(working_dir)
}

// --- GET_SESSIONS --------------------------------------------------------------------------------

/// Which sessions a listing shows, by workspace.
enum Scope {
    /// A workspace's own chats.
    Only(HashSet<String>),
    /// Everything but the chats of the visible workspaces.
    Without(HashSet<String>),
}

impl Scope {
    fn lists(&self, session_id: &str) -> bool {
        match self {
            Self::Only(sessions) => sessions.contains(session_id),
            Self::Without(sessions) => !sessions.contains(session_id),
        }
    }
}

/// `GET_SESSIONS`: one page of a project's sessions, newest first.
///
/// `ACK { requestId, sessions, total, hasMore, nextOffset }`. Paging is opt-in: a request without a
/// limit still gets the whole list, so any caller that has not been taught to page keeps working.
/// `includeNested` merges in the sessions of every working directory below the project.
///
/// Workspaces (R5): a chat that belongs to a workspace is listed under the workspace only.
/// `workspaceId` asks for that workspace's chats - `workingDir` must then be its main project -
/// and without it the chats of every visible workspace are left out (those of a hidden one stay in
/// their project's list). A workspace that includes its project's chats also lists every chat of
/// the main project that no other listed workspace holds. The filter picks which sessions are
/// listed; no entry is changed.
pub(super) async fn get_sessions(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        ctx.error(&request, "workingDir is required");
        return Ok(());
    };
    let snapshot = ctx.services.workspaces.snapshot().await;
    let scope = match request.payload_non_empty_str("workspaceId") {
        Some(workspace_id) => {
            let Some(workspace) = snapshot.workspace(workspace_id) else {
                ctx.error(
                    &request,
                    format!("Environment {workspace_id} was not found"),
                );
                return Ok(());
            };
            if !is_same_working_dir(&workspace.main_project, working_dir) {
                ctx.error(
                    &request,
                    "workingDir must be the main project of the workspace",
                );
                return Ok(());
            }
            let own = snapshot.session_ids_of(workspace_id);
            if workspace.includes_project_chats {
                Scope::Without(&snapshot.visible_session_ids() - &own)
            } else {
                Scope::Only(own)
            }
        }
        None => Scope::Without(snapshot.visible_session_ids()),
    };

    if is_wsl_host_mismatch(working_dir, cfg!(windows)) {
        tracing::error!(
            working_dir,
            "WSL UNC path on a Windows host - returning the host-mismatch notice"
        );
        ctx.ack(
            &request,
            fields([
                ("sessions", json!([])),
                (
                    "serviceError",
                    json!({ "type": MessageType::WSL_HOST_MISMATCH, "reason": WSL_HOST_MISMATCH_REASON }),
                ),
            ]),
        );
        return Ok(());
    }

    // `sessionDir` is attached on BOTH paths, so the panel never has to ask which request produced a
    // row: every session states the directory it belongs to. Without nesting that is always the
    // requested directory itself.
    let include_nested = request.payload_bool("includeNested") == Some(true);
    let options = SessionListOptions {
        offset: count_field(&request, "offset"),
        limit: count_field(&request, "limit"),
    };
    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;

    // `archived` narrows the listing by the archive marks: "hide" leaves the archived chats out,
    // "only" lists nothing else. Anything else, or nothing, lists every chat. The filter picks
    // which sessions are listed, before paging; no row is changed.
    let archive = match request.payload_str("archived") {
        Some(mode @ ("hide" | "only")) => {
            let file = ctx.services.paths.projects_file();
            let archived = ProjectsStore::new(&file).read_archived_sessions().await;
            Some((mode == "only", archived))
        }
        _ => None,
    };
    let archive_lists = |session_id: &str| match &archive {
        Some((only, archived)) => archived.contains_key(session_id) == *only,
        None => true,
    };

    // A workspace's chats all live under its main project, so nothing nested is merged for it.
    let keep =
        |key: &SessionSortKey| scope.lists(&key.session_id) && archive_lists(&key.session_id);
    let native_rows = ctx
        .services
        .native
        .store
        .list(working_dir)
        .map_err(HandlerError)?
        .into_iter()
        .filter(|r| {
            r["sessionId"]
                .as_str()
                .is_some_and(|id| scope.lists(id) && archive_lists(id))
        })
        .collect::<Vec<_>>();
    let all_options = if native_rows.is_empty() {
        options
    } else {
        SessionListOptions::default()
    };
    let page = if include_nested && request.payload_non_empty_str("workspaceId").is_none() {
        get_nested_sessions_list_where(&locations, working_dir, all_options, &keep)
            .await
            .map_err(|error| HandlerError::from(error.to_string()))?
    } else {
        get_sessions_list_where(&locations, working_dir, all_options, &keep).await
    };
    if native_rows.is_empty() {
        let mut rows = serde_json::to_value(&page.sessions).unwrap_or_default();
        if let Some(rows) = rows.as_array_mut() {
            note_claude_children(&locations, working_dir, rows);
        }
        ctx.ack(
            &request,
            fields([
                ("sessions", rows),
                ("total", page.total.into()),
                ("hasMore", page.has_more.into()),
                ("nextOffset", page.next_offset.into()),
            ]),
        );
        return Ok(());
    }
    let mut merged = serde_json::to_value(&page.sessions)
        .unwrap_or_default()
        .as_array()
        .cloned()
        .unwrap_or_default();
    merged.extend(native_rows);
    merged.sort_by(|a, b| {
        b["lastTimestamp"]
            .as_str()
            .unwrap_or("")
            .cmp(a["lastTimestamp"].as_str().unwrap_or(""))
    });
    let total = merged.len();
    let offset = options.offset.unwrap_or(0).min(total);
    let end = offset
        .saturating_add(options.limit.unwrap_or(total))
        .min(total);
    let mut merged = merged[offset..end].to_vec();
    note_claude_children(&locations, working_dir, &mut merged);

    tracing::debug!(
        ?options,
        returned = page.sessions.len(),
        total = page.total,
        include_nested,
        has_more = page.has_more,
        next_offset = page.next_offset,
        "GET_SESSIONS"
    );
    ctx.ack(
        &request,
        fields([
            ("sessions", Value::Array(merged)),
            ("total", total.into()),
            ("hasMore", (end < total).into()),
            ("nextOffset", end.into()),
        ]),
    );
    Ok(())
}

/// A Claude Code row says how many subagents the CLI recorded for it, so the rail can offer them
/// without asking for each chat. One directory read per row of the page.
fn note_claude_children(locations: &SessionLocations, working_dir: &str, rows: &mut [Value]) {
    for row in rows {
        if row["harness"]
            .as_str()
            .is_some_and(|harness| harness != "claude")
        {
            continue;
        }
        let dir = row["sessionDir"].as_str().unwrap_or(working_dir).to_owned();
        let count = row["sessionId"]
            .as_str()
            .map(|id| count_claude_children(&locations.claude_sessions_path(&dir), id))
            .unwrap_or(0);
        if count > 0 {
            row["childCount"] = count.into();
        }
    }
}

/// `GET_CHILD_SESSIONS`: the chats this conversation started, whichever runtime it is on, for the
/// session rail. `ACK { sessions }`, each row naming how it opens (`kind`).
pub(super) async fn get_child_sessions(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(working_dir), Some(session_id)) = (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("sessionId"),
    ) else {
        error_ack(&ctx, &request, "workingDir and sessionId are required");
        return Ok(());
    };
    let rows = if ctx.services.native.store.exists(working_dir, session_id) {
        ctx.services
            .native
            .child_sessions(working_dir, session_id)
            .map_err(HandlerError)?
    } else {
        let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
        let resolved = locations
            .resolve_session_file(working_dir, session_id)
            .await;
        if !resolved.exists {
            Vec::new()
        } else if locations.is_harness_sessions_path(&resolved.dir) {
            let text = tokio::fs::read_to_string(&resolved.file)
                .await
                .unwrap_or_default();
            harness_children(&text, session_id)
        } else {
            claude_children(&resolved.dir, session_id)
        }
    };
    ctx.ack(&request, fields([("sessions", Value::Array(rows))]));
    Ok(())
}

/// `GET_SESSION_PARENT`: the root chat of a built-in child session, or `parent: null`.
pub(super) async fn get_session_parent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(working_dir), Some(session_id)) = (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("sessionId"),
    ) else {
        error_ack(&ctx, &request, "workingDir and sessionId are required");
        return Ok(());
    };
    let parent = ctx
        .services
        .native
        .session_parent(working_dir, session_id)
        .map_err(HandlerError)?;
    ctx.ack(
        &request,
        fields([("parent", parent.unwrap_or(Value::Null))]),
    );
    Ok(())
}

// --- LOAD_SESSION / LOAD_OLDER_MESSAGES ------------------------------------------------------------

/// The limit at and above which a request means "the whole history": the webview's
/// `NO_PAGINATION_LIMIT`, sent when the user turned pagination off. A built-in chat pages by bytes and
/// whole turns, so this is the only value of `limit` it reads.
const NO_PAGINATION_LIMIT: usize = 1_000_000;

/// What `LOAD_SESSION` and `LOAD_OLDER_MESSAGES` ask of [`load_and_send_session`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LoadOptions<'a> {
    /// Cursor for paging: return the page of messages before this uuid. A built-in chat has no uuid
    /// on its records, so its cursor (`oldestUuid` of the page before) is the `seq` of one, as text.
    pub before_uuid: Option<&'a str>,
    /// Page size. `None` is the backend default page. A large value (the webview's
    /// `NO_PAGINATION_LIMIT`) requests the whole active chain when pagination is off.
    pub limit: Option<usize>,
    /// True when serving an older page (`LOAD_OLDER_MESSAGES`): the client prepends the result and
    /// workflow reconstruction is skipped.
    pub is_older_page: bool,
}

/// Load a session's messages (paged), send `SESSION_LOADED`, and rebuild background-workflow state.
/// Shared by `LOAD_SESSION` and reclaim (R1a2), so both honor the same paging contract
/// (`limit`/`beforeUuid`) and cannot drift - a divergence here previously made reclaim ignore the
/// pagination setting.
///
/// `Err` is the message of a transcript that could not be read; nothing was sent then.
pub(crate) async fn load_and_send_session(
    ctx: &Ctx,
    working_dir: &str,
    session_id: &str,
    options: LoadOptions<'_>,
) -> Result<(), String> {
    let (payload, history) = session_page(ctx, working_dir, session_id, options).await?;
    ctx.send(MessageType::SESSION_LOADED, payload);

    // Only on the initial load - older pages would re-run it per page and re-emit tasks.
    if let Some(history) = history.filter(|_| !options.is_older_page) {
        reconstruct_workflows(ctx, session_id, &history.active_chain).await;
    }
    Ok(())
}

/// The payload of `SESSION_LOADED` for this load, and the history it was cut from when the chat is not
/// a built-in one. Reads only: it subscribes nothing and sends nothing.
async fn session_page(
    ctx: &Ctx,
    working_dir: &str,
    session_id: &str,
    options: LoadOptions<'_>,
) -> Result<(Map<String, Value>, Option<PaginatedSessionMessages>), String> {
    if ctx.services.native.store.exists(working_dir, session_id) {
        let page = read_native_page(ctx, working_dir, session_id, options).await?;
        // The chat's own profile and model travel with its history, so the composer chip, the
        // picker and the image capability describe this chat instead of the active profile.
        let model = ctx
            .services
            .native
            .chat_model(Some(working_dir), Some(session_id))
            .unwrap_or(Value::Null);
        let oldest = page
            .records
            .first()
            .and_then(|record| record["seq"].as_u64());
        let mut payload = fields([
            ("sessionId", session_id.into()),
            ("runtimeId", "native".into()),
            ("harness", "native".into()),
            (
                "nativeRunActive",
                ctx.services.native.active(session_id).into(),
            ),
            ("nativeModel", model),
            ("engineEvents", Value::Array(page.records)),
            ("messages", json!([])),
            ("hasMore", page.has_more.into()),
            ("prepend", options.is_older_page.into()),
        ]);
        if let Some(oldest) = oldest {
            payload.insert("oldestUuid".into(), oldest.to_string().into());
        }
        if !page.earlier.is_empty() {
            payload.insert("earlierEngineEvents".into(), Value::Array(page.earlier));
        }
        return Ok((payload, None));
    }
    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
    let result = ctx
        .services
        .session_history
        .load_session_messages(
            &locations,
            working_dir,
            session_id,
            options.before_uuid,
            options.limit,
        )
        .await
        .map_err(|error| error.to_string())?;

    let mut payload = Map::new();
    payload.insert("sessionId".into(), session_id.into());
    let recorded = locations
        .resolve_session_file(working_dir, session_id)
        .await;
    if recorded.harness != "claude" {
        payload.insert("harness".into(), recorded.harness.into());
    }
    // "Not on disk" is only an answer when nothing is running that will write it: a session whose
    // CLI is alive is new, not missing.
    if result.not_found && ctx.services.sessions.get_process(session_id).is_none() {
        payload.insert("notFound".into(), true.into());
    }
    payload.insert("messages".into(), Value::Array(result.messages().to_vec()));
    payload.insert("hasMore".into(), result.has_more.into());
    if let Some(oldest) = &result.oldest_uuid {
        payload.insert("oldestUuid".into(), oldest.as_str().into());
    }
    payload.insert("prepend".into(), options.is_older_page.into());
    if !options.is_older_page {
        let pending: Vec<Value> = ctx
            .services
            .sessions
            .get_session(session_id)
            .map(|session| {
                session
                    .pending_control_requests
                    .values()
                    .cloned()
                    .map(Value::Object)
                    .collect()
            })
            .unwrap_or_default();
        payload.insert("pendingControlRequests".into(), Value::Array(pending));
    }
    // The permission mode found within the newest page (null on an older page, or when the newest
    // page carries none). The webview restores the composer to this on reload instead of the
    // configured default, and treats null as "not confidently known" rather than "unset".
    payload.insert(
        "lastReportedMode".into(),
        result
            .last_reported_mode
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Ok((payload, Some(result)))
}

/// `GET_SESSION_PAGE`: the newest page of a chat, as `LOAD_SESSION` would send it, in the ACK. The
/// window asks for a chat the user is about to open (its tab, a row under the pointer), so this leaves
/// the window's subscription and the session alone. One that cannot be read is an `ERROR`.
pub(super) async fn get_session_page(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(working_dir), Some(session_id)) = (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("sessionId"),
    ) else {
        ctx.error(&request, "workingDir and sessionId are required");
        return Ok(());
    };
    match session_page(&ctx, working_dir, session_id, LoadOptions::default()).await {
        Ok((payload, _)) => ctx.ack(&request, payload),
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

/// The part of a built-in chat's journal this load asks for, read off the async workers: the first
/// read of a long journal goes through all of it once. Paging off is everything, as one read.
async fn read_native_page(
    ctx: &Ctx,
    working_dir: &str,
    session_id: &str,
    options: LoadOptions<'_>,
) -> Result<JournalPage, String> {
    let before_seq = match options.before_uuid {
        Some(cursor) => Some(
            cursor
                .parse::<u64>()
                .map_err(|_| "Invalid native history position.".to_owned())?,
        ),
        None => None,
    };
    let whole = before_seq.is_none()
        && options
            .limit
            .is_some_and(|limit| limit >= NO_PAGINATION_LIMIT);
    let store = ctx.services.native.store.clone();
    let (cwd, id) = (working_dir.to_owned(), session_id.to_owned());
    tokio::task::spawn_blocking(move || {
        if whole {
            return store.read(&cwd, &id).map(|records| JournalPage {
                records,
                earlier: Vec::new(),
                has_more: false,
            });
        }
        store.read_page(&cwd, &id, before_seq)
    })
    .await
    .map_err(|_| "Native conversation could not be read.".to_owned())?
}

/// Rebuild background-workflow state from the transcript so the inline cards and the Background
/// tasks panel populate on reload (the live progress stream is not replayed). Best-effort - never
/// blocks or fails the session load.
///
/// Reconstructs from the WHOLE `active_chain`, not just the page (a workflow's `Workflow` tool_use
/// and its tool_result can be older than the latest page). A workflow with no terminal
/// notification in the transcript counts as running only when the session's CLI says so
/// (the live tracker has it, `WorkflowProgressTracker::is_running`, which is what Node's
/// `isWorkflowRunning(sessionId, toolUseId)` asked); otherwise it was interrupted and comes back
/// `stopped`. One `WORKFLOW_PROGRESS` per task goes to the window that loaded the session.
async fn reconstruct_workflows(ctx: &Ctx, session_id: &str, active_chain: &[Value]) {
    // The tracker, not the session's process: it is the one that saw the workflow's events, and it
    // answers the same whether or not a CLI is attached to the session at this moment.
    let tracker = std::sync::Arc::clone(&ctx.services.workflows);
    let session = session_id.to_owned();
    let is_live = move |tool_use_id: &str| tracker.is_running(&session, tool_use_id);
    let workflows = reconstruct_workflow_tasks(active_chain, Some(&is_live)).await;
    for task in workflows {
        match serde_json::to_value(&task) {
            Ok(Value::Object(payload)) => ctx.send(MessageType::WORKFLOW_PROGRESS, payload),
            _ => tracing::error!(session_id, "workflow reconstruction produced a bad payload"),
        }
    }
}

/// `LOAD_SESSION` and `LOAD_OLDER_MESSAGES` (the same handler, as in Node): subscribe the window to
/// the session, send `SESSION_LOADED`, then `ACK { requestId }`.
///
/// Loading an existing session marks it as spawned, so the next time its CLI starts it uses
/// `--resume`. A transcript that cannot be read is an `ERROR`, not an ACK of an empty history the
/// caller would take for a real one.
pub(super) async fn load_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        ctx.error(&request, "workingDir is required");
        return Ok(());
    };

    if let Some(session_id) = request.payload_non_empty_str("sessionId") {
        let sessions = &ctx.services.sessions;
        sessions.mark_session_as_spawned(session_id);
        sessions.subscribe(&ctx.connection, session_id, Some(working_dir));

        let options = LoadOptions {
            before_uuid: request.payload_str("beforeUuid"),
            limit: count_field(&request, "limit"),
            is_older_page: request.kind == MessageType::LOAD_OLDER_MESSAGES.as_str(),
        };
        if let Err(error) = load_and_send_session(&ctx, working_dir, session_id, options).await {
            tracing::error!(session_id, %error, "failed to load session");
            ctx.error(&request, error);
            return Ok(());
        }
        // A built-in chat that is opened again brings its `search_code` index up to date before
        // its next message. An older page of the same chat starts nothing.
        let older_page = request.kind == MessageType::LOAD_OLDER_MESSAGES.as_str();
        if !older_page && ctx.services.native.store.exists(working_dir, session_id) {
            ctx.services.native.warm_code_index(working_dir);
        }
    }
    ctx.ack(&request, Map::new());
    Ok(())
}

// --- LOAD_PROMPT_HISTORY -------------------------------------------------------------------------

/// `LOAD_PROMPT_HISTORY`: one page of the prompts the user typed in a session, for the composer's
/// up/down-arrow history. `ACK { requestId, status: "ok", entries, hasMore, oldestUuid? }`.
pub(super) async fn load_prompt_history(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(working_dir), Some(session_id)) = (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("sessionId"),
    ) else {
        error_ack(&ctx, &request, "workingDir and sessionId are required");
        return Ok(());
    };

    if ctx.services.native.store.exists(working_dir, session_id) {
        let records = ctx
            .services
            .native
            .store
            .read_turn_starts(working_dir, session_id)
            .map_err(HandlerError)?;
        // A turn the goal started was not typed, so the up arrow does not offer it.
        let entries = records
            .into_iter()
            .filter(|r| r["event"]["type"] == "turn_started" && r["event"]["origin"].is_null())
            .collect::<Vec<_>>();
        ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("entries", Value::Array(entries)),
                ("hasMore", false.into()),
            ]),
        );
        return Ok(());
    }

    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
    let page = prompt_history::load_prompt_history(
        &ctx.services.session_history,
        &locations,
        working_dir,
        session_id,
        request.payload_str("beforeUuid"),
        count_field(&request, "limit"),
    )
    .await;

    let mut ack = fields([
        ("status", "ok".into()),
        ("entries", Value::Array(page.entries)),
        ("hasMore", page.has_more.into()),
    ]);
    if let Some(oldest) = page.oldest_uuid {
        ack.insert("oldestUuid".into(), oldest.into());
    }
    ctx.ack(&request, ack);
    Ok(())
}

// --- DELETE_SESSION ------------------------------------------------------------------------------

/// `DELETE_SESSION`: remove a session's transcript, whichever runtime recorded it, and the title
/// the user gave it, and tell every window.
///
/// A CLI still running for a session whose transcript exists is terminated first: it would keep
/// the transcript open (Windows will not delete an open file) and keep writing into a conversation
/// that no longer exists. (Node left it running.) When there is no transcript the request is an
/// error ack and the CLI is not touched.
pub(super) async fn delete_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        error_ack(&ctx, &request, "Missing sessionId");
        return Ok(());
    };
    // Validate sessionId to prevent path traversal (must be a simple filename component).
    if !is_plain_file_name(session_id) {
        error_ack(&ctx, &request, "Invalid sessionId");
        return Ok(());
    }
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        error_ack(&ctx, &request, "workingDir is required");
        return Ok(());
    };
    if ctx.services.native.store.exists(working_dir, session_id) {
        let roots = super::native::workspace_roots(&ctx, working_dir, session_id)
            .await
            .map_err(HandlerError)?;
        let begun = match ctx
            .services
            .native
            .begin_native_delete(working_dir, session_id)
        {
            Ok(begun) => begun,
            Err(error) => {
                error_ack(&ctx, &request, error);
                return Ok(());
            }
        };
        ctx.services.tasks.limiter().cancel_session(session_id);
        ctx.services.engine.shutdown_session(session_id).await;
        let _operation = match ctx
            .services
            .native
            .checkpoints
            .reserve_delete(session_id, &roots)
        {
            Ok(guard) => guard,
            Err(error) => {
                if begun {
                    if let Err(error) = ctx
                        .services
                        .native
                        .withdraw_native_delete(working_dir, session_id)
                    {
                        tracing::warn!(session_id, %error, "a refused delete keeps the chat closed");
                    }
                }
                error_ack(&ctx, &request, error);
                return Ok(());
            }
        };
        // Before the folder goes, so a writer pass cannot recreate it with the held messages.
        ctx.services.native_queue.forget(session_id);
        match ctx
            .services
            .native
            .finish_native_delete(working_dir, session_id)
        {
            Ok(()) => {
                ctx.services.native.clear_grants(session_id);
                ctx.services.native.mcp.close_chat(session_id);
                // The test browser its commands opened goes with it, without holding this answer.
                let chat = session_id.to_owned();
                std::thread::spawn(move || crate::native::pack::close_browsers(Some(&chat)));
            }
            Err(error) => {
                error_ack(&ctx, &request, error);
                return Ok(());
            }
        }
        ctx.services
            .scheduled
            .cancel_schedules_for_session(session_id)
            .await
            .map_err(|e| HandlerError(e.to_string()))?;
        ctx.services.workspaces.forget_session(session_id).await?;
        forget_session_marks(&ctx, session_id).await;
        ctx.broadcast(
            MessageType::SESSIONS_UPDATED,
            sessions_updated_payload(ACTION_DELETE, json!({"sessionId":session_id})),
        );
        ctx.ack(&request, fields([("status", "ok".into())]));
        return Ok(());
    }

    // Whichever runtime recorded it: Claude's projects dir or the harness store.
    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
    let resolved = locations
        .resolve_session_file(working_dir, session_id)
        .await;
    let session_file = resolved.dir.join(format!("{session_id}.jsonl"));
    if !stays_inside(&resolved.dir, &session_file) {
        error_ack(&ctx, &request, "Invalid sessionId");
        return Ok(());
    }

    // Only a conversation that is on disk is being deleted. For one that is not (a CLI that has not
    // written its first line yet, an id typed wrong), `unlink` below fails and the request is an
    // error ack, as in Node - and the CLI that may be running must not pay for it.
    if resolved.exists {
        ctx.services.engine.shutdown_session(session_id).await;
    }

    if let Err(error) = tokio::fs::remove_file(&session_file).await {
        error_ack(&ctx, &request, error);
        return Ok(());
    }

    // Drop any stored title override so a future session reusing this id does not inherit a stale
    // custom title.
    if let Err(error) = remove_session_title_override(&resolved.dir, session_id).await {
        tracing::warn!(session_id, %error, "could not drop the deleted session's title");
    }

    // Reservations are bound to the session, so they die with it - otherwise a pending "send later"
    // would fire into a conversation that no longer exists (`cancelSchedulesForSession`).
    let schedules = ctx
        .services
        .scheduled
        .cancel_schedules_for_session(session_id)
        .await;

    // And so does its place in a workspace (R5). The conversation is gone either way, so a file
    // that cannot be written is only logged.
    if let Err(error) = ctx.services.workspaces.forget_session(session_id).await {
        tracing::warn!(session_id, %error, "could not drop the deleted session from its workspace");
    }

    forget_session_marks(&ctx, session_id).await;

    // A reservation file that cannot be rewritten is an `ACK { status: 'error' }` like every other
    // failure of this request (`deleteSession.ts` put it in the same `try`): the page reads the
    // status of the ack, and an `ERROR` is not one it looks at. The transcript is gone by now, and
    // no window is told it was deleted.
    if let Err(error) = schedules {
        error_ack(&ctx, &request, error);
        return Ok(());
    }

    ctx.broadcast(
        MessageType::SESSIONS_UPDATED,
        sessions_updated_payload(ACTION_DELETE, json!({ "sessionId": session_id })),
    );
    ctx.ack(&request, fields([("status", "ok".into())]));
    Ok(())
}

// --- Chat marks ----------------------------------------------------------------------------------

/// `{ pinnedSessions, seenSessions, seenSince }`, as every window draws them.
async fn session_marks_payload(ctx: &Ctx) -> Map<String, Value> {
    let file = ctx.services.paths.projects_file();
    let marks = ProjectsStore::new(&file)
        .read_session_marks(&iso_now())
        .await;
    match serde_json::to_value(marks) {
        Ok(Value::Object(payload)) => payload,
        _ => Map::new(),
    }
}

/// `GET_SESSION_MARKS`: `ACK { pinnedSessions, seenSessions, seenSince }`.
pub(super) async fn get_session_marks(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = session_marks_payload(&ctx).await;
    ctx.ack(&request, payload);
    Ok(())
}

/// Answers a change to a mark, and tells every window: another one may show the same chat.
async fn answer_mark_change(ctx: &Ctx, request: &Envelope, ok: bool) {
    let mut payload = session_marks_payload(ctx).await;
    ctx.broadcast(MessageType::SESSION_MARKS_CHANGED, payload.clone());
    payload.insert("status".into(), if ok { "ok" } else { "error" }.into());
    ctx.ack(request, payload);
}

/// `SET_SESSION_PINNED { sessionId, pinned, place?, before? }`: a pinned chat is listed above the
/// environments. `place` (`{ workingDir, title?, workspace? }`) says where the chat is, so the rail
/// can list it without loading its environment; `before` the pinned chat it goes before.
pub(super) async fn set_session_pinned(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        error_ack(&ctx, &request, "Missing sessionId");
        return Ok(());
    };
    let pinned = request.payload_bool("pinned") == Some(true);
    let file = ctx.services.paths.projects_file();
    let ok = ProjectsStore::new(&file)
        .set_session_pinned_at(
            session_id,
            pinned,
            request.payload_value("place"),
            request.payload_non_empty_str("before"),
        )
        .await;
    answer_mark_change(&ctx, &request, ok).await;
    Ok(())
}

/// `SET_SESSION_ARCHIVED { sessionId, archived }`: an archived chat is left off the session rail
/// (and unpinned). The chat itself, its transcript or journal, is not touched.
pub(super) async fn set_session_archived(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        error_ack(&ctx, &request, "Missing sessionId");
        return Ok(());
    };
    let archived_at = (request.payload_bool("archived") == Some(true)).then(iso_now);
    let file = ctx.services.paths.projects_file();
    let ok = ProjectsStore::new(&file)
        .set_session_archived(session_id, archived_at.as_deref())
        .await;
    answer_mark_change(&ctx, &request, ok).await;
    Ok(())
}

/// `SET_SESSION_SEEN { sessionId, seenAt }`: the chat is on screen at this time.
pub(super) async fn set_session_seen(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(session_id), Some(seen_at)) = (
        request.payload_non_empty_str("sessionId"),
        request.payload_non_empty_str("seenAt"),
    ) else {
        error_ack(&ctx, &request, "Missing sessionId or seenAt");
        return Ok(());
    };
    let file = ctx.services.paths.projects_file();
    let ok = ProjectsStore::new(&file)
        .set_session_seen(session_id, seen_at)
        .await;
    answer_mark_change(&ctx, &request, ok).await;
    Ok(())
}

/// The chat is gone, so its marks are. The conversation is deleted either way, so a file that cannot
/// be written is only logged.
async fn forget_session_marks(ctx: &Ctx, session_id: &str) {
    let file = ctx.services.paths.projects_file();
    if !ProjectsStore::new(&file).forget_session(session_id).await {
        tracing::warn!(session_id, "could not drop the deleted session's marks");
    }
}

// --- RENAME_SESSION ------------------------------------------------------------------------------

/// `RENAME_SESSION`: remember the title the user typed for a session and tell every window.
pub(super) async fn rename_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let session_id = request.payload_non_empty_str("sessionId");
    let title = request
        .payload_str("title")
        .map(crate::sessions::js::js_trim)
        .filter(|title| !title.is_empty());
    let working_dir = request.payload_non_empty_str("workingDir");
    let (Some(session_id), Some(title), Some(working_dir)) = (session_id, title, working_dir)
    else {
        error_ack(
            &ctx,
            &request,
            "sessionId, title, and workingDir are required",
        );
        return Ok(());
    };

    if !is_plain_file_name(session_id) {
        error_ack(&ctx, &request, "Invalid sessionId");
        return Ok(());
    }
    if ctx.services.native.store.exists(working_dir, session_id) {
        match ctx
            .services
            .native
            .store
            .rename(working_dir, session_id, title)
        {
            Ok(()) => {}
            Err(error) => {
                error_ack(&ctx, &request, error);
                return Ok(());
            }
        }
        ctx.broadcast(
            MessageType::SESSIONS_UPDATED,
            sessions_updated_payload(ACTION_RENAME, json!({"sessionId":session_id,"title":title})),
        );
        ctx.ack(&request, fields([("status", "ok".into())]));
        return Ok(());
    }

    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
    let resolved = locations
        .resolve_session_file(working_dir, session_id)
        .await;
    let session_file = resolved.dir.join(format!("{session_id}.jsonl"));
    if !stays_inside(&resolved.dir, &session_file) || !resolved.exists {
        error_ack(&ctx, &request, "Session not found");
        return Ok(());
    }

    if let Err(error) = write_session_title_override(&resolved.dir, session_id, title).await {
        error_ack(&ctx, &request, error);
        return Ok(());
    }

    ctx.broadcast(
        MessageType::SESSIONS_UPDATED,
        sessions_updated_payload(
            ACTION_RENAME,
            json!({ "sessionId": session_id, "title": title }),
        ),
    );
    ctx.ack(&request, fields([("status", "ok".into())]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::normalize_project_path;
    use crate::protocol::Envelope;
    use crate::sessions::title_overrides::{read_session_title_overrides, OVERRIDES_FILE};
    use crate::sessions::LiveProcess;
    use crate::testing::{envelope, TestRig};
    use async_trait::async_trait;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn native_history_routes_and_a_torn_sibling_do_not_hide_legacy_sessions() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-history-routing");
        let legacy = transcripts_dir(&rig, &cwd);
        write_transcript(
            &legacy,
            "legacy",
            &conversation("Legacy title", "2025-01-02T00:00:00Z"),
        );
        let mut journal = rig
            .services
            .native
            .store
            .open(&cwd, "native-history")
            .unwrap();
        let original = journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"native-user","content":"Native title"}),
                Some(json!({"raw":{"unknown":[1,2,3]}})),
            )
            .unwrap();
        drop(journal);
        let broken = rig.services.native.store.open(&cwd, "broken").unwrap();
        let broken_file = broken.dir.join("journal.jsonl");
        drop(broken);
        std::fs::write(&broken_file, "{torn\n").unwrap();
        request(&rig, "GET_SESSIONS", "list", json!({"workingDir":cwd})).await;
        let list = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.payload.as_ref().is_some_and(|p| p["requestId"] == "list"))
            .unwrap()
            .payload
            .unwrap();
        assert_eq!(list["total"], 3);
        let rows = list["sessions"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["sessionId"] == "legacy"));
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == "broken" && r["historyError"].is_string()));
        request(
            &rig,
            "LOAD_SESSION",
            "load",
            json!({"workingDir":cwd,"sessionId":"native-history"}),
        )
        .await;
        let loaded = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "SESSION_LOADED")
            .unwrap()
            .payload
            .unwrap();
        assert_eq!(loaded["engineEvents"], json!([original]));
        assert_eq!(loaded["harness"], "native");
        assert_eq!(loaded["nativeRunActive"], false);
        request(
            &rig,
            "RENAME_SESSION",
            "rename",
            json!({"workingDir":cwd,"sessionId":"native-history","title":"Renamed native"}),
        )
        .await;
        assert!(rig
            .services
            .native
            .store
            .list(&cwd)
            .unwrap()
            .iter()
            .any(|r| r["sessionId"] == "native-history" && r["title"] == "Renamed native"));
        request(
            &rig,
            "DELETE_SESSION",
            "delete",
            json!({"workingDir":cwd,"sessionId":"native-history"}),
        )
        .await;
        assert!(!rig.services.native.store.exists(&cwd, "native-history"));
        assert!(legacy.join("legacy.jsonl").is_file());
        assert_eq!(std::fs::read_to_string(broken_file).unwrap(), "{torn\n");
    }

    #[tokio::test]
    async fn a_long_native_chat_opens_on_its_newest_turns_and_pages_back_to_the_first() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-paging");
        let mut journal = rig.services.native.store.open(&cwd, "long").unwrap();
        journal
            .append(
                "run-0",
                json!({"type":"goal_set","goalId":"g","objective":"ship","status":"active","turnsUsed":0}),
                None,
            )
            .unwrap();
        let text = "x".repeat(32 * 1024);
        for turn in 0..100 {
            let run = format!("run-{turn}");
            journal
                .append(
                    &run,
                    json!({"type":"turn_started","messageId":format!("u{turn}"),"content":"go"}),
                    None,
                )
                .unwrap();
            journal
                .append(
                    &run,
                    json!({"type":"text_delta","messageId":format!("a{turn}"),"text":text}),
                    Some(json!({"raw":{"frame":turn}})),
                )
                .unwrap();
            journal
                .append(
                    &run,
                    json!({"type":"turn_ended","status":"completed"}),
                    None,
                )
                .unwrap();
        }
        drop(journal);
        let all = rig.services.native.store.read(&cwd, "long").unwrap();
        let loaded = |rig: &TestRig| -> Vec<Value> {
            rig.sink
                .sent_to("main")
                .into_iter()
                .filter(|e| e.kind == "SESSION_LOADED")
                .map(|e| e.payload.unwrap())
                .collect()
        };

        request(
            &rig,
            "LOAD_SESSION",
            "load",
            json!({"workingDir":cwd,"sessionId":"long"}),
        )
        .await;
        let first = loaded(&rig).pop().unwrap();
        assert_eq!(first["hasMore"], true);
        assert_eq!(first["prepend"], false);
        let newest = first["engineEvents"].as_array().unwrap();
        assert!(newest.len() < all.len() / 2);
        assert_eq!(newest[0]["event"]["type"], "turn_started");
        assert_eq!(first["oldestUuid"], newest[0]["seq"].to_string());
        assert_eq!(first["earlierEngineEvents"], json!([all[0]]));

        let mut pages = vec![newest.clone()];
        let mut cursor = first["oldestUuid"].as_str().unwrap().to_owned();
        let mut more = true;
        while more {
            request(
                &rig,
                "LOAD_OLDER_MESSAGES",
                "older",
                json!({"workingDir":cwd,"sessionId":"long","beforeUuid":cursor}),
            )
            .await;
            let page = loaded(&rig).pop().unwrap();
            assert_eq!(page["prepend"], true);
            assert!(page.get("earlierEngineEvents").is_none());
            pages.push(page["engineEvents"].as_array().unwrap().clone());
            more = page["hasMore"] == true;
            cursor = page["oldestUuid"].as_str().unwrap().to_owned();
        }
        let joined: Vec<Value> = pages.into_iter().rev().flatten().collect();
        assert_eq!(joined, all);

        // Paging off is everything at once, with nothing left to ask for.
        request(
            &rig,
            "LOAD_SESSION",
            "whole",
            json!({"workingDir":cwd,"sessionId":"long","limit":1_000_000}),
        )
        .await;
        let whole = loaded(&rig).pop().unwrap();
        assert_eq!(whole["hasMore"], false);
        assert_eq!(whole["engineEvents"], json!(all));
        assert!(whole.get("earlierEngineEvents").is_none());

        // A cursor that names no record is refused, not answered with the wrong history.
        request(
            &rig,
            "LOAD_OLDER_MESSAGES",
            "bad",
            json!({"workingDir":cwd,"sessionId":"long","beforeUuid":"not-a-seq"}),
        )
        .await;
        assert!(rig
            .sink
            .sent_to("main")
            .iter()
            .any(|e| e.kind == "ERROR"
                && e.payload.as_ref().is_some_and(|p| p["requestId"] == "bad")));
    }

    /// Where the CLI keeps the transcripts of `working_dir` when nothing overrides it.
    fn transcripts_dir(rig: &TestRig, working_dir: &str) -> PathBuf {
        rig.paths
            .home()
            .join(".claude")
            .join("projects")
            .join(normalize_project_path(working_dir))
    }

    fn write_transcript(dir: &Path, session_id: &str, lines: &[Value]) {
        std::fs::create_dir_all(dir).unwrap();
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(dir.join(format!("{session_id}.jsonl")), text.join("\n")).unwrap();
    }

    /// A user prompt and a reply, the reply last at `last`.
    fn conversation(title: &str, last: &str) -> Vec<Value> {
        vec![
            json!({
                "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z",
                "message": { "content": [{ "type": "text", "text": title }] },
            }),
            json!({
                "uuid": "a1", "parentUuid": "u1", "type": "assistant", "timestamp": last,
                "message": { "content": [{ "type": "text", "text": "reply" }] },
            }),
        ]
    }

    fn turns() -> Vec<Value> {
        vec![
            json!({ "type": "user", "uuid": "u1", "permissionMode": "plan" }),
            json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
            json!({ "type": "user", "uuid": "u2", "parentUuid": "a1", "permissionMode": "bypassPermissions" }),
            json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u2" }),
        ]
    }

    async fn request(rig: &TestRig, kind: &str, id: &str, payload: Value) {
        rig.router()
            .handle("main", envelope(kind, Some(id), payload))
            .await;
    }

    /// Everything sent to the window, apart from the connection greeting.
    fn sent(rig: &TestRig) -> Vec<Envelope> {
        rig.sink
            .sent_to("main")
            .into_iter()
            .filter(|e| e.kind != "BRIDGE_READY")
            .collect()
    }

    fn kinds(rig: &TestRig) -> Vec<String> {
        sent(rig).into_iter().map(|e| e.kind).collect()
    }

    fn payload_of(rig: &TestRig, kind: &str) -> Value {
        sent(rig)
            .into_iter()
            .find(|e| e.kind == kind)
            .unwrap_or_else(|| panic!("no {kind} was sent"))
            .payload
            .unwrap()
    }

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    }

    struct FakeProcess {
        terminations: AtomicUsize,
    }

    impl FakeProcess {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                terminations: AtomicUsize::new(0),
            })
        }
    }

    #[async_trait]
    impl LiveProcess for FakeProcess {
        fn pid(&self) -> Option<u32> {
            Some(4242)
        }
        fn is_writable(&self) -> bool {
            true
        }
        async fn terminate(&self) {
            self.terminations.fetch_add(1, Ordering::SeqCst);
        }
        fn is_workflow_running(&self, _tool_use_id: &str) -> bool {
            false
        }
        fn interrupt(&self) -> bool {
            true
        }
    }

    // --- GET_SESSIONS ----------------------------------------------------------------------------

    #[tokio::test]
    async fn get_sessions_without_a_working_dir_is_an_error_and_lists_nothing() {
        let rig = TestRig::new();
        request(&rig, "GET_SESSIONS", "r1", json!({})).await;
        assert_eq!(kinds(&rig), vec!["ERROR"]);
        assert_eq!(
            payload_of(&rig, "ERROR"),
            json!({ "requestId": "r1", "error": "workingDir is required" })
        );
    }

    #[test]
    fn a_wsl_project_on_a_windows_host_is_a_host_mismatch_in_either_slash_style() {
        for path in [
            "\\\\wsl.localhost\\Ubuntu\\home\\yhk\\ccg-test",
            "//wsl.localhost/Ubuntu/home/yhk/ccg-test",
        ] {
            assert!(is_wsl_host_mismatch(path, true), "{path}");
            assert!(
                !is_wsl_host_mismatch(path, false),
                "{path}: not on other hosts"
            );
        }
        assert!(!is_wsl_host_mismatch("C:\\Users\\yhk\\proj", true));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn get_sessions_for_a_wsl_project_explains_itself_instead_of_listing() {
        let rig = TestRig::new();
        request(
            &rig,
            "GET_SESSIONS",
            "r1",
            json!({ "workingDir": "\\\\wsl.localhost\\Ubuntu\\home\\yhk\\ccg-test" }),
        )
        .await;
        let ack = payload_of(&rig, "ACK");
        assert_eq!(ack["requestId"], "r1");
        assert_eq!(ack["sessions"], json!([]));
        assert_eq!(ack["serviceError"]["type"], "WSL_HOST_MISMATCH");
        let reason = ack["serviceError"]["reason"].as_str().unwrap();
        assert!(reason.contains("WSL"));
        // There is no launcher any more: a hint that names `ai-bridge` (or upstream `ccg`) would
        // send the user to a command that does not exist.
        assert!(!reason.contains("`ai-bridge`") && !reason.contains("`ccg`"));
        assert!(ack.get("total").is_none());
    }

    #[tokio::test]
    async fn get_sessions_answers_with_the_page_and_the_paging_fields_in_node_order() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        write_transcript(&dir, "s1", &conversation("One", "2025-01-01T00:00:00Z"));
        write_transcript(&dir, "s2", &conversation("Two", "2025-01-02T00:00:00Z"));
        write_transcript(&dir, "s3", &conversation("Three", "2025-01-03T00:00:00Z"));

        request(
            &rig,
            "GET_SESSIONS",
            "r1",
            json!({ "workingDir": project, "limit": 2 }),
        )
        .await;

        let ack = payload_of(&rig, "ACK");
        assert_eq!(
            keys(&ack),
            vec!["requestId", "sessions", "total", "hasMore", "nextOffset"]
        );
        assert_eq!(ack["requestId"], "r1");
        assert_eq!(ack["total"], 3);
        assert_eq!(ack["hasMore"], true);
        assert_eq!(ack["nextOffset"], 2);
        let titles: Vec<_> = ack["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, vec!["Three", "Two"]);
        assert_eq!(ack["sessions"][0]["sessionId"], "s3");
        assert_eq!(ack["sessions"][0]["sessionDir"], json!(project));
        assert_eq!(
            keys(&ack["sessions"][0]),
            vec![
                "sessionId",
                "sessionDir",
                "title",
                "lastTimestamp",
                "createdAt",
                "messageCount",
                "isSidechain"
            ]
        );
    }

    #[tokio::test]
    async fn get_sessions_continues_from_the_next_offset_and_without_a_limit_lists_everything() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        for (id, day) in [("a", 5), ("b", 4), ("c", 3)] {
            write_transcript(
                &dir,
                id,
                &conversation(id, &format!("2025-01-0{day}T00:00:00Z")),
            );
        }

        request(
            &rig,
            "GET_SESSIONS",
            "all",
            json!({ "workingDir": project }),
        )
        .await;
        request(
            &rig,
            "GET_SESSIONS",
            "page",
            json!({ "workingDir": project, "offset": 1, "limit": 1 }),
        )
        .await;

        let acks: Vec<_> = sent(&rig).into_iter().filter(|e| e.kind == "ACK").collect();
        let all = acks[0].payload.as_ref().unwrap();
        assert_eq!(all["sessions"].as_array().unwrap().len(), 3);
        assert_eq!(all["hasMore"], false);
        let page = acks[1].payload.as_ref().unwrap();
        assert_eq!(page["sessions"][0]["sessionId"], "b");
        assert_eq!(page["nextOffset"], 2);
        assert_eq!(page["hasMore"], true);
    }

    #[tokio::test]
    async fn get_sessions_merges_the_nested_directories_only_when_asked_to() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let nested = format!("{project}{}sub", std::path::MAIN_SEPARATOR);
        for (dir, id, last) in [
            (&project, "root-a", "2025-01-01T00:00:00Z"),
            (&nested, "sub-a", "2025-01-02T00:00:00Z"),
        ] {
            // The projects list learns a directory from a transcript's `cwd`.
            let mut lines = conversation(id, last);
            lines.insert(0, json!({ "type": "user", "uuid": "c", "cwd": dir }));
            write_transcript(&transcripts_dir(&rig, dir), id, &lines);
        }

        request(
            &rig,
            "GET_SESSIONS",
            "flat",
            json!({ "workingDir": project }),
        )
        .await;
        request(
            &rig,
            "GET_SESSIONS",
            "nested",
            json!({ "workingDir": project, "includeNested": true }),
        )
        .await;

        let acks: Vec<_> = sent(&rig).into_iter().filter(|e| e.kind == "ACK").collect();
        let ids = |ack: &Envelope| -> Vec<String> {
            ack.payload.as_ref().unwrap()["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    format!(
                        "{}@{}",
                        s["sessionId"].as_str().unwrap(),
                        s["sessionDir"].as_str().unwrap()
                    )
                })
                .collect()
        };
        assert_eq!(ids(&acks[0]), vec![format!("root-a@{project}")]);
        assert_eq!(
            ids(&acks[1]),
            vec![format!("sub-a@{nested}"), format!("root-a@{project}")]
        );
    }

    #[tokio::test]
    async fn get_sessions_reads_the_config_dir_the_projects_own_settings_choose() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let elsewhere = rig.project_dir("elsewhere");
        rig.services
            .settings
            .save_env_var_to_scope("CLAUDE_CONFIG_DIR", Some(&elsewhere), true, Some(&project))
            .await;
        let dir = Path::new(&elsewhere)
            .join("projects")
            .join(normalize_project_path(&project));
        write_transcript(
            &dir,
            "mine",
            &conversation("From the override", "2025-01-01T00:00:00Z"),
        );
        // The default location holds another session that must not be listed.
        write_transcript(
            &transcripts_dir(&rig, &project),
            "default",
            &conversation("From ~/.claude", "2025-01-02T00:00:00Z"),
        );

        request(&rig, "GET_SESSIONS", "r1", json!({ "workingDir": project })).await;
        let ack = payload_of(&rig, "ACK");
        assert_eq!(ack["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(ack["sessions"][0]["sessionId"], "mine");
    }

    #[tokio::test]
    async fn get_sessions_for_a_project_with_no_sessions_is_an_empty_page() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(&rig, "GET_SESSIONS", "r1", json!({ "workingDir": project })).await;
        assert_eq!(
            payload_of(&rig, "ACK"),
            json!({ "requestId": "r1", "sessions": [], "total": 0, "hasMore": false, "nextOffset": 0 })
        );
    }

    // --- LOAD_SESSION / LOAD_OLDER_MESSAGES ---------------------------------------------------------

    #[tokio::test]
    async fn get_session_page_answers_what_a_load_would_send_and_touches_no_session() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "s1", &turns());
        let asked = json!({ "workingDir": project, "sessionId": "s1" });

        request(&rig, "GET_SESSION_PAGE", "page", asked.clone()).await;
        assert_eq!(kinds(&rig), vec!["ACK"]);
        let mut page = payload_of(&rig, "ACK");
        assert_eq!(rig.services.sessions.get_session_count(), 0);
        assert_eq!(rig.services.sessions.subscribed_session("main"), None);
        assert!(!rig.services.sessions.was_spawned("s1"));

        request(&rig, "LOAD_SESSION", "load", asked).await;
        page.as_object_mut().unwrap().remove("requestId");
        assert_eq!(page, payload_of(&rig, "SESSION_LOADED"));

        request(
            &rig,
            "GET_SESSION_PAGE",
            "bad",
            json!({ "sessionId": "s1" }),
        )
        .await;
        assert_eq!(payload_of(&rig, "ERROR")["requestId"], "bad");
    }

    #[tokio::test]
    async fn load_session_without_a_working_dir_is_an_error() {
        let rig = TestRig::new();
        request(&rig, "LOAD_SESSION", "r1", json!({ "sessionId": "s1" })).await;
        assert_eq!(kinds(&rig), vec!["ERROR"]);
        assert_eq!(
            payload_of(&rig, "ERROR"),
            json!({ "requestId": "r1", "error": "workingDir is required" })
        );
    }

    #[tokio::test]
    async fn load_session_without_a_session_id_just_acks() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(&rig, "LOAD_SESSION", "r1", json!({ "workingDir": project })).await;
        assert_eq!(kinds(&rig), vec!["ACK"]);
        assert_eq!(payload_of(&rig, "ACK"), json!({ "requestId": "r1" }));
        assert_eq!(rig.services.sessions.get_session_count(), 0);
    }

    #[tokio::test]
    async fn load_session_subscribes_marks_it_spawned_sends_the_history_then_acks() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "s1", &turns());

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;

        assert_eq!(kinds(&rig), vec!["SESSION_LOADED", "ACK"]);
        let loaded = &sent(&rig)[0];
        // A reply to this window, not a session broadcast: the session id rides in the payload.
        assert_eq!(
            (loaded.request_id.as_deref(), loaded.session_id.as_deref()),
            (None, None)
        );
        let payload = loaded.payload.as_ref().unwrap();
        assert_eq!(
            keys(payload),
            vec![
                "sessionId",
                "messages",
                "hasMore",
                "oldestUuid",
                "prepend",
                "pendingControlRequests",
                "lastReportedMode"
            ]
        );
        assert_eq!(payload["sessionId"], "s1");
        assert_eq!(payload["messages"], json!(turns()));
        assert_eq!(payload["hasMore"], false);
        assert_eq!(payload["oldestUuid"], "u1");
        assert_eq!(payload["prepend"], false);
        assert_eq!(payload["pendingControlRequests"], json!([]));
        assert_eq!(payload["lastReportedMode"], "bypass");
        assert_eq!(payload_of(&rig, "ACK"), json!({ "requestId": "r1" }));

        let sessions = &rig.services.sessions;
        assert_eq!(sessions.subscribed_session("main").as_deref(), Some("s1"));
        assert_eq!(sessions.get_session("s1").unwrap().working_dir, project);
        assert!(sessions.was_spawned("s1"));
    }

    #[tokio::test]
    async fn load_session_pages_with_limit_and_the_older_page_prepends_without_the_pending_requests(
    ) {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "s1", &turns());

        request(
            &rig,
            "LOAD_SESSION",
            "newest",
            json!({ "workingDir": project, "sessionId": "s1", "limit": 2 }),
        )
        .await;
        request(
            &rig,
            "LOAD_OLDER_MESSAGES",
            "older",
            json!({ "workingDir": project, "sessionId": "s1", "beforeUuid": "u2", "limit": 2 }),
        )
        .await;

        let loaded: Vec<_> = sent(&rig)
            .into_iter()
            .filter(|e| e.kind == "SESSION_LOADED")
            .map(|e| e.payload.unwrap())
            .collect();
        assert_eq!(loaded[0]["messages"], json!([turns()[2], turns()[3]]));
        assert_eq!(loaded[0]["hasMore"], true);
        assert_eq!(loaded[0]["oldestUuid"], "u2");
        assert_eq!(loaded[0]["prepend"], false);

        assert_eq!(loaded[1]["messages"], json!([turns()[0], turns()[1]]));
        assert_eq!(loaded[1]["hasMore"], false);
        assert_eq!(loaded[1]["prepend"], true);
        assert!(loaded[1].get("pendingControlRequests").is_none());
        // An older page says nothing about the session's current mode.
        assert_eq!(loaded[1]["lastReportedMode"], Value::Null);
        assert_eq!(
            kinds(&rig),
            vec!["SESSION_LOADED", "ACK", "SESSION_LOADED", "ACK"]
        );
    }

    #[tokio::test]
    async fn a_missing_transcript_is_not_found_unless_a_cli_is_running_for_it() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");

        request(
            &rig,
            "LOAD_SESSION",
            "gone",
            json!({ "workingDir": project, "sessionId": "nope" }),
        )
        .await;
        let gone = payload_of(&rig, "SESSION_LOADED");
        assert_eq!(gone["notFound"], true);
        assert_eq!(gone["messages"], json!([]));
        assert_eq!(
            keys(&gone),
            vec![
                "sessionId",
                "notFound",
                "messages",
                "hasMore",
                "prepend",
                "pendingControlRequests",
                "lastReportedMode"
            ]
        );

        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        rig.services
            .sessions
            .set_process("fresh", Some(FakeProcess::new()));
        request(
            &rig,
            "LOAD_SESSION",
            "fresh",
            json!({ "workingDir": project, "sessionId": "fresh" }),
        )
        .await;
        let fresh = payload_of(&rig, "SESSION_LOADED");
        assert!(
            fresh.get("notFound").is_none(),
            "a running CLI means the session is new, not missing"
        );
        assert_eq!(fresh["messages"], json!([]));
    }

    #[tokio::test]
    async fn load_session_restores_only_the_permission_requests_of_the_session_it_loads() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "s1", &turns());
        write_transcript(&transcripts_dir(&rig, &project), "s2", &turns());
        let ask = json!({
            "type": "control_request", "request_id": "ctrl",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "echo test" } },
        });
        let sessions = &rig.services.sessions;
        sessions.get_or_create_session("s1", None);
        sessions.get_or_create_session("s2", None);
        sessions.broadcast_to_session(
            "s1",
            MessageType::CLI_EVENT,
            ask.as_object().unwrap().clone(),
            None,
        );

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;
        request(
            &rig,
            "LOAD_SESSION",
            "r2",
            json!({ "workingDir": project, "sessionId": "s2" }),
        )
        .await;

        let loaded: Vec<_> = sent(&rig)
            .into_iter()
            .filter(|e| e.kind == "SESSION_LOADED")
            .map(|e| e.payload.unwrap())
            .collect();
        assert_eq!(loaded[0]["pendingControlRequests"], json!([ask]));
        assert_eq!(loaded[1]["pendingControlRequests"], json!([]));
    }

    // The transcript could not be read: the caller must hear it, not take an empty history for a
    // real one (sessionLoadErrors.test.ts).
    #[tokio::test]
    async fn an_unreadable_transcript_replies_with_exactly_one_error_and_no_ack() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        std::fs::create_dir_all(transcripts_dir(&rig, &project).join("s1.jsonl")).unwrap();

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;
        assert_eq!(kinds(&rig), vec!["ERROR"]);
        let error = payload_of(&rig, "ERROR");
        assert_eq!(error["requestId"], "r1");
        assert!(error["error"].as_str().is_some_and(|text| !text.is_empty()));

        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        std::fs::create_dir_all(transcripts_dir(&rig, &project).join("s1.jsonl")).unwrap();
        request(
            &rig,
            "LOAD_OLDER_MESSAGES",
            "r2",
            json!({ "workingDir": project, "sessionId": "s1", "beforeUuid": "u1" }),
        )
        .await;
        assert_eq!(
            kinds(&rig),
            vec!["ERROR"],
            "the older-page request is covered too"
        );
    }

    #[tokio::test]
    async fn the_transcript_of_a_harness_conversation_loads_like_any_other() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let harness = rig
            .paths
            .data_dir()
            .join("harness-sessions")
            .join(normalize_project_path(&project));
        let mut lines =
            vec![json!({ "type": "harness-session", "harness": "opencode", "sessionId": "h1" })];
        lines.extend(turns());
        write_transcript(&harness, "h1", &lines);

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "h1" }),
        )
        .await;
        let loaded = payload_of(&rig, "SESSION_LOADED");
        assert_eq!(loaded["messages"].as_array().unwrap().len(), 5);
        assert!(loaded.get("notFound").is_none());
    }

    // --- background workflows on LOAD_SESSION -----------------------------------------------------

    /// An assistant turn that started a `Workflow`, and nothing after it: no notification.
    fn workflow_turn(tool_use_id: &str) -> Vec<Value> {
        vec![json!({
            "uuid": "a1", "parentUuid": null, "type": "assistant", "timestamp": "2026-01-01T00:00:00.000Z",
            "message": { "content": [{
                "type": "tool_use", "id": tool_use_id, "name": "Workflow",
                "input": { "description": "demo" },
            }] },
        })]
    }

    fn workflow_started(tool_use_id: &str) -> Value {
        json!({ "type": "system", "subtype": "task_started", "tool_use_id": tool_use_id, "task_id": "w1", "workflow_name": "demo" })
    }

    /// The `status` of every `WORKFLOW_PROGRESS` the window got, in order.
    fn workflow_statuses(rig: &TestRig) -> Vec<String> {
        sent(rig)
            .into_iter()
            .filter(|e| e.kind == "WORKFLOW_PROGRESS")
            .map(|e| e.payload.unwrap()["status"].as_str().unwrap().to_owned())
            .collect()
    }

    /// A CLI that claims every workflow is running, whatever the tracker knows.
    struct ClaimsEverythingRuns;

    #[async_trait]
    impl LiveProcess for ClaimsEverythingRuns {
        fn pid(&self) -> Option<u32> {
            Some(1)
        }
        fn is_writable(&self) -> bool {
            true
        }
        async fn terminate(&self) {}
        fn is_workflow_running(&self, _tool_use_id: &str) -> bool {
            true
        }
        fn interrupt(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn a_workflow_the_tracker_has_running_comes_back_running_with_no_cli_attached() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "s1",
            &workflow_turn("toolu_1"),
        );
        // The tracker saw it start; the session has no process object (a record created by a
        // subscribe, a CLI that was replaced) - Node asked the tracker all the same.
        rig.services
            .workflows
            .handle_event("s1", &workflow_started("toolu_1"));

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;

        assert_eq!(workflow_statuses(&rig), vec!["running"]);
    }

    #[tokio::test]
    async fn a_workflow_the_tracker_does_not_know_comes_back_stopped_whatever_the_cli_claims() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "s1",
            &workflow_turn("toolu_1"),
        );
        rig.services
            .sessions
            .set_process("s1", Some(Arc::new(ClaimsEverythingRuns)));

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;

        assert_eq!(workflow_statuses(&rig), vec!["stopped"]);
    }

    #[tokio::test]
    async fn a_workflow_another_session_runs_does_not_keep_this_ones_alive() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "s1",
            &workflow_turn("toolu_1"),
        );
        rig.services
            .workflows
            .handle_event("other", &workflow_started("toolu_1"));

        request(
            &rig,
            "LOAD_SESSION",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;

        assert_eq!(workflow_statuses(&rig), vec!["stopped"]);
    }

    // --- LOAD_PROMPT_HISTORY -----------------------------------------------------------------------

    fn typed(uuid: &str, text: &str) -> Value {
        json!({
            "type": "user", "uuid": uuid, "permissionMode": "default",
            "message": { "role": "user", "content": [{ "type": "text", "text": text }] },
        })
    }

    #[tokio::test]
    async fn prompt_history_acks_with_the_page() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "s1",
            &[
                typed("u1", "first"),
                typed("u2", "second"),
                typed("u3", "third"),
            ],
        );

        request(
            &rig,
            "LOAD_PROMPT_HISTORY",
            "r1",
            json!({ "workingDir": project, "sessionId": "s1", "limit": 2 }),
        )
        .await;

        assert_eq!(
            payload_of(&rig, "ACK"),
            json!({
                "requestId": "r1", "status": "ok",
                "entries": [typed("u2", "second"), typed("u3", "third")],
                "hasMore": true, "oldestUuid": "u2",
            })
        );

        request(
            &rig,
            "LOAD_PROMPT_HISTORY",
            "r2",
            json!({ "workingDir": project, "sessionId": "s1", "beforeUuid": "u2" }),
        )
        .await;
        let second = sent(&rig).pop().unwrap().payload.unwrap();
        assert_eq!(second["entries"], json!([typed("u1", "first")]));
        assert_eq!(second["hasMore"], false);
    }

    #[tokio::test]
    async fn prompt_history_rejects_a_request_missing_the_working_dir_or_the_session() {
        let rig = TestRig::new();
        request(
            &rig,
            "LOAD_PROMPT_HISTORY",
            "r1",
            json!({ "sessionId": "s1" }),
        )
        .await;
        request(
            &rig,
            "LOAD_PROMPT_HISTORY",
            "r2",
            json!({ "workingDir": "/w" }),
        )
        .await;
        let acks = sent(&rig);
        assert_eq!(acks.len(), 2);
        for ack in acks {
            let payload = ack.payload.unwrap();
            assert_eq!(ack.kind, "ACK");
            assert_eq!(payload["status"], "error");
            assert_eq!(payload["error"], "workingDir and sessionId are required");
        }
    }

    #[tokio::test]
    async fn prompt_history_with_a_page_size_below_one_answers_the_newest_prompt_instead_of_panicking(
    ) {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "s1",
            &[typed("u1", "first"), typed("u2", "second")],
        );

        // A zero and a negative size reach the handler as 0 (`count_field`); both used to index
        // past the end of the prompt list and answer ERROR "handler panicked".
        for (id, limit) in [("r0", 0), ("r-3", -3)] {
            request(
                &rig,
                "LOAD_PROMPT_HISTORY",
                id,
                json!({ "workingDir": project, "sessionId": "s1", "limit": limit }),
            )
            .await;
        }
        let answers = sent(&rig);
        assert_eq!(answers.len(), 2);
        for (answer, id) in answers.into_iter().zip(["r0", "r-3"]) {
            assert_eq!(answer.kind, "ACK", "{id}");
            assert_eq!(
                answer.payload.unwrap(),
                json!({
                    "requestId": id, "status": "ok",
                    "entries": [typed("u2", "second")], "hasMore": true, "oldestUuid": "u2",
                })
            );
        }
    }

    #[tokio::test]
    async fn prompt_history_of_a_missing_transcript_is_empty_not_an_error() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(
            &rig,
            "LOAD_PROMPT_HISTORY",
            "r1",
            json!({ "workingDir": project, "sessionId": "nope" }),
        )
        .await;
        assert_eq!(
            payload_of(&rig, "ACK"),
            json!({ "requestId": "r1", "status": "ok", "entries": [], "hasMore": false })
        );
    }

    // --- Chat marks --------------------------------------------------------------------------------

    fn answer(rig: &TestRig, id: &str) -> Value {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some(id))
            .unwrap()
            .payload
            .unwrap()
    }

    /// Others of the project may be at work for hours: only a restore keeps a delete waiting, and a
    /// chat whose delete was refused still takes messages.
    #[tokio::test]
    async fn a_chat_is_deleted_beside_a_working_one_and_a_refusal_leaves_it_as_it_was() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-delete-beside");
        let native = &rig.services.native;
        drop(native.store.open(&cwd, "idle").unwrap());
        let roots = rig.services.roots_of(&cwd, "idle").await.unwrap();
        let idle = json!({"workingDir":cwd,"sessionId":"idle"});

        let restore = native.checkpoints.reserve_apply("other", &roots).unwrap();
        request(&rig, "DELETE_SESSION", "refused", idle.clone()).await;
        assert_eq!(answer(&rig, "refused")["status"], "error");
        assert!(native.store.exists(&cwd, "idle"));
        native.store.ensure_root(&cwd, "idle").unwrap();
        drop(restore);

        let _turn = native.checkpoints.reserve_run("other", &roots).unwrap();
        request(&rig, "DELETE_SESSION", "beside", idle).await;
        assert_eq!(answer(&rig, "beside")["status"], "ok");
        assert!(!native.store.exists(&cwd, "idle"));
    }

    #[tokio::test]
    async fn marks_are_kept_every_window_hears_them_and_they_leave_with_the_chat() {
        let rig = TestRig::new();
        let project = rig.project_dir("chat-marks");
        write_transcript(
            &transcripts_dir(&rig, &project),
            "abc123",
            &conversation("Marked", "2025-01-02T00:00:00Z"),
        );

        request(
            &rig,
            "SET_SESSION_PINNED",
            "pin",
            json!({"sessionId":"abc123","pinned":true}),
        )
        .await;
        request(
            &rig,
            "SET_SESSION_SEEN",
            "seen",
            json!({"sessionId":"abc123","seenAt":"2026-11-02T10:00:00.000Z"}),
        )
        .await;
        assert_eq!(answer(&rig, "pin")["status"], "ok");
        let heard = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "SESSION_MARKS_CHANGED")
            .count();
        assert_eq!(heard, 2);

        request(&rig, "GET_SESSION_MARKS", "read", json!({})).await;
        let marks = answer(&rig, "read");
        assert_eq!(marks["pinnedSessions"], json!(["abc123"]));
        assert_eq!(marks["seenSessions"]["abc123"], "2026-11-02T10:00:00.000Z");
        assert!(marks["seenSince"].is_string());

        request(
            &rig,
            "DELETE_SESSION",
            "delete",
            json!({"sessionId":"abc123","workingDir":project}),
        )
        .await;
        assert_eq!(answer(&rig, "delete")["status"], "ok");
        request(&rig, "GET_SESSION_MARKS", "after", json!({})).await;
        let marks = answer(&rig, "after");
        assert_eq!(marks["pinnedSessions"], json!([]));
        assert!(marks["seenSessions"]["abc123"].is_null());
    }

    #[tokio::test]
    async fn an_archive_taken_back_puts_the_pin_where_it_stood() {
        let rig = TestRig::new();
        for id in ["s1", "s2", "s3"] {
            request(
                &rig,
                "SET_SESSION_PINNED",
                id,
                json!({"sessionId":id,"pinned":true}),
            )
            .await;
        }
        for (id, archived) in [("away", true), ("back", false)] {
            request(
                &rig,
                "SET_SESSION_ARCHIVED",
                id,
                json!({"sessionId":"s2","archived":archived}),
            )
            .await;
        }
        assert_eq!(answer(&rig, "back")["pinnedSessions"], json!(["s1", "s3"]));
        request(
            &rig,
            "SET_SESSION_PINNED",
            "again",
            json!({"sessionId":"s2","pinned":true,"before":"s3"}),
        )
        .await;
        assert_eq!(
            answer(&rig, "again")["pinnedSessions"],
            json!(["s1", "s2", "s3"])
        );
    }

    #[tokio::test]
    async fn archiving_is_kept_heard_by_every_window_and_narrows_the_listing_before_paging() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("archive-listing");
        let legacy = transcripts_dir(&rig, &cwd);
        write_transcript(
            &legacy,
            "claude-a",
            &conversation("Claude A", "2025-01-02T00:00:00Z"),
        );
        write_transcript(
            &legacy,
            "claude-b",
            &conversation("Claude B", "2025-01-03T00:00:00Z"),
        );
        for id in ["native-a", "native-b"] {
            let mut journal = rig.services.native.store.open(&cwd, id).unwrap();
            journal
                .append(
                    "run",
                    json!({"type":"turn_started","messageId":"u","content":id}),
                    None,
                )
                .unwrap();
        }

        request(
            &rig,
            "SET_SESSION_PINNED",
            "pin",
            json!({"sessionId":"claude-a","pinned":true}),
        )
        .await;
        for (id, session) in [("one", "claude-a"), ("two", "native-a")] {
            request(
                &rig,
                "SET_SESSION_ARCHIVED",
                id,
                json!({"sessionId":session,"archived":true}),
            )
            .await;
            assert_eq!(answer(&rig, id)["status"], "ok");
        }
        let heard = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "SESSION_MARKS_CHANGED")
            .count();
        assert_eq!(heard, 3);
        let marks = answer(&rig, "two");
        assert!(marks["archivedSessions"]["claude-a"].is_string());
        assert!(marks["archivedSessions"]["native-a"].is_string());
        assert_eq!(marks["pinnedSessions"], json!([]));

        let ids = |id: &str| -> Vec<String> {
            let mut ids: Vec<String> = answer(&rig, id)["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["sessionId"].as_str().unwrap().to_owned())
                .collect();
            ids.sort();
            ids
        };
        request(&rig, "GET_SESSIONS", "all", json!({"workingDir":cwd})).await;
        assert_eq!(ids("all").len(), 4);
        request(
            &rig,
            "GET_SESSIONS",
            "hide",
            json!({"workingDir":cwd,"archived":"hide","limit":1}),
        )
        .await;
        let hidden = answer(&rig, "hide");
        assert_eq!(hidden["total"], 2);
        assert_eq!(hidden["hasMore"], true);
        request(
            &rig,
            "GET_SESSIONS",
            "hide-all",
            json!({"workingDir":cwd,"archived":"hide"}),
        )
        .await;
        assert_eq!(ids("hide-all"), vec!["claude-b", "native-b"]);
        request(
            &rig,
            "GET_SESSIONS",
            "only",
            json!({"workingDir":cwd,"archived":"only"}),
        )
        .await;
        assert_eq!(ids("only"), vec!["claude-a", "native-a"]);
        assert_eq!(answer(&rig, "only")["total"], 2);
        request(
            &rig,
            "GET_SESSIONS",
            "odd",
            json!({"workingDir":cwd,"archived":"sideways"}),
        )
        .await;
        assert_eq!(ids("odd").len(), 4);

        request(
            &rig,
            "SET_SESSION_ARCHIVED",
            "back",
            json!({"sessionId":"claude-a","archived":false}),
        )
        .await;
        request(
            &rig,
            "DELETE_SESSION",
            "delete",
            json!({"sessionId":"native-a","workingDir":cwd}),
        )
        .await;
        request(&rig, "GET_SESSION_MARKS", "after", json!({})).await;
        assert_eq!(answer(&rig, "after")["archivedSessions"], json!({}));
    }

    #[tokio::test]
    async fn archiving_without_a_session_id_is_an_error_ack() {
        let rig = TestRig::new();
        request(&rig, "SET_SESSION_ARCHIVED", "a", json!({"archived":true})).await;
        assert_eq!(answer(&rig, "a")["status"], "error");
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .all(|e| e.kind != "SESSION_MARKS_CHANGED"));
    }

    #[tokio::test]
    async fn a_mark_without_its_fields_is_an_error_ack() {
        let rig = TestRig::new();
        request(&rig, "SET_SESSION_PINNED", "pin", json!({"pinned":true})).await;
        request(
            &rig,
            "SET_SESSION_SEEN",
            "seen",
            json!({"sessionId":"abc123"}),
        )
        .await;
        assert_eq!(answer(&rig, "pin")["status"], "error");
        assert_eq!(answer(&rig, "seen")["status"], "error");
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .all(|e| e.kind != "SESSION_MARKS_CHANGED"));
    }

    // --- DELETE_SESSION ----------------------------------------------------------------------------

    fn error_text(rig: &TestRig) -> String {
        let ack = payload_of(rig, "ACK");
        assert_eq!(ack["status"], "error", "{ack}");
        ack["error"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn delete_without_a_session_id_is_an_error_ack() {
        let rig = TestRig::new();
        request(&rig, "DELETE_SESSION", "r1", json!({})).await;
        assert_eq!(error_text(&rig), "Missing sessionId");
    }

    #[tokio::test]
    async fn delete_rejects_path_traversal_and_separators_in_the_session_id() {
        for bad in ["../../../etc/passwd", "subdir/file", "sub\\file", ".."] {
            let rig = TestRig::new();
            let project = rig.project_dir("proj");
            let outside = transcripts_dir(&rig, &project)
                .parent()
                .unwrap()
                .join("victim.jsonl");
            std::fs::create_dir_all(outside.parent().unwrap()).unwrap();
            std::fs::write(&outside, "{}").unwrap();
            request(
                &rig,
                "DELETE_SESSION",
                "r1",
                json!({ "sessionId": bad, "workingDir": project }),
            )
            .await;
            assert_eq!(error_text(&rig), "Invalid sessionId", "{bad}");
            assert!(outside.exists(), "{bad}");
        }
    }

    // `deleteSession.ts` answered `ACK { status: 'error', error }` for everything that went wrong
    // after the transcript was gone, the reservations included. The page reads that status; an
    // `ERROR` carries none of it.
    #[tokio::test]
    async fn a_reservation_file_that_cannot_be_rewritten_is_an_error_ack_not_an_error() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        write_transcript(&dir, "abc123", &turns());
        let file = rig.paths.data_dir().join("scheduled-messages.json");
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            &file,
            json!({ "abc123": [{ "id": "r1", "sessionId": "abc123", "sendAt": "2999-01-01T00:00:00.000Z",
                "message": "later", "kind": "USER_SCHEDULED", "createdAt": "2026-01-01T00:00:00.000Z" }] })
            .to_string(),
        )
        .unwrap();
        // The replace of the file is refused: a read-only file on Windows, a read-only folder
        // where the rename needs the folder's permission.
        #[cfg(windows)]
        let undo = {
            let mut permissions = std::fs::metadata(&file).unwrap().permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(&file, permissions).unwrap();
            let file = file.clone();
            move || {
                let mut permissions = std::fs::metadata(&file).unwrap().permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                std::fs::set_permissions(&file, permissions).unwrap();
            }
        };
        #[cfg(unix)]
        let undo = {
            use std::os::unix::fs::PermissionsExt;
            let folder = rig.paths.data_dir();
            // `root` is not stopped by permissions: there is no failure to stage.
            // SAFETY: `geteuid` has no preconditions.
            if unsafe { libc::geteuid() } == 0 {
                return;
            }
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
            move || {
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap()
            }
        };

        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "workingDir": project }),
        )
        .await;
        undo();

        let answers: Vec<_> = rig
            .sink
            .sent_to("main")
            .into_iter()
            .filter(|e| e.request_id.as_deref() == Some("r1"))
            .collect();
        assert_eq!(answers.len(), 1, "{answers:?}");
        assert_eq!(answers[0].kind, "ACK", "{answers:?}");
        let ack = answers[0].payload.clone().unwrap();
        assert_eq!(ack["status"], "error", "{ack}");
        assert!(
            ack["error"].as_str().is_some_and(|e| !e.is_empty()),
            "{ack}"
        );
        assert!(!dir.join("abc123.jsonl").exists(), "the transcript is gone");
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .all(|e| e.kind != "SESSIONS_UPDATED"));
    }

    #[tokio::test]
    async fn delete_without_a_working_dir_is_an_error_ack() {
        let rig = TestRig::new();
        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "valid-session-id" }),
        )
        .await;
        assert_eq!(error_text(&rig), "workingDir is required");
    }

    #[tokio::test]
    async fn delete_removes_the_transcript_and_its_title_and_tells_every_window() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        write_transcript(&dir, "abc123", &turns());
        write_transcript(&dir, "keep", &turns());
        std::fs::write(
            dir.join(OVERRIDES_FILE),
            json!({ "abc123": "Mine", "keep": "Also mine" }).to_string(),
        )
        .unwrap();

        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "workingDir": project }),
        )
        .await;

        assert_eq!(
            payload_of(&rig, "ACK"),
            json!({ "requestId": "r1", "status": "ok" })
        );
        assert!(!dir.join("abc123.jsonl").exists());
        assert!(dir.join("keep.jsonl").exists());
        let titles = read_session_title_overrides(&dir).await;
        assert_eq!(titles.get("abc123"), None);
        assert_eq!(titles.get("keep").map(String::as_str), Some("Also mine"));

        let broadcasts = rig.sink.broadcasts();
        assert_eq!(broadcasts.len(), 1);
        assert_eq!(broadcasts[0].kind, "SESSIONS_UPDATED");
        assert_eq!(
            broadcasts[0].payload,
            Some(json!({ "action": "delete", "session": { "sessionId": "abc123" } }))
        );
    }

    #[tokio::test]
    async fn delete_terminates_the_cli_still_running_for_the_session() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "live", &turns());
        let process = FakeProcess::new();
        rig.services
            .sessions
            .set_process("live", Some(process.clone()));

        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "live", "workingDir": project }),
        )
        .await;

        assert_eq!(process.terminations.load(Ordering::SeqCst), 1);
        assert!(rig.services.sessions.get_process("live").is_none());
        assert_eq!(payload_of(&rig, "ACK")["status"], "ok");
    }

    #[tokio::test]
    async fn delete_leaves_a_running_cli_alone_when_the_request_is_refused() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let process = FakeProcess::new();
        rig.services
            .sessions
            .set_process("..", Some(process.clone()));
        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "..", "workingDir": project }),
        )
        .await;
        assert_eq!(process.terminations.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn delete_of_a_transcript_that_is_not_there_leaves_the_running_cli_alone() {
        // A session whose CLI has not written its first line yet has nothing to delete. Node
        // answered the unlink error and left the process running; killing it first would end a
        // conversation that was never asked to end.
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let process = FakeProcess::new();
        rig.services
            .sessions
            .set_process("fresh", Some(process.clone()));

        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "fresh", "workingDir": project }),
        )
        .await;

        assert!(!error_text(&rig).is_empty());
        assert_eq!(process.terminations.load(Ordering::SeqCst), 0);
        assert!(rig.services.sessions.get_process("fresh").is_some());
    }

    #[tokio::test]
    async fn delete_of_a_transcript_that_is_not_there_is_an_error_ack() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "workingDir": project }),
        )
        .await;
        assert!(!error_text(&rig).is_empty());
        assert!(
            rig.sink.broadcasts().is_empty(),
            "nothing was deleted, nobody is told"
        );
    }

    #[tokio::test]
    async fn delete_removes_a_harness_conversation_from_the_harness_store() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let harness = rig
            .paths
            .data_dir()
            .join("harness-sessions")
            .join(normalize_project_path(&project));
        write_transcript(&harness, "h1", &turns());
        request(
            &rig,
            "DELETE_SESSION",
            "r1",
            json!({ "sessionId": "h1", "workingDir": project }),
        )
        .await;
        assert_eq!(payload_of(&rig, "ACK")["status"], "ok");
        assert!(!harness.join("h1.jsonl").exists());
    }

    // --- RENAME_SESSION ----------------------------------------------------------------------------

    #[tokio::test]
    async fn rename_needs_a_session_a_title_and_a_working_dir() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(
            &rig,
            "RENAME_SESSION",
            "a",
            json!({ "title": "New", "workingDir": project }),
        )
        .await;
        request(
            &rig,
            "RENAME_SESSION",
            "b",
            json!({ "sessionId": "abc123", "title": "   ", "workingDir": project }),
        )
        .await;
        request(
            &rig,
            "RENAME_SESSION",
            "c",
            json!({ "sessionId": "abc123", "title": "New" }),
        )
        .await;
        let acks = sent(&rig);
        assert_eq!(acks.len(), 3);
        for ack in acks {
            let payload = ack.payload.unwrap();
            assert_eq!(payload["status"], "error");
            assert_eq!(
                payload["error"],
                "sessionId, title, and workingDir are required"
            );
        }
    }

    #[tokio::test]
    async fn rename_rejects_path_traversal_and_separators() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        for bad in ["../../../etc/passwd", "subdir/file"] {
            request(
                &rig,
                "RENAME_SESSION",
                "r",
                json!({ "sessionId": bad, "title": "New", "workingDir": project }),
            )
            .await;
        }
        let acks = sent(&rig);
        assert_eq!(acks.len(), 2);
        for ack in acks {
            assert_eq!(ack.payload.unwrap()["error"], "Invalid sessionId");
        }
    }

    #[tokio::test]
    async fn rename_of_a_session_with_no_transcript_is_session_not_found() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        request(
            &rig,
            "RENAME_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "title": "New", "workingDir": project }),
        )
        .await;
        assert_eq!(error_text(&rig), "Session not found");
        assert!(!transcripts_dir(&rig, &project)
            .join(OVERRIDES_FILE)
            .exists());
    }

    #[tokio::test]
    async fn rename_persists_the_trimmed_title_broadcasts_it_and_the_list_shows_it() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        write_transcript(
            &dir,
            "abc123",
            &conversation("Original", "2025-01-01T00:00:00Z"),
        );

        request(
            &rig,
            "RENAME_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "title": "  My Renamed Session  ", "workingDir": project }),
        )
        .await;

        assert_eq!(
            payload_of(&rig, "ACK"),
            json!({ "requestId": "r1", "status": "ok" })
        );
        let titles = read_session_title_overrides(&dir).await;
        assert_eq!(
            titles.get("abc123").map(String::as_str),
            Some("My Renamed Session")
        );
        let broadcasts = rig.sink.broadcasts();
        assert_eq!(broadcasts.len(), 1);
        assert_eq!(
            broadcasts[0].payload,
            Some(
                json!({ "action": "rename", "session": { "sessionId": "abc123", "title": "My Renamed Session" } })
            )
        );

        request(
            &rig,
            "GET_SESSIONS",
            "list",
            json!({ "workingDir": project }),
        )
        .await;
        let listed = sent(&rig).pop().unwrap().payload.unwrap();
        assert_eq!(listed["sessions"][0]["title"], "My Renamed Session");
    }

    #[tokio::test]
    async fn rename_reports_a_save_that_did_not_happen() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        let dir = transcripts_dir(&rig, &project);
        write_transcript(&dir, "abc123", &turns());
        // The titles file exists but cannot be read: it is the user's, so the save is refused.
        std::fs::write(dir.join(OVERRIDES_FILE), "{broken").unwrap();

        request(
            &rig,
            "RENAME_SESSION",
            "r1",
            json!({ "sessionId": "abc123", "title": "New", "workingDir": project }),
        )
        .await;

        assert!(error_text(&rig).contains("refusing to overwrite"));
        assert_eq!(
            std::fs::read_to_string(dir.join(OVERRIDES_FILE)).unwrap(),
            "{broken"
        );
        assert!(rig.sink.broadcasts().is_empty());
    }

    #[test]
    fn a_session_id_must_be_a_plain_file_name() {
        for good in [
            "abc123",
            "0b1c9f3e-5d1a-4a53-8f60-2f0c8a9c7d11",
            "agent_x.y",
        ] {
            assert!(is_plain_file_name(good), "{good}");
        }
        for bad in ["..", "a..b", "../x", "sub/file", "sub\\file", "/abs"] {
            assert!(!is_plain_file_name(bad), "{bad}");
        }
        assert_eq!(is_plain_file_name("C:evil"), !cfg!(windows));
    }

    #[test]
    fn a_file_must_sit_directly_in_its_sessions_directory() {
        let dir = Path::new("projects").join("-w");
        assert!(stays_inside(&dir, &dir.join("s1.jsonl")));
        assert!(!stays_inside(&dir, &dir));
        assert!(!stays_inside(&dir, &dir.join("..").join("s1.jsonl")));
        assert!(!stays_inside(
            &dir,
            &Path::new("elsewhere").join("s1.jsonl")
        ));
    }

    #[tokio::test]
    async fn a_window_that_goes_away_leaves_its_session_and_starts_the_cleanup() {
        let rig = TestRig::new();
        let project = rig.project_dir("proj");
        write_transcript(&transcripts_dir(&rig, &project), "s1", &turns());
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "LOAD_SESSION",
                    Some("r1"),
                    json!({ "workingDir": project, "sessionId": "s1" }),
                ),
            )
            .await;
        assert_eq!(rig.services.sessions.subscribers("s1"), vec!["main"]);

        router.disconnect("main");

        assert_eq!(rig.services.sessions.subscribed_session("main"), None);
        assert!(rig.services.sessions.subscribers("s1").is_empty());
    }

    #[test]
    fn counts_come_from_json_numbers_and_never_go_negative() {
        let counts = |payload: Value| count_field(&envelope("X", None, payload), "n");
        assert_eq!(counts(json!({ "n": 20 })), Some(20));
        assert_eq!(counts(json!({ "n": 2.9 })), Some(2));
        assert_eq!(counts(json!({ "n": -5 })), Some(0));
        assert_eq!(counts(json!({ "n": "20" })), None);
        assert_eq!(counts(json!({})), None);
    }
}
