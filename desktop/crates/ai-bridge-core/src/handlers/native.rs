use crate::{Ctx, Envelope, HandlerResult};
use serde_json::{json, Value};
pub(super) async fn get_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, ctx.services.native.mcp.get());
    Ok(())
}
/// Retained prompt catalogue; read-only, no connection and no server call.
pub(super) async fn get_prompts(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, ctx.services.native.mcp.prompts());
    Ok(())
}
/// Explicit user action: fetch one retained prompt's text from its exact enabled server revision.
pub(super) async fn get_prompt(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let server = request
            .payload_non_empty_str("serverId")
            .ok_or("serverId is required")?;
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let arguments = request
            .payload
            .as_ref()
            .and_then(|payload| payload.get("arguments"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        ctx.services
            .native
            .mcp
            .get_prompt(server, name, &arguments)
            .await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
fn mutate_mcp(ctx: &Ctx, request: &Envelope, action: &str) {
    let before = ctx.services.native.mcp.config.generation();
    let result = ctx
        .services
        .native
        .mcp
        .mutate(action, request.payload.as_ref().unwrap_or(&Value::Null));
    if result.is_err() && before != ctx.services.native.mcp.config.generation() {
        ctx.broadcast(
            crate::MessageType::NATIVE_MCP_SERVERS_UPDATED,
            json!({"serverId":request.payload_str("serverId")})
                .as_object()
                .unwrap()
                .clone(),
        );
    }
    if let Ok(value) = &result {
        let id = value["serverId"]
            .as_str()
            .or_else(|| value["server"]["id"].as_str());
        ctx.broadcast(
            crate::MessageType::NATIVE_MCP_SERVERS_UPDATED,
            json!({"serverId":id,"revision":value["server"]["revision"]})
                .as_object()
                .unwrap()
                .clone(),
        );
    }
    answer(ctx, request, result);
}
pub(super) async fn create_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    mutate_mcp(&ctx, &request, "create");
    Ok(())
}
pub(super) async fn update_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    mutate_mcp(&ctx, &request, "update");
    Ok(())
}
pub(super) async fn delete_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    mutate_mcp(&ctx, &request, "delete");
    Ok(())
}
pub(super) async fn enable_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    mutate_mcp(&ctx, &request, "enable");
    Ok(())
}
pub(super) async fn discover_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        ctx.services
            .native
            .mcp
            .discover(
                request
                    .payload_non_empty_str("serverId")
                    .ok_or("serverId required")?,
                request
                    .payload_non_empty_str("revision")
                    .ok_or("revision required")?,
                request
                    .payload_non_empty_str("discoveryId")
                    .ok_or("discoveryId required")?,
            )
            .await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn cancel_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        ctx.services.native.mcp.cancel(
            request
                .payload_non_empty_str("serverId")
                .ok_or("serverId required")?,
            request
                .payload_non_empty_str("discoveryId")
                .ok_or("discoveryId required")?,
        )
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit OAuth sign-in: open the authorization page, wait for the loopback callback, then rediscover.
pub(super) async fn authenticate_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let server = request
            .payload_non_empty_str("serverId")
            .ok_or("serverId is required")?;
        let revision = request
            .payload_non_empty_str("revision")
            .ok_or("revision is required")?;
        let (current, enabled) = ctx
            .services
            .native
            .mcp
            .config
            .list()?
            .into_iter()
            .find(|(s, _)| s.id == server)
            .ok_or("Unknown native MCP server")?;
        if !enabled || current.revision != revision {
            return Err("Enable this exact native MCP revision before signing in".into());
        }
        let start = ctx.services.native.mcp.begin_auth(server).await?;
        let url = start.url.clone();
        if let Err(error) = ctx.services.host.open_url(&url).await {
            ctx.services.native.mcp.finish_auth(server);
            ctx.services.native.mcp.cancel_auth(server);
            return Err(format!("Could not open the sign-in page: {error}"));
        }
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(330), start.result).await;
        ctx.services.native.mcp.finish_auth(server);
        match outcome {
            Err(_) => Err("OAuth sign-in timed out".into()),
            Ok(Err(_)) => Err("OAuth sign-in was interrupted".into()),
            Ok(Ok(Err(error))) => Err(error),
            Ok(Ok(Ok(()))) => {
                ctx.services
                    .native
                    .mcp
                    .discover(server, revision, &uuid::Uuid::new_v4().to_string())
                    .await
            }
        }
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn cancel_mcp_auth(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let server = request
            .payload_non_empty_str("serverId")
            .ok_or("serverId is required")?;
        ctx.services.native.mcp.cancel_auth(server);
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn workspace_roots(
    ctx: &Ctx,
    cwd: &str,
    id: &str,
) -> Result<Vec<std::path::PathBuf>, String> {
    let mut roots = vec![std::path::PathBuf::from(cwd)];
    if let Some(workspace) = ctx
        .services
        .workspaces
        .snapshot()
        .await
        .workspace_of_session(id)
    {
        roots.extend(
            workspace
                .linked_projects
                .into_iter()
                .map(std::path::PathBuf::from),
        );
    }
    crate::native::tools::paths::canonical_roots(&roots)
}
async fn checkpoint_request(
    ctx: &Ctx,
    request: &Envelope,
    require_live: bool,
) -> Result<(String, String, Vec<std::path::PathBuf>), String> {
    let id = request
        .payload_non_empty_str("sessionId")
        .ok_or("sessionId is required")?;
    let cwd = request
        .payload_non_empty_str("workingDir")
        .ok_or("workingDir is required")?;
    if !ctx.services.native.store.exists(cwd, id) {
        return Err("Native conversation not found".into());
    }
    if let Some(owner) = ctx.services.native.store.delegation(cwd, id)? {
        let reference = request
            .payload
            .as_ref()
            .and_then(|p| p.get("nativeTask"))
            .ok_or("Child checkpoint requests require exact native task ownership")?;
        let root = reference["rootSessionId"]
            .as_str()
            .ok_or("rootSessionId required")?;
        let run = reference["rootRunId"]
            .as_str()
            .ok_or("rootRunId required")?;
        let task = reference["taskId"].as_str().ok_or("taskId required")?;
        if owner["rootSessionId"] != root {
            return Err("Child checkpoint parent mismatch".into());
        }
        let intent = ctx
            .services
            .native
            .native_task_worktree_intent(cwd, root, run, task, id)?;
        let roots = match intent {
            Some(intent) if require_live => vec![ctx
                .services
                .native
                .verified_native_task_tree(cwd, root, run, task, id, &intent)?],
            Some(intent) => vec![intent.tree()],
            None => ctx
                .services
                .native
                .verify_native_task(cwd, root, run, task, id)?,
        };
        return Ok((cwd.into(), id.into(), roots));
    }
    Ok((cwd.into(), id.into(), workspace_roots(ctx, cwd, id).await?))
}
pub(super) async fn get_checkpoints(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, false).await?;
        ctx.services
            .native
            .checkpoints
            .get(&ctx.services.native, &cwd, &id, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn preview_checkpoint(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let checkpoint = request
            .payload_non_empty_str("checkpointId")
            .ok_or("checkpointId is required")?;
        ctx.services
            .native
            .checkpoints
            .preview(&ctx.services.native, &cwd, &id, checkpoint, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn restore_checkpoint(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let preview = request
            .payload_non_empty_str("previewId")
            .ok_or("previewId is required")?;
        let _update = ctx.services.rewinds.begin().map_err(str::to_owned)?;
        ctx.services
            .native
            .checkpoints
            .restore(&ctx.services.native, &cwd, &id, preview, &roots)
            .await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn cancel_checkpoint(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (_, id, _) = checkpoint_request(&ctx, &request, false).await?;
        ctx.services.native.checkpoints.cancel(
            &id,
            request
                .payload_non_empty_str("restoreId")
                .ok_or("restoreId is required")?,
        )
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn resolve_checkpoint(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let restore = request
            .payload_non_empty_str("restoreId")
            .ok_or("restoreId is required")?;
        let resolution = request
            .payload_non_empty_str("resolution")
            .ok_or("resolution is required")?;
        let _update = ctx.services.rewinds.begin().map_err(str::to_owned)?;
        ctx.services
            .native
            .checkpoints
            .resolve(&ctx.services.native, &cwd, &id, restore, resolution, &roots)
            .await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Branch a native conversation just before one recorded send. The source chat is never modified.
pub(super) async fn fork_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?;
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir is required")?;
        let message = request
            .payload_non_empty_str("messageId")
            .ok_or("messageId is required")?;
        let roots = workspace_roots(&ctx, cwd, id).await?;
        let branch = ctx
            .services
            .native
            .fork_session(cwd, id, message, &roots)?;
        if let Err(error) = ctx.services.workspaces.copy_mapping(id, &branch).await {
            tracing::warn!(session_id = %id, %error, "could not put the native branch in the workspace of its chat");
        }
        Ok::<_, String>(branch)
    }
    .await;
    match result {
        Ok(branch) => {
            let cwd = request.payload_non_empty_str("workingDir").unwrap_or("");
            let payload = crate::sessions::updated::upsert_payload(&branch, cwd);
            ctx.broadcast(crate::MessageType::SESSIONS_UPDATED, payload);
            ctx.ack(
                &request,
                json!({"status":"ok","sessionId":branch})
                    .as_object()
                    .unwrap()
                    .clone(),
            );
        }
        Err(error) => {
            ctx.ack(
                &request,
                json!({"status":"error","error":error})
                    .as_object()
                    .unwrap()
                    .clone(),
            );
        }
    }
    Ok(())
}
/// Read-only inventory of retained child worktree packages. No filesystem mutation.
pub(super) async fn get_retention(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, ctx.services.native.retention());
    Ok(())
}
/// Permanently delete one retained package after an explicit user selection.
pub(super) async fn delete_retention(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = request
            .payload_non_empty_str("worktreeId")
            .ok_or("worktreeId is required")?;
        ctx.services.native.delete_retained(id)?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn capabilities(ctx: Ctx, request: Envelope) -> HandlerResult {
    let runtime = request.payload_str("runtimeId").unwrap_or("native");
    if !crate::harness::is_harness_id(runtime) {
        ctx.error(&request, "Unknown runtime.");
        return Ok(());
    }
    let mut capabilities = crate::engine::capabilities(runtime);
    if runtime == "native" {
        let profile = ctx.services.native.config.get().unwrap_or(Value::Null);
        capabilities["attachments"] = json!(profile["imageInput"] == true);
    }
    ctx.ack(
        &request,
        json!({"runtimeId":runtime,"capabilities":capabilities})
            .as_object()
            .unwrap()
            .clone(),
    );
    Ok(())
}
pub(super) async fn get(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, ctx.services.native.config.get());
    Ok(())
}
pub(super) async fn update(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(
        &ctx,
        &request,
        ctx.services
            .native
            .config
            .update(request.payload.as_ref().unwrap_or(&Value::Null)),
    );
    Ok(())
}
fn answer(ctx: &Ctx, request: &Envelope, result: Result<Value, String>) {
    match result {
        Ok(value) => ctx.ack(request, value.as_object().unwrap().clone()),
        Err(error) => ctx.error(request, error),
    }
}
pub(super) async fn test(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let profile = ctx.services.native.config.load()?;
        super::super::native::provider::stream(
            &profile,
            vec![json!({"role":"user","content":"Reply OK."})],
            vec![],
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            |_, _| Ok(()),
        )
        .await?;
        Ok::<_, String>(())
    }
    .await;
    let value = match result {
        Ok(()) => {
            json!({"status":"ok","message":"The saved provider completed a streaming response."})
        }
        Err(error) => json!({"status":"error","message":error}),
    };
    ctx.ack(&request, value.as_object().unwrap().clone());
    Ok(())
}

pub(super) async fn get_compaction(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, false).await?;
        ctx.services
            .native
            .compaction
            .state(&ctx.services.native, &cwd, &id, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn preview_compaction(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        ctx.services
            .native
            .compaction
            .preview(&ctx.services.native, &cwd, &id, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn compact_context(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let preview = request
            .payload_non_empty_str("previewId")
            .ok_or("previewId is required")?;
        let update = ctx.services.rewinds.begin_owned().map_err(str::to_owned)?;
        ctx.services.native.compaction.start(
            &ctx.services.native,
            &cwd,
            &id,
            &roots,
            preview,
            update,
        )
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn cancel_compaction(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, _) = checkpoint_request(&ctx, &request, false).await?;
        let operation = request
            .payload_non_empty_str("compactionId")
            .ok_or("compactionId is required")?;
        ctx.services
            .native
            .compaction
            .cancel(&ctx.services.native, &cwd, &id, operation)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

fn task_scope(request: &Envelope) -> Result<(&str, &str, &str, &str), String> {
    Ok((
        request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir required")?,
        request
            .payload_non_empty_str("rootSessionId")
            .ok_or("rootSessionId required")?,
        request
            .payload_non_empty_str("rootRunId")
            .ok_or("rootRunId required")?,
        request
            .payload_non_empty_str("taskId")
            .ok_or("taskId required")?,
    ))
}
pub(super) async fn get_native_tasks(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir required")?;
        let root = request
            .payload_non_empty_str("rootSessionId")
            .ok_or("rootSessionId required")?;
        ctx.services
            .native
            .native_tasks(cwd, root, request.payload_non_empty_str("rootRunId"))
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn get_native_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task) = task_scope(&request)?;
        let offset = request
            .payload
            .as_ref()
            .and_then(|p| p.get("resultOffset"))
            .map(|v| v.as_u64().ok_or("Invalid resultOffset"))
            .transpose()?;
        ctx.services
            .native
            .native_task(cwd, root, run, task, offset)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
fn task_worktree_intent(
    ctx: &Ctx,
    request: &Envelope,
) -> Result<Option<crate::native::worktrees::WorktreeIntent>, String> {
    let (cwd, root, run, task) = task_scope(request)?;
    let snapshot = ctx.services.native.native_tasks(cwd, root, Some(run))?;
    let selected = snapshot["group"]["tasks"]
        .as_array()
        .and_then(|tasks| tasks.iter().find(|t| t["taskId"] == task))
        .ok_or("Native task not found")?;
    let child = selected["childSessionId"]
        .as_str()
        .ok_or("Native child identity invalid")?;
    ctx.services
        .native
        .native_task_worktree_intent(cwd, root, run, task, child)
}
fn verified_task_change_manifest(
    ctx: &Ctx,
    request: &Envelope,
    intent: &crate::native::worktrees::WorktreeIntent,
) -> Result<Value, String> {
    let (cwd, root, run, task) = task_scope(request)?;
    let snapshot = ctx.services.native.native_tasks(cwd, root, Some(run))?;
    let selected = snapshot["group"]["tasks"]
        .as_array()
        .and_then(|tasks| tasks.iter().find(|t| t["taskId"] == task))
        .ok_or("Native task not found")?;
    let expected = selected["result"]["changes"]["manifestSha256"]
        .as_str()
        .ok_or("Native task has no verified saved changes")?;
    let page = ctx.services.native.worktrees.changes_page(intent, 0)?;
    if page["changes"]["manifestSha256"] != expected {
        return Err("Saved changes differ from the terminal task receipt".into());
    }
    Ok(page)
}
pub(super) async fn get_native_task_changes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let intent = task_worktree_intent(&ctx, &request)?;
        let Some(intent) = intent else {
            return Ok(json!({"workspace":null,"changes":null,"files":[],"nextOffset":null}));
        };
        let (cwd, root, run, task) = task_scope(&request)?;
        let snapshot = ctx.services.native.native_tasks(cwd, root, Some(run))?;
        let selected = snapshot["group"]["tasks"]
            .as_array()
            .and_then(|tasks| tasks.iter().find(|t| t["taskId"] == task))
            .ok_or("Native task not found")?;
        if selected["result"]["changes"]["state"] != "ready" {
            return Ok(
                json!({"workspace":selected["workspace"],"changes":selected["result"]["changes"],"files":[],"nextOffset":null}),
            );
        }
        let offset = request
            .payload
            .as_ref()
            .and_then(|p| p.get("offset"))
            .map(|v| v.as_u64().ok_or("Invalid offset"))
            .transpose()?
            .unwrap_or(0);
        verified_task_change_manifest(&ctx, &request, &intent)?;
        ctx.services.native.worktrees.changes_page(&intent, offset)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn get_native_task_change_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let intent = task_worktree_intent(&ctx, &request)?
            .ok_or("Legacy tasks have no saved worktree changes")?;
        verified_task_change_manifest(&ctx, &request, &intent)?;
        let file_id = request
            .payload_non_empty_str("fileId")
            .ok_or("fileId required")?;
        let side = request
            .payload_non_empty_str("side")
            .ok_or("side required")?;
        if !matches!(side, "before" | "after") {
            return Err("side must be before or after".into());
        }
        let offset = request
            .payload
            .as_ref()
            .and_then(|p| p.get("offset"))
            .map(|v| v.as_u64().ok_or("Invalid offset"))
            .transpose()?
            .unwrap_or(0);
        ctx.services
            .native
            .worktrees
            .file_page(&intent, file_id, side, offset)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn open_native_task_folder(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let intent = task_worktree_intent(&ctx, &request)?
            .ok_or("Legacy tasks have no retained worktree folder")?;
        let target = request
            .payload_non_empty_str("target")
            .ok_or("target required")?;
        if !matches!(target, "worktree" | "saved_changes") {
            return Err("Invalid folder target".into());
        }
        if target == "saved_changes" {
            let page = verified_task_change_manifest(&ctx, &request, &intent)?;
            ctx.services.native.worktrees.verify_saved_result(
                &intent,
                page["changes"]["baselineSha256"]
                    .as_str()
                    .ok_or("Saved baseline hash missing")?,
                page["changes"]["manifestSha256"]
                    .as_str()
                    .ok_or("Saved result hash missing")?,
            )?;
        }
        let path = if target == "worktree" {
            let (cwd, root, run, task) = task_scope(&request)?;
            let snapshot = ctx.services.native.native_tasks(cwd, root, Some(run))?;
            let child = snapshot["group"]["tasks"]
                .as_array()
                .and_then(|tasks| tasks.iter().find(|t| t["taskId"] == task))
                .and_then(|task| task["childSessionId"].as_str())
                .ok_or("Native child identity invalid")?;
            ctx.services
                .native
                .verified_native_task_tree(cwd, root, run, task, child, &intent)?
        } else {
            ctx.services.native.worktrees.open_path(&intent, target)?
        };
        let text = path.to_str().ok_or("Worktree folder path is not UTF-8")?;
        ctx.services
            .host
            .open_file(text, None, None, None)
            .await
            .map_err(|e| e.to_string())?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn cancel_native_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task) = task_scope(&request)?;
        ctx.services.native.cancel_native_task(cwd, root, run, task)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn answer_native_task_permission(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task) = task_scope(&request)?;
        if ctx
            .services
            .sessions
            .subscribed_session(&ctx.connection)
            .as_deref()
            != Some(root)
        {
            return Err(
                "Subscribe to the exact native root before answering child permissions".into(),
            );
        }
        let child = request
            .payload_non_empty_str("childSessionId")
            .ok_or("childSessionId required")?;
        let child_run = request
            .payload_non_empty_str("childRunId")
            .ok_or("childRunId required")?;
        let permission = request
            .payload_non_empty_str("requestId")
            .ok_or("requestId required")?;
        let call = request
            .payload_non_empty_str("toolCallId")
            .ok_or("toolCallId required")?;
        let approved = request
            .payload
            .as_ref()
            .and_then(|p| p["approved"].as_bool())
            .ok_or("approved must be a boolean")?;
        ctx.services.native.answer_native_task(
            cwd, root, run, task, child, child_run, permission, call, approved,
        )?;
        Ok(json!({"status":"ok"}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MessageType;
    use crate::testing::{envelope, TestRig};

    async fn request(rig: &TestRig, kind: MessageType, payload: Value) -> Vec<Envelope> {
        let sent = |rig: &TestRig| -> Vec<Envelope> {
            rig.sink
                .sent_to("main")
                .into_iter()
                .filter(|e| e.kind != "BRIDGE_READY")
                .collect()
        };
        let before = sent(rig).len();
        rig.router()
            .handle("main", envelope(kind.as_str(), Some("r1"), payload))
            .await;
        sent(rig).split_off(before)
    }

    fn two_turns(rig: &TestRig, cwd: &str, id: &str) {
        let mut journal = rig.services.native.store.open(cwd, id).unwrap();
        journal
            .append(
                "run-1",
                json!({"type":"turn_started","messageId":"send-1","content":"first"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run-1",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run-2",
                json!({"type":"turn_started","messageId":"send-2","content":"second"}),
                None,
            )
            .unwrap();
    }

    fn source(rig: &TestRig) -> String {
        let cwd = rig.project_dir("native-fork");
        two_turns(rig, &cwd, "source");
        let dir = rig.services.native.store.directory(&cwd, "source").unwrap();
        std::fs::write(dir.join("title.txt"), "Source title").unwrap();
        cwd
    }

    #[tokio::test]
    async fn fork_native_session_branches_and_announces_the_new_chat() {
        let rig = TestRig::new();
        let cwd = source(&rig);
        let answers = request(
            &rig,
            MessageType::FORK_NATIVE_SESSION,
            json!({"workingDir":cwd,"sessionId":"source","messageId":"send-2"}),
        )
        .await;
        let ack = answers.iter().find(|e| e.kind == "ACK").unwrap();
        let payload = ack.payload.clone().unwrap();
        assert_eq!(payload["status"], "ok", "{payload}");
        let branch = payload["sessionId"].as_str().unwrap().to_owned();
        assert_ne!(branch, "source");
        let announced = rig
            .sink
            .broadcasts()
            .into_iter()
            .find(|e| e.kind == "SESSIONS_UPDATED")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        assert_eq!(announced["action"], "upsert");
        assert_eq!(announced["session"]["sessionId"], json!(branch));
        let rows = rig.services.native.store.list(&cwd).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == json!(branch) && r["title"] == "Source title"));
        let records = rig.services.native.store.read(&cwd, &branch).unwrap();
        assert_eq!(records.len(), 2);
        assert!(records.iter().all(|r| r["sessionId"] == json!(branch)));
    }

    #[tokio::test]
    async fn fork_refusals_do_not_create_a_branch_or_announce_one() {
        let rig = TestRig::new();
        let cwd = source(&rig);
        for payload in [
            json!({"workingDir":cwd,"sessionId":"source","messageId":"send-1"}),
            json!({"workingDir":cwd,"sessionId":"source","messageId":"missing"}),
            json!({"workingDir":cwd,"sessionId":"missing","messageId":"send-2"}),
            json!({"workingDir":cwd,"sessionId":"source"}),
        ] {
            let answers = request(&rig, MessageType::FORK_NATIVE_SESSION, payload).await;
            let ack = answers.iter().find(|e| e.kind == "ACK").unwrap();
            assert_eq!(ack.payload.as_ref().unwrap()["status"], "error");
        }
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .all(|e| e.kind != "SESSIONS_UPDATED"));
        assert_eq!(rig.services.native.store.list(&cwd).unwrap().len(), 1);

        let roots = vec![std::path::PathBuf::from(&cwd)];
        let held = rig
            .services
            .native
            .checkpoints
            .reserve_run("source", &roots)
            .unwrap();
        let answers = request(
            &rig,
            MessageType::FORK_NATIVE_SESSION,
            json!({"workingDir":cwd,"sessionId":"source","messageId":"send-2"}),
        )
        .await;
        let ack = answers.iter().find(|e| e.kind == "ACK").unwrap();
        assert!(ack.payload.as_ref().unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("native turn or file restore"));
        drop(held);
        assert_eq!(rig.services.native.store.list(&cwd).unwrap().len(), 1);

        let child = rig.services.native.store.open(&cwd, "child").unwrap();
        drop(child);
        rig.services
            .native
            .store
            .set_delegation(&cwd, "child", &json!({"schemaVersion":1}))
            .unwrap();
        assert!(rig
            .services
            .native
            .fork_session(&cwd, "child", "send-2", &roots)
            .is_err());
    }

    #[tokio::test]
    async fn retained_task_files_are_listed_and_deleted_only_on_request() {
        let rig = TestRig::new();
        let root = rig.paths.data_dir().join("native-worktrees");
        std::fs::create_dir_all(&root).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let package = root.join(&id);
        std::fs::create_dir(&package).unwrap();
        std::fs::write(package.join("scratch.bin"), b"kept").unwrap();
        let list = request(&rig, MessageType::GET_NATIVE_RETENTION, json!({})).await;
        let payload = list
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        assert_eq!(
            payload["packages"].as_array().unwrap().len(),
            1,
            "{payload}"
        );
        assert_eq!(payload["packages"][0]["worktreeId"], json!(id));
        assert_eq!(payload["packages"][0]["state"], "invalid");
        assert!(payload["totalBytes"].as_u64().unwrap() > 0);
        let delete = request(
            &rig,
            MessageType::DELETE_NATIVE_RETENTION,
            json!({"worktreeId":id}),
        )
        .await;
        let ack = delete.iter().find(|e| e.kind == "ACK").unwrap();
        assert_eq!(ack.payload.as_ref().unwrap()["status"], "ok");
        assert!(!package.exists());
        let again = request(
            &rig,
            MessageType::DELETE_NATIVE_RETENTION,
            json!({"worktreeId":id}),
        )
        .await;
        let error = again.iter().find(|e| e.kind == "ERROR").unwrap();
        assert!(error.payload.as_ref().unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("missing"));
    }
}
