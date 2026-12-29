use crate::{Ctx, Envelope, HandlerResult};
use serde_json::{json, Value};
pub(super) async fn get_mcp(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, ctx.services.native.mcp.get());
    Ok(())
}
/// The global user-created command prefix rules. A broken file is a notice, not an error page and
/// never a widened policy.
pub(super) async fn get_permission_rules(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match (native.permission_rules(), native.permission_deny_rules()) {
        (Ok(rules), Ok(deny)) => json!({"rules": rules, "deny": deny}),
        (Err(notice), _) | (_, Err(notice)) => json!({"rules": [], "deny": [], "notice": notice}),
    };
    answer(&ctx, &request, Ok(result));
    Ok(())
}
/// Add one global deny rule. The user's explicit action in Settings only.
pub(super) async fn create_permission_deny_rule(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let prefix = request
            .payload_non_empty_str("prefix")
            .ok_or("prefix is required")?;
        let rule = ctx
            .services
            .native
            .create_permission_deny_rule(prefix)
            .await?;
        Ok(json!({"status":"ok","rule":rule}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Delete exactly one global command prefix rule. The user's explicit action only.
pub(super) async fn delete_permission_rule(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        ctx.services.native.delete_permission_rule(id).await?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// The global tool approval modes and the grants saved for every chat. A broken file is the default
/// card for every group, no saved grant and a notice, never a widened policy.
pub(super) async fn get_tool_approvals(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.tool_approvals()));
    Ok(())
}
/// Set one tool group's approval mode (`ask`, `chat`, `always` or `default`). The user's explicit
/// action in Settings only.
pub(super) async fn update_tool_approval_mode(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let group = request
            .payload_non_empty_str("group")
            .ok_or("group is required")?;
        let mode = request
            .payload_non_empty_str("mode")
            .ok_or("mode is required")?;
        ctx.services
            .native
            .set_tool_approval_mode(group, mode)
            .await?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Delete exactly one grant saved for every chat. The user's explicit action only.
pub(super) async fn delete_tool_grant(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        ctx.services.native.delete_tool_grant(id).await?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// What one built-in chat remembers as allowed. In memory only.
pub(super) async fn get_chat_grants(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = request
        .payload_non_empty_str("sessionId")
        .ok_or_else(|| "sessionId is required".to_owned())
        .map(|session| ctx.services.native.chat_grants(session));
    answer(&ctx, &request, result);
    Ok(())
}
/// Forget everything one built-in chat remembered as allowed; the next call asks again.
pub(super) async fn clear_chat_grants(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = request
        .payload_non_empty_str("sessionId")
        .ok_or_else(|| "sessionId is required".to_owned())
        .map(|session| {
            ctx.services.native.clear_grants(session);
            json!({"status":"ok"})
        });
    answer(&ctx, &request, result);
    Ok(())
}
/// The plugins in the app's data directory, with their state and what each holds. Never a project.
pub(super) async fn get_plugins(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    answer(&ctx, &request, Ok(native.plugins.view(&native.mcp.config)));
    Ok(())
}
/// What a click on a plugin did to the MCP servers reaches the MCP panel like any other change.
fn answer_plugin_change(
    ctx: &Ctx,
    request: &Envelope,
    before: Result<String, String>,
    result: Result<Value, String>,
) {
    // The app's own plugins' servers are in no file: one turned off goes here too.
    ctx.services.native.mcp.retire_removed();
    if before != ctx.services.native.mcp.config.generation() {
        ctx.broadcast(
            crate::MessageType::NATIVE_MCP_SERVERS_UPDATED,
            serde_json::Map::new(),
        );
    }
    // A plugin brings agents and skills of its own, so the lists of both change with it.
    if result.is_ok() {
        updated(ctx, crate::MessageType::NATIVE_AGENTS_UPDATED, None);
        updated(ctx, crate::MessageType::NATIVE_SKILLS_UPDATED, None);
    }
    answer(ctx, request, result);
}
/// Explicit user action: copy a local folder they pick in as a plugin, off until they turn it on.
pub(super) async fn install_plugin(ctx: Ctx, request: Envelope) -> HandlerResult {
    let picked = ctx
        .services
        .host
        .pick_files(crate::host::PickMode::Folders, false)
        .await
        .map_err(|error| format!("Could not choose a folder: {error}"));
    let native = &ctx.services.native;
    let before = native.mcp.config.generation();
    let result = picked.and_then(|paths| match paths.first() {
        Some(path) => native
            .plugins
            .install(std::path::Path::new(path), &native.mcp.config),
        None => Ok(native.plugins.view(&native.mcp.config)),
    });
    answer_plugin_change(&ctx, &request, before, result);
    Ok(())
}
/// Explicit user action: turn a plugin on for the exact contents the page showed, or off.
pub(super) async fn set_plugin_enabled(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let before = native.mcp.config.generation();
    let result = match (
        request.payload_non_empty_str("name"),
        request.payload_bool("enabled"),
    ) {
        (Some(name), Some(enabled)) => native.plugins.set_enabled(
            name,
            enabled,
            request.payload_non_empty_str("sha256"),
            &native.mcp.config,
        ),
        _ => Err("name and enabled are required".to_owned()),
    };
    answer_plugin_change(&ctx, &request, before, result);
    Ok(())
}
/// Explicit user action: grant the hooks of a plugin that is on, as they saw them.
pub(super) async fn enable_plugin_hooks(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match request.payload_non_empty_str("name") {
        Some(name) => native.plugins.enable_hooks(
            name,
            request.payload_non_empty_str("sha256"),
            &native.mcp.config,
        ),
        None => Err("name is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: delete the app's copy of a plugin.
pub(super) async fn delete_plugin(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let before = native.mcp.config.generation();
    let result = match request.payload_non_empty_str("name") {
        Some(name) => native.plugins.delete(name, &native.mcp.config),
        None => Err("name is required".to_owned()),
    };
    answer_plugin_change(&ctx, &request, before, result);
    Ok(())
}
/// Explicit user action: look again for what the app's own plugins need (Node.js, a browser) and
/// start what they install for themselves that has not run yet.
pub(super) async fn check_plugins(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    answer(
        &ctx,
        &request,
        Ok(native.plugins.check_again(&native.mcp.config)),
    );
    Ok(())
}
/// Explicit user action: install again what one of the app's plugins installs for itself.
pub(super) async fn reinstall_plugin(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match request.payload_non_empty_str("name") {
        Some(name) => native.plugins.reinstall(name, &native.mcp.config),
        None => Err("name is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: save the key one of the app's plugins sends to its own service, or remove
/// it with an empty value. The answer is the plugins list, which says only whether a key is saved.
pub(super) async fn set_plugin_key(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match (
        request.payload_non_empty_str("name"),
        request.payload_non_empty_str("id"),
    ) {
        (Some(name), Some(id)) => native.plugins.set_key(
            name,
            id,
            request.payload_non_empty_str("value"),
            &native.mcp.config,
        ),
        _ => Err("name and id are required".to_owned()),
    };
    // A server started with the old key is not what the user asked for now.
    native.mcp.retire_removed();
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: show the plugins folder, creating it when it is not there yet.
pub(super) async fn open_plugins_folder(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let folder = ctx.services.native.plugins.ensure_folder()?;
        ctx.services
            .host
            .reveal_path(&folder)
            .await
            .map_err(|error| format!("Could not open the plugins folder: {error}"))?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: sign in to a provider profile with its own issuer details. Answers as soon as
/// there is something to show; how the sign-in ended comes as a push. No token ever leaves the core.
pub(super) async fn sign_in_provider(ctx: Ctx, request: Envelope) -> HandlerResult {
    let started = async {
        let profile = request
            .payload_non_empty_str("profileId")
            .ok_or("profileId is required")?
            .to_owned();
        let flow = request
            .payload_non_empty_str("flow")
            .ok_or("flow is required")?;
        let start = ctx
            .services
            .native
            .config
            .begin_sign_in(&profile, flow)
            .await?;
        let page = start.answer["verificationUriComplete"]
            .as_str()
            .or_else(|| start.answer["verificationUri"].as_str())
            .or_else(|| start.answer["url"].as_str())
            .unwrap_or("")
            .to_owned();
        if let Err(error) = ctx.services.host.open_url(&page).await {
            // The device flow's code can still be typed on another device; a browser flow has no way on.
            if flow != "device" {
                ctx.services.native.config.sign_in.cancel(&profile);
                return Err(format!("Could not open the sign-in page: {error}"));
            }
        }
        Ok::<_, String>((profile, start))
    }
    .await;
    match started {
        Err(error) => answer(&ctx, &request, Err(error)),
        Ok((profile, start)) => {
            answer(&ctx, &request, Ok(start.answer));
            let watcher = ctx.clone();
            tokio::spawn(async move {
                let outcome = start
                    .result
                    .await
                    .unwrap_or_else(|_| Err("The sign-in was interrupted.".to_owned()));
                let mut payload = serde_json::Map::new();
                payload.insert("profileId".into(), json!(profile));
                payload.insert(
                    "status".into(),
                    json!(if outcome.is_ok() { "ok" } else { "failed" }),
                );
                if let Err(error) = outcome {
                    payload.insert("error".into(), json!(error));
                }
                watcher.broadcast(
                    crate::MessageType::NATIVE_PROVIDER_SIGN_IN_FINISHED,
                    payload,
                );
            });
        }
    }
    Ok(())
}
pub(super) async fn cancel_provider_sign_in(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("profileId") {
        Some(profile) => {
            ctx.services.native.config.sign_in.cancel(profile);
            Ok(json!({"status":"ok"}))
        }
        None => Err("profileId is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: forget this profile's tokens. A chat that needs them next waits for a sign-in.
pub(super) async fn sign_out_provider(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("profileId") {
        Some(profile) => {
            ctx.services.native.config.sign_in.clear(profile);
            Ok(json!({"status":"ok"}))
        }
        None => Err("profileId is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// The user's own commands from the app's data directory. Global only, never a project.
pub(super) async fn get_commands(ctx: Ctx, request: Envelope) -> HandlerResult {
    let mut list = ctx.services.native.commands.list();
    list["skills"] = serde_json::json!(ctx.services.native.skills.skill_commands());
    answer(&ctx, &request, Ok(list));
    Ok(())
}
/// Explicit user action: show the commands folder, creating it when it is not there yet.
pub(super) async fn open_commands_folder(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let folder = ctx.services.native.commands.ensure_folder()?;
        ctx.services
            .host
            .reveal_path(&folder)
            .await
            .map_err(|error| format!("Could not open the commands folder: {error}"))?;
        Ok(json!({"status":"ok","folder":folder}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// The installed skills and whether each one is enabled.
pub(super) async fn get_skills(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.skills.list()));
    Ok(())
}
/// Turn one installed skill on or off. Nothing else changes: a skill cannot grant authority.
pub(super) async fn set_skill_enabled(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let enabled = request
            .payload_bool("enabled")
            .ok_or("enabled is required")?;
        ctx.services.native.skills.set_enabled(name, enabled)
    }
    .await;
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// The user's agent files and whether each one is enabled.
pub(super) async fn get_agents(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.agents.list()));
    Ok(())
}
/// Turn one agent file on or off. Nothing else changes: an agent file cannot grant authority.
pub(super) async fn set_agent_enabled(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let enabled = request
            .payload_bool("enabled")
            .ok_or("enabled is required")?;
        ctx.services.native.agents.set_enabled(name, enabled)
    }
    .await;
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_AGENTS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Tell every window and paired device that agents, skills or team templates changed, so each
/// reloads what it shows. The push carries no content: a reload reads it.
fn updated(ctx: &Ctx, kind: crate::MessageType, name: Option<&str>) {
    let mut payload = serde_json::Map::new();
    if let Some(name) = name {
        payload.insert("name".into(), json!(name));
    }
    ctx.broadcast(kind, payload);
}
/// One agent for the editor: its fields, exact text and digest, source, and the teams that name it.
pub(super) async fn get_agent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match request.payload_non_empty_str("name") {
        Some(name) => native.agents.detail(name, &native.teams),
        None => Err("name is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: a new agent file of the user's, from the editor's fields or its text.
pub(super) async fn create_agent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let name = request.payload_str("name").unwrap_or("").trim();
    let result = request
        .payload
        .as_ref()
        .ok_or_else(|| "A payload is required.".to_owned())
        .and_then(crate::native::agents::edit_content)
        .and_then(|content| native.agents.create(name, content, &native.teams));
    if result.is_ok() {
        updated(&ctx, crate::MessageType::NATIVE_AGENTS_UPDATED, Some(name));
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: save an agent file of the user's over the exact bytes the editor loaded,
/// and rename it (in every team template too) when `newName` differs.
pub(super) async fn update_agent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = (|| {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let base = request
            .payload_non_empty_str("baseDigest")
            .ok_or("baseDigest is required")?;
        let new_name = request.payload_str("newName").map(str::trim);
        let content = crate::native::agents::edit_content(request.payload.as_ref().unwrap())?;
        native
            .agents
            .update(name, new_name, base, content, &native.teams)
    })();
    if let Ok(saved) = &result {
        updated(
            &ctx,
            crate::MessageType::NATIVE_AGENTS_UPDATED,
            request.payload_str("name"),
        );
        if saved["teams"]
            .as_array()
            .is_some_and(|teams| !teams.is_empty())
        {
            updated(
                &ctx,
                crate::MessageType::NATIVE_TEAM_TEMPLATES_UPDATED,
                None,
            );
        }
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: delete an agent file of the user's. Team templates that name it stay.
pub(super) async fn delete_agent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = &ctx.services.native;
    let result = match request.payload_non_empty_str("name") {
        Some(name) => native.agents.delete(
            name,
            request.payload_non_empty_str("baseDigest"),
            &native.teams,
        ),
        None => Err("name is required".to_owned()),
    };
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_AGENTS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: the host's file dialog, then the picked agent file copied in after the
/// same checks as a create.
pub(super) async fn import_agent(ctx: Ctx, request: Envelope) -> HandlerResult {
    let picked = ctx
        .services
        .host
        .pick_files(crate::host::PickMode::Files, false)
        .await
        .map_err(|error| format!("Could not choose a file: {error}"));
    let native = &ctx.services.native;
    let result = picked.and_then(|paths| match paths.first() {
        Some(path) => native
            .agents
            .import(std::path::Path::new(path), &native.teams),
        None => Ok(json!({"status":"cancelled"})),
    });
    if result.as_ref().is_ok_and(|answer| answer["status"] == "ok") {
        updated(&ctx, crate::MessageType::NATIVE_AGENTS_UPDATED, None);
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// The built-in tools an agent's allow-list can name, with a group and one line each.
pub(super) async fn get_tools(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(crate::native::agents::tool_catalogue()));
    Ok(())
}
/// Explicit user action: one model request drafts an agent or a skill from the user's words. Nothing
/// is saved; the editor fills its fields and the user saves them through the usual checks.
async fn write_draft(
    ctx: Ctx,
    request: Envelope,
    kind: crate::native::draft::Kind,
) -> HandlerResult {
    let text = request.payload_str("text").unwrap_or("").to_owned();
    let result = match ctx.services.native.config.load() {
        Ok(profile) => crate::native::draft::write(&profile, kind, &text).await,
        Err(error) => Err(error),
    };
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn write_agent_draft(ctx: Ctx, request: Envelope) -> HandlerResult {
    write_draft(ctx, request, crate::native::draft::Kind::Agent).await
}
pub(super) async fn write_skill_draft(ctx: Ctx, request: Envelope) -> HandlerResult {
    write_draft(ctx, request, crate::native::draft::Kind::Skill).await
}
/// Explicit user action: the message in the composer, written more clearly by one model request.
pub(super) async fn improve_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let text = request.payload_str("text").unwrap_or("").to_owned();
    let result = match ctx.services.native.config.load() {
        Ok(profile) => crate::native::assist::improve_message(&profile, &text).await,
        Err(error) => Err(error),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: where a chat stands, from the text of it the page sends along.
pub(super) async fn summarize_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let text = request.payload_str("text").unwrap_or("").to_owned();
    let language = request.payload_str("language").unwrap_or("en").to_owned();
    let result = match ctx.services.native.config.load() {
        Ok(profile) => crate::native::assist::summarize_chat(&profile, &text, &language).await,
        Err(error) => Err(error),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// One skill for the editor: its fields, exact `SKILL.md` and digest, source, and its own files.
pub(super) async fn get_skill(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("name") {
        Some(name) => ctx.services.native.skills.detail(name),
        None => Err("name is required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: a new skill folder of the user's, from the editor's fields or its text.
pub(super) async fn create_skill(ctx: Ctx, request: Envelope) -> HandlerResult {
    let name = request.payload_str("name").unwrap_or("").trim();
    let result = request
        .payload
        .as_ref()
        .ok_or_else(|| "A payload is required.".to_owned())
        .and_then(crate::native::skills::edit_content)
        .and_then(|content| ctx.services.native.skills.create(name, content));
    if result.is_ok() {
        updated(&ctx, crate::MessageType::NATIVE_SKILLS_UPDATED, Some(name));
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: save a `SKILL.md` of the user's over the exact bytes the editor loaded, and
/// rename the folder when `newName` differs.
pub(super) async fn update_skill(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let base = request
            .payload_non_empty_str("baseDigest")
            .ok_or("baseDigest is required")?;
        let new_name = request.payload_str("newName").map(str::trim);
        let content = crate::native::skills::edit_content(request.payload.as_ref().unwrap())?;
        ctx.services
            .native
            .skills
            .update(name, new_name, base, content)
    })();
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: delete a skill folder of the user's with all its files.
pub(super) async fn delete_skill(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("name") {
        Some(name) => ctx
            .services
            .native
            .skills
            .delete(name, request.payload_non_empty_str("baseDigest")),
        None => Err("name is required".to_owned()),
    };
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: the host's folder dialog, then the picked skill folder copied in within the
/// loader's limits.
pub(super) async fn import_skill(ctx: Ctx, request: Envelope) -> HandlerResult {
    let picked = ctx
        .services
        .host
        .pick_files(crate::host::PickMode::Folders, false)
        .await
        .map_err(|error| format!("Could not choose a folder: {error}"));
    let result = picked.and_then(|paths| match paths.first() {
        Some(path) => ctx
            .services
            .native
            .skills
            .import(std::path::Path::new(path)),
        None => Ok(json!({"status":"cancelled"})),
    });
    if result.as_ref().is_ok_and(|answer| answer["status"] == "ok") {
        updated(&ctx, crate::MessageType::NATIVE_SKILLS_UPDATED, None);
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// One text file of a skill (the user's or a plugin's) for the editor.
pub(super) async fn get_skill_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match (
        request.payload_non_empty_str("name"),
        request.payload_non_empty_str("path"),
    ) {
        (Some(name), Some(path)) => ctx.services.native.skills.get_file(name, path),
        _ => Err("name and path are required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: create, replace or move one file of a skill of the user's.
pub(super) async fn update_skill_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let path = request
            .payload_non_empty_str("path")
            .ok_or("path is required")?;
        let content = crate::native::skills::edit_file_content(request.payload.as_ref().unwrap())?;
        ctx.services.native.skills.update_file(
            name,
            path,
            request.payload_non_empty_str("newPath"),
            content,
            request.payload_non_empty_str("baseDigest"),
        )
    })();
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: delete one file of a skill of the user's.
pub(super) async fn delete_skill_file(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match (
        request.payload_non_empty_str("name"),
        request.payload_non_empty_str("path"),
    ) {
        (Some(name), Some(path)) => ctx.services.native.skills.delete_file(
            name,
            path,
            request.payload_non_empty_str("baseDigest"),
        ),
        _ => Err("name and path are required".to_owned()),
    };
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: the host's file dialog, then the picked files copied into one folder of a
/// skill of the user's. The skill and the folder are checked before the dialog opens.
pub(super) async fn add_skill_files(ctx: Ctx, request: Envelope) -> HandlerResult {
    let skills = &ctx.services.native.skills;
    let result = async {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        let folder = request
            .payload_non_empty_str("folder")
            .ok_or("folder is required")?;
        skills.add_files(name, folder, &[])?;
        let picked = ctx
            .services
            .host
            .pick_files(crate::host::PickMode::Files, true)
            .await
            .map_err(|error| format!("Could not choose files: {error}"))?;
        if picked.is_empty() {
            return Ok(json!({"status":"cancelled"}));
        }
        let sources = picked
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        skills.add_files(name, folder, &sources)
    }
    .await;
    if result.as_ref().is_ok_and(|answer| answer["status"] == "ok") {
        updated(
            &ctx,
            crate::MessageType::NATIVE_SKILLS_UPDATED,
            request.payload_str("name"),
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// The user's own command hooks: the state, every hook with its exact command, and what is skipped.
pub(super) async fn get_hooks(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.hooks.view()));
    Ok(())
}
/// Add one hook. The grant moves to the new bytes only if it matched the file before the edit.
pub(super) async fn add_hook(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .native
        .hooks
        .add(request.payload.as_ref().unwrap_or(&Value::Null));
    answer(&ctx, &request, result);
    Ok(())
}
/// Delete exactly one hook by the id the panel showed.
pub(super) async fn delete_hook(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .native
        .hooks
        .delete(request.payload.as_ref().unwrap_or(&Value::Null));
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: grant the exact bytes of the hooks file they have just reviewed.
pub(super) async fn enable_hooks(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(
        &ctx,
        &request,
        ctx.services
            .native
            .hooks
            .enable(request.payload_non_empty_str("sha256")),
    );
    Ok(())
}
/// The user's switch on one of the app's own hooks.
pub(super) async fn set_app_hook_enabled(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match (
        request.payload_non_empty_str("id"),
        request.payload_bool("enabled"),
    ) {
        (Some(id), Some(enabled)) => ctx.services.native.hooks.set_app_hook_enabled(id, enabled),
        _ => Err("id and enabled are required".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Explicit user action: show the folder that holds the hooks file, without writing it.
pub(super) async fn open_hooks_folder(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let folder = ctx.services.native.hooks.folder();
        std::fs::create_dir_all(&folder)
            .map_err(|_| "Could not create the data folder.".to_owned())?;
        ctx.services
            .host
            .reveal_path(folder.to_str().ok_or("The data folder path is not UTF-8")?)
            .await
            .map_err(|error| format!("Could not open the hooks folder: {error}"))?;
        Ok(json!({"status":"ok","folder":folder}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Token usage per chat and per day. Reads the journals on this request and never writes them.
pub(super) async fn get_usage(ctx: Ctx, request: Envelope) -> HandlerResult {
    let store = ctx.services.native.store.clone();
    let working_dir = request
        .payload_non_empty_str("workingDir")
        .map(str::to_owned);
    let offset = request
        .payload_value("utcOffsetMinutes")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let result = tokio::task::spawn_blocking(move || {
        crate::native::usage_report::report(
            &store,
            working_dir.as_deref(),
            offset,
            &crate::native::usage_report::Limits::default(),
        )
    })
    .await
    .map_err(|error| crate::HandlerError(error.to_string()))?;
    answer(&ctx, &request, result);
    Ok(())
}
/// The indexes `search_code` keeps, for the embedding model's row in Settings.
pub(super) async fn get_code_indexes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let index = ctx.services.native.code_index.clone();
    let listed = tokio::task::spawn_blocking(move || index.list())
        .await
        .map_err(|error| crate::HandlerError(error.to_string()))?;
    answer(&ctx, &request, Ok(listed));
    Ok(())
}
/// Removes every index and answers the list that is left. A chat's next search makes its own again.
pub(super) async fn delete_code_indexes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let index = ctx.services.native.code_index.clone();
    let result = tokio::task::spawn_blocking(move || index.delete_all().map(|()| index.list()))
        .await
        .map_err(|error| crate::HandlerError(error.to_string()))?;
    answer(&ctx, &request, result);
    Ok(())
}
/// What the built-in agent is doing, for the monitor page: read-only and from what the core holds.
pub(super) async fn get_monitor(ctx: Ctx, request: Envelope) -> HandlerResult {
    let native = ctx.services.native.clone();
    let result = tokio::task::spawn_blocking(move || native.monitor())
        .await
        .map_err(|error| crate::HandlerError(error.to_string()))?;
    answer(&ctx, &request, result);
    Ok(())
}
/// The global web search choice. Never the key, only whether one resolves and where it lives.
pub(super) async fn get_system_prompt(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.system_prompt.view()));
    Ok(())
}
/// Save the built-in agent's system prompt. Global only, and used from the next model request.
pub(super) async fn update_system_prompt(ctx: Ctx, request: Envelope) -> HandlerResult {
    let text = request.payload_non_empty_str("text").unwrap_or("");
    let result = ctx.services.native.system_prompt.update(text);
    answer(&ctx, &request, result);
    Ok(())
}
/// Return the built-in agent to its default system prompt.
pub(super) async fn delete_system_prompt(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.native.system_prompt.delete();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn get_formatter(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.formatter.view()));
    Ok(())
}
/// Save the optional formatter. This is the one action that replaces a file this version could not
/// read.
pub(super) async fn update_formatter(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.clone().unwrap_or(Value::Null);
    let result = ctx.services.native.formatter.update(&payload);
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn get_team_templates(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.teams.view()));
    Ok(())
}
/// Save a new team template. Like an update, this is the one action that replaces a file this
/// version could not read, keeping its bytes aside.
pub(super) async fn create_team_template(ctx: Ctx, request: Envelope) -> HandlerResult {
    let mut payload = request.payload.clone().unwrap_or(Value::Null);
    if let Some(object) = payload.as_object_mut() {
        object.remove("id");
    }
    let result = ctx.services.native.save_team_template(&payload);
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_TEAM_TEMPLATES_UPDATED,
            None,
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn update_team_template(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.clone().unwrap_or(Value::Null);
    let result = match request.payload_non_empty_str("id") {
        Some(_) => ctx.services.native.save_team_template(&payload),
        None => Err("id is required".into()),
    };
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_TEAM_TEMPLATES_UPDATED,
            None,
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn delete_team_template(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("id") {
        Some(id) => ctx.services.native.teams.delete(id),
        None => Err("id is required".into()),
    };
    if result.is_ok() {
        updated(
            &ctx,
            crate::MessageType::NATIVE_TEAM_TEMPLATES_UPDATED,
            None,
        );
    }
    answer(&ctx, &request, result);
    Ok(())
}
/// The built-in agent's memory: the entries for every chat, the switches, each project that has
/// memory and the saves that wait for the user. Reads the app's own data, never a project folder.
pub(super) async fn get_memory(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.memory.view()));
    Ok(())
}
/// Change memory's switches (`enabled`, `capture`, `refine`, `curate`, `promptBytes`). Like the changes of the
/// entries for every chat below, this is the one action that replaces a file this version could
/// not read, keeping its bytes aside.
pub(super) async fn update_memory(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload.as_ref() {
        Some(payload) => ctx.services.native.memory.update_options(payload),
        None => Err("enabled, capture, refine, curate or promptBytes is required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// An entry the user typed, for every chat or (with `folder`) for one project. The agent's own
/// saves go through `set_memory`.
pub(super) async fn create_memory_entry(ctx: Ctx, request: Envelope) -> HandlerResult {
    let memory = &ctx.services.native.memory;
    let result = match (
        request.payload_non_empty_str("key"),
        request.payload_non_empty_str("text"),
        request.payload_non_empty_str("folder"),
    ) {
        (Some(key), Some(text), Some(folder)) => {
            memory.create_project_entry(folder, key, request.payload_non_empty_str("type"), text)
        }
        (Some(key), Some(text), None) => memory.create_entry(key, text, "settings", None),
        (None, ..) => Err("key is required".into()),
        (_, None, _) => Err("text is required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn update_memory_entry(ctx: Ctx, request: Envelope) -> HandlerResult {
    let memory = &ctx.services.native.memory;
    let result = match (
        request.payload_non_empty_str("key"),
        request.payload_non_empty_str("text"),
        request.payload_non_empty_str("folder"),
    ) {
        (Some(key), Some(text), Some(folder)) => memory.update_project_entry(folder, key, text),
        (Some(key), Some(text), None) => memory.update_entry(key, text),
        (None, ..) => Err("key is required".into()),
        (_, None, _) => Err("text is required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn delete_memory_entry(ctx: Ctx, request: Envelope) -> HandlerResult {
    let memory = &ctx.services.native.memory;
    let result = match (
        request.payload_non_empty_str("key"),
        request.payload_non_empty_str("folder"),
    ) {
        (Some(key), Some(folder)) => memory.delete_project_entry(folder, key),
        (Some(key), None) => memory.delete_entry(key),
        (None, _) => Err("key is required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Take back one save of a project's entry the chat showed.
pub(super) async fn undo_memory_entry(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match (
        request.payload_non_empty_str("folder"),
        request.payload_non_empty_str("key"),
        request.payload_non_empty_str("updatedAt"),
    ) {
        (Some(folder), Some(key), Some(updated_at)) => ctx
            .services
            .native
            .memory
            .undo_project_entry(folder, key, updated_at),
        _ => Err("folder, key and updatedAt are required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// The user says in a chat whether a project's entry that memory delivered helped.
pub(super) async fn update_memory_entry_helpful(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match (
        request.payload_non_empty_str("folder"),
        request.payload_non_empty_str("key"),
        request.payload_non_empty_str("hash"),
        request.payload_bool("helpful"),
    ) {
        (Some(folder), Some(key), Some(hash), Some(helpful)) => ctx
            .services
            .native
            .memory
            .set_project_entry_helpful(folder, key, hash, helpful),
        _ => Err("folder, key, hash and helpful are required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// Delete a project's archived entries for good: the user's own act, and the one place memory files
/// are deleted.
pub(super) async fn delete_memory_archive(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_non_empty_str("folder") {
        Some(folder) => ctx.services.native.memory.delete_project_archive(folder),
        None => Err("folder is required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
/// The user's answer to a save that waited for them.
pub(super) async fn resolve_memory_pending(ctx: Ctx, request: Envelope) -> HandlerResult {
    let approved = request
        .payload
        .as_ref()
        .and_then(|payload| payload["approved"].as_bool());
    let result = match (request.payload_non_empty_str("id"), approved) {
        (Some(id), Some(approved)) => ctx.services.native.memory.resolve_pending(id, approved),
        _ => Err("id and approved are required".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn get_web_search(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.native.web_search.view()));
    Ok(())
}
/// Save any of the choices: `provider` (`auto`, `serper`, `exa`, `parallel`, `tinyfish`,
/// `firecrawl`, `tavily`, `searxng` or `off`), `fallback`, `scraper`, `reranker` and `searxngUrl`.
/// This is the one action that replaces a settings file this version could not read.
pub(super) async fn update_web_search(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let changes = request
            .payload
            .as_ref()
            .filter(|payload| payload.is_object())
            .ok_or("The web search settings must be an object")?;
        ctx.services.native.web_search.update(changes)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Save or clear one service's key (`service`; the chosen provider's when absent). A string sets
/// it; null clears it.
pub(super) async fn set_web_search_key(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let payload = request.payload.as_ref();
        let secret = match payload.and_then(|payload| payload.get("apiKey")) {
            Some(Value::String(key)) => Some(key.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err("apiKey must be a string or null".to_owned()),
        };
        let service = match payload.and_then(|payload| payload.get("service")) {
            Some(Value::String(service)) => Some(service.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err("service must be a string".to_owned()),
        };
        ctx.services.native.web_search.set_key(service, secret)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
/// One fixed harmless query through the whole pipeline, only because the user clicked "Test
/// search".
pub(super) async fn test_web_search(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let config = ctx
            .services
            .native
            .web_search
            .search()
            .ok_or("Web search is off in Settings › Tools & MCP servers › Web search")?;
        let mut outcome = crate::native::tools::web_search::test(&config).await?;
        outcome["status"] = json!("ok");
        Ok(outcome)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// The one action that removes a key from the provider file: write it to Windows Credential
/// Manager, read it back, compare, and only then rewrite the file without it.
pub(super) async fn move_credential(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .native
        .config
        .move_key_to_store(request.payload_non_empty_str("profileId"));
    answer(&ctx, &request, result);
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
    ctx.services.roots_of(cwd, id).await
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
            Some(intent) => vec![ctx
                .services
                .native
                .worktrees
                .execution_root(&intent)
                .unwrap_or_else(|_| intent.tree())],
            None => ctx
                .services
                .native
                .verify_native_task(cwd, root, run, task, id)?,
        };
        return Ok((cwd.into(), id.into(), roots));
    }
    Ok((cwd.into(), id.into(), workspace_roots(ctx, cwd, id).await?))
}
/// One image a turn stored. The bytes stay out of the journal, so a transcript asks for them here;
/// the stored copy is rechecked exactly as a provider request does, so only that file can answer.
pub(super) async fn get_image(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let id = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?;
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir is required")?;
        let attachment = request.payload.as_ref().ok_or("path is required")?;
        ctx.services.native.stored_image(cwd, id, attachment)
    })();
    answer(&ctx, &request, result);
    Ok(())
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
            .preview_workspace(&ctx.services.native, &cwd, &id, checkpoint, &roots)
            .await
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
fn transfer_answer(ctx: &Ctx, request: &Envelope, answer: Value) {
    ctx.ack(request, answer.as_object().cloned().unwrap_or_default());
}
/// A file job off the async workers: a chat with many images is hundreds of megabytes of JSON.
async fn in_file_thread<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|_| "The file could not be handled.".to_string())?
}
/// `EXPORT_NATIVE_CHAT`: the save dialog, then one built-in chat as one file.
pub(super) async fn export_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?
            .to_owned();
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir is required")?
            .to_owned();
        let native = ctx.services.native.clone();
        let name = crate::native::transfer::export_file_name(&native.store, &cwd, &id);
        let picked = ctx
            .services
            .host
            .pick_save_path(&name)
            .await
            .map_err(|error| error.to_string())?;
        let Some(path) = picked else {
            return Ok::<_, String>(json!({"status":"cancelled"}));
        };
        let target = std::path::PathBuf::from(&path);
        in_file_thread(move || native.export_chat(&cwd, &id, &target)).await?;
        Ok(json!({"status":"ok","path":path}))
    }
    .await;
    let answer = result.unwrap_or_else(|error| json!({"status":"error","error":error}));
    transfer_answer(&ctx, &request, answer);
    Ok(())
}
/// `IMPORT_NATIVE_CHAT`: the file, then the project it goes under, then a new chat opened in a window.
pub(super) async fn import_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    use crate::host::PickMode;
    let result = async {
        let host = &ctx.services.host;
        let picked = host
            .pick_files(PickMode::Files, false)
            .await
            .map_err(|error| error.to_string())?;
        let Some(file) = picked.into_iter().next() else {
            return Ok::<_, String>(None);
        };
        let picked = host
            .pick_files(PickMode::Folders, false)
            .await
            .map_err(|error| error.to_string())?;
        let Some(cwd) = picked.into_iter().next() else {
            return Ok(None);
        };
        let native = ctx.services.native.clone();
        let folder = cwd.clone();
        let id = in_file_thread(move || native.import_chat(&folder, std::path::Path::new(&file)))
            .await?;
        Ok(Some((id, cwd)))
    }
    .await;
    let answer = match result {
        Ok(None) => json!({"status":"cancelled"}),
        Ok(Some((id, cwd))) => {
            ctx.broadcast(
                crate::MessageType::SESSIONS_UPDATED,
                crate::sessions::updated::upsert_payload(&id, &cwd),
            );
            if let Err(error) = ctx.services.host.open_session(&id, Some(&cwd)).await {
                // The chat exists and the rail lists it; only the window did not open.
                tracing::warn!(session_id = %id, %error, "could not open the imported chat");
            }
            json!({"status":"ok","sessionId":id,"workingDir":cwd})
        }
        Err(error) => json!({"status":"error","error":error}),
    };
    transfer_answer(&ctx, &request, answer);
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
        capabilities = crate::engine::native_capabilities(profile["imageInput"] == true);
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
/// Add a named profile. A stored credential is never copied: the new profile starts without one.
pub(super) async fn create_profile(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let name = request
            .payload_non_empty_str("name")
            .ok_or("name is required")?;
        ctx.services
            .native
            .config
            .create(name, request.payload_non_empty_str("fromProfileId"))
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn delete_profile(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let id = request
            .payload_non_empty_str("profileId")
            .ok_or("profileId is required")?;
        ctx.services.native.config.delete(id)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
/// Models from the provider's documented list endpoint, or the default model and the reason when it
/// cannot give them. Nothing is cached on disk.
pub(super) async fn get_models(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .native
        .config
        .model_list(
            request.payload_non_empty_str("profileId"),
            request.payload_bool("refresh") == Some(true),
        )
        .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Switch this chat's model and profile from the next request. Refused while it is working.
pub(super) async fn set_chat_model(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir is required")?;
        let session = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?;
        let profile = request
            .payload_non_empty_str("profileId")
            .ok_or("profileId is required")?;
        let model = request
            .payload_non_empty_str("model")
            .ok_or("model is required")?;
        ctx.services.native.set_model(cwd, session, profile, model)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
/// This chat's supervised background processes; reading starts nothing.
pub(super) async fn get_processes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = request
        .payload_non_empty_str("sessionId")
        .ok_or_else(|| "sessionId is required".to_owned())
        .map(|session| Value::Object(ctx.services.native.processes.payload(session)));
    answer(&ctx, &request, result);
    Ok(())
}

/// What a background process of this chat has written, from a byte cursor, for the user to read. The
/// same read the agent's `read_process_output` does; it starts nothing and changes nothing.
pub(super) async fn read_process_output(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let session = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?;
        let id = request
            .payload_non_empty_str("processId")
            .ok_or("processId is required")?;
        let cursor = request
            .payload
            .as_ref()
            .and_then(|payload| payload.get("cursor"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output = request
            .payload_non_empty_str("workingDir")
            .and_then(|cwd| ctx.services.native.store.directory(cwd, session).ok())
            .map(|dir| dir.join("output"));
        ctx.services
            .native
            .processes
            .read_or_saved(session, output.as_deref(), id, cursor)
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// The user's own stop: end one supervised background process of this chat.
pub(super) async fn stop_process(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let session = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId is required")?;
        let id = request
            .payload_non_empty_str("processId")
            .ok_or("processId is required")?;
        let process = ctx.services.native.processes.stop(session, id)?;
        ctx.services.native.push_processes(session);
        Ok(json!({"status":"ok","process":process}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `WITHDRAW_STOPPED_MESSAGE`: the last turn of a built-in chat was stopped before the model
/// answered anything. It is taken back (`turn_withdrawn`, reason `stopped`) and its message and
/// attachments are answered, for the window to put back in the composer.
pub(super) async fn withdraw_stopped_message(ctx: Ctx, request: Envelope) -> HandlerResult {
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
        let native = &ctx.services.native;
        if !native.store.exists(cwd, id) {
            return Err("Native conversation not found".to_owned());
        }
        if native.store.delegation(cwd, id)?.is_some() {
            return Err("A task's chat has no composer.".to_owned());
        }
        // A message waiting in the queue would start right after; the stopped one stays then.
        if ctx.services.tasks.limiter().has_task(id) {
            return Err("This chat is busy.".to_owned());
        }
        let withdrawal = native.prepare_stopped_withdrawal(cwd, id, message)?;
        let roots = workspace_roots(&ctx, cwd, id).await?;
        native.withdraw_turn(cwd, &withdrawal, "stopped", &roots)?;
        Ok(json!({
            "status":"ok",
            "content":withdrawal.content,
            "attachments":withdrawal.attachments,
        }))
    }
    .await;
    answer(&ctx, &request, result);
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
        let profile = ctx
            .services
            .native
            .config
            .load_profile(request.payload_non_empty_str("profileId"))?;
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

/// One recording into text with a profile's speech-to-text model (`profileId`, else the active one).
/// The audio lives in memory for this one request; nothing is journaled or kept.
pub(super) async fn transcribe(ctx: Ctx, request: Envelope) -> HandlerResult {
    use super::super::native::transcription::{Transcriber, MAX_AUDIO_BYTES};
    use super::super::voice_control::speech::Dictation;
    use base64::Engine as _;
    let result = async {
        let audio = request
            .payload_non_empty_str("audio")
            .ok_or("The recording is empty.")?;
        if audio.len() > MAX_AUDIO_BYTES.div_ceil(3) * 4 {
            return Err(
                "The recording is longer than one speech-to-text request takes (25 MB).".to_owned(),
            );
        }
        let audio = base64::engine::general_purpose::STANDARD
            .decode(audio)
            .map_err(|_| "The recording could not be read.".to_owned())?;
        let mime = request
            .payload_non_empty_str("mimeType")
            .unwrap_or("audio/wav");
        let language = request.payload_non_empty_str("language").filter(|code| {
            (2..=3).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_lowercase())
        });
        let control = &ctx.services.voice_control;
        if request.payload_value("voiceControl") == Some(&Value::Bool(true)) {
            return control.transcribe(&audio, mime, language).await;
        }
        let profile = ctx
            .services
            .native
            .config
            .load_profile(request.payload_non_empty_str("profileId"));
        let transcriber = match profile.and_then(|profile| Transcriber::for_profile(&profile)) {
            Ok(transcriber) => transcriber,
            Err(reason) => {
                // No provider hears, but this computer can.
                if !control.speech.installed(&control.local_model()) {
                    return Err(reason);
                }
                return control.read_here(&audio, language, &Dictation).await;
            }
        };
        let started = std::time::Instant::now();
        let text = transcriber.transcribe(&audio, mime, language).await;
        tracing::info!(
            model = transcriber.model(),
            bytes = audio.len(),
            ms = started.elapsed().as_millis() as u64,
            ok = text.is_ok(),
            "speech-to-text request"
        );
        text
    }
    .await;
    let value = match result {
        Ok(text) => {
            // Voice control takes a whole command after a shorter pause.
            let complete = request.payload_value("voiceControl") == Some(&Value::Bool(true))
                && ctx
                    .services
                    .voice_control
                    .session()
                    .is_some_and(|session| session.complete(&text));
            json!({"status":"ok","text":text,"complete":complete})
        }
        Err(error) => json!({"status":"error","message":error}),
    };
    ctx.ack(&request, value.as_object().unwrap().clone());
    Ok(())
}

/// The chat a turn inspector request is about. The journal is read and nothing else, so a child needs
/// only to name the exact task that owns it (`nativeTask`), not a worktree that is still there.
fn turn_request(ctx: &Ctx, request: &Envelope) -> Result<(String, String), String> {
    let id = request
        .payload_non_empty_str("sessionId")
        .ok_or("sessionId is required")?;
    let cwd = request
        .payload_non_empty_str("workingDir")
        .ok_or("workingDir is required")?;
    let store = &ctx.services.native.store;
    if !store.exists(cwd, id) {
        return Err("Native conversation not found".into());
    }
    if store.delegation(cwd, id)?.is_some() {
        let reference = request
            .payload
            .as_ref()
            .and_then(|p| p.get("nativeTask"))
            .ok_or("Child turn requests require exact native task ownership")?;
        let root = reference["rootSessionId"]
            .as_str()
            .ok_or("rootSessionId required")?;
        let run = reference["rootRunId"]
            .as_str()
            .ok_or("rootRunId required")?;
        let task = reference["taskId"].as_str().ok_or("taskId required")?;
        let owner = store
            .task_delegation(cwd, id, task)?
            .ok_or("Native child ownership metadata is missing")?;
        if owner["rootSessionId"] != root || owner["rootRunId"] != run || owner["taskId"] != task {
            return Err("Child turn parent mismatch".into());
        }
    }
    Ok((cwd.into(), id.into()))
}
fn turn_seq(request: &Envelope) -> Result<u64, String> {
    request
        .payload
        .as_ref()
        .and_then(|p| p.get("turnSeq"))
        .and_then(Value::as_u64)
        .ok_or_else(|| "turnSeq is required".to_owned())
}
/// The turns of a chat for the turn inspector's picker. Read-only.
pub(super) async fn get_turns(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id) = turn_request(&ctx, &request)?;
        let native = ctx.services.native.clone();
        tokio::task::spawn_blocking(move || native.turn_list(&cwd, &id))
            .await
            .map_err(|error| error.to_string())?
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// One turn as steps and totals, derived from its journal records. Read-only.
pub(super) async fn get_turn_trace(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id) = turn_request(&ctx, &request)?;
        let seq = turn_seq(&request)?;
        let native = ctx.services.native.clone();
        tokio::task::spawn_blocking(move || native.turn_trace(&cwd, &id, seq))
            .await
            .map_err(|error| error.to_string())?
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// The journal records of one step of a turn, whole and unedited. Read-only.
pub(super) async fn get_turn_records(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id) = turn_request(&ctx, &request)?;
        let seq = turn_seq(&request)?;
        let seqs: Vec<u64> = request
            .payload
            .as_ref()
            .and_then(|p| p.get("seqs"))
            .and_then(Value::as_array)
            .ok_or("seqs is required")?
            .iter()
            .map(|value| value.as_u64().ok_or("seqs must be record numbers"))
            .collect::<Result<_, _>>()?;
        let native = ctx.services.native.clone();
        tokio::task::spawn_blocking(move || native.turn_records(&cwd, &id, seq, &seqs))
            .await
            .map_err(|error| error.to_string())?
    }
    .await;
    answer(&ctx, &request, result);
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
/// `UPDATE_NATIVE_GOAL`: pause, resume or clear the chat's goal. Setting one is a send.
pub(super) async fn update_native_goal(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let cwd = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir required")?;
        let id = request
            .payload_non_empty_str("sessionId")
            .ok_or("sessionId required")?;
        let status = request
            .payload_non_empty_str("status")
            .ok_or("status required")?;
        let roots = workspace_roots(&ctx, cwd, id).await?;
        ctx.services.native.update_goal(cwd, id, status, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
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
/// The plan on an open `propose_task_plan` card as the user edits it, checked by the core.
pub(super) async fn check_task_plan(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let id = request
            .payload_non_empty_str("requestId")
            .ok_or("requestId required")?;
        let plan = request.payload_value("plan").ok_or("plan required")?;
        ctx.services.native.check_task_plan(id, plan)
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
/// Preview the exact parent-file diff of one retained child task, with per-file conflicts. Writes
/// nothing. Only the terminal task receipt's saved changes are used.
pub(super) async fn preview_task_apply(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let intent = task_worktree_intent(&ctx, &request)?
            .ok_or("Legacy tasks have no saved worktree changes")?;
        verified_task_change_manifest(&ctx, &request, &intent)?;
        let (cwd, root, _, task) = task_scope(&request)?;
        let roots = workspace_roots(&ctx, cwd, root).await?;
        ctx.services
            .native
            .preview_task_apply(&intent, cwd, root, task, &roots)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Apply exactly the confirmed preview through the checkpoint ledger.
pub(super) async fn apply_task_result(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, root, _, task) = task_scope(&request)?;
        let apply = request
            .payload_non_empty_str("applyId")
            .ok_or("applyId is required")?;
        let roots = workspace_roots(&ctx, cwd, root).await?;
        let _update = ctx.services.rewinds.begin().map_err(str::to_owned)?;
        ctx.services
            .native
            .apply_task_result(cwd, root, task, &roots, apply)
            .await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Preview a recorded native edit for reversion; nothing is written.
pub(super) async fn preview_edit_revert(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let path = request
            .payload_non_empty_str("path")
            .ok_or("path is required")?;
        ctx.services.native.preview_revert(&cwd, &id, &roots, path)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}
/// Revert one recorded native edit, or the selected hunks of it.
pub(super) async fn revert_edit(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (cwd, id, roots) = checkpoint_request(&ctx, &request, true).await?;
        let preview = request
            .payload_non_empty_str("previewId")
            .ok_or("previewId is required")?;
        let hunks = request
            .payload
            .as_ref()
            .and_then(|payload| payload.get("hunks"))
            .map(|value| {
                value
                    .as_array()
                    .ok_or("hunks must be an array of indexes")?
                    .iter()
                    .map(|value| {
                        value
                            .as_u64()
                            .and_then(|value| usize::try_from(value).ok())
                            .ok_or_else(|| "hunks must be an array of indexes".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        let _update = ctx.services.rewinds.begin().map_err(str::to_owned)?;
        ctx.services
            .native
            .apply_revert(&cwd, &id, &roots, preview, hunks)
            .await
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
/// The exact child a message to a running task is about, which the window shows itself: the root's
/// task panel or the child chat.
fn steer_scope<'a>(
    ctx: &Ctx,
    request: &'a Envelope,
) -> Result<(&'a str, &'a str, &'a str, &'a str, &'a str), String> {
    let (cwd, root, run, task) = task_scope(request)?;
    let child = request
        .payload_non_empty_str("childSessionId")
        .ok_or("childSessionId required")?;
    let subscribed = ctx.services.sessions.subscribed_session(&ctx.connection);
    if subscribed.as_deref() != Some(root) && subscribed.as_deref() != Some(child) {
        return Err("Subscribe to the exact native root or child before writing to a child".into());
    }
    Ok((cwd, root, run, task, child))
}
/// `STEER_NATIVE_TASK`: one message to a running child, read at its next step.
pub(super) async fn steer_native_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task, child) = steer_scope(&ctx, &request)?;
        let content = request
            .payload
            .as_ref()
            .and_then(|p| p["content"].as_str())
            .ok_or("content required")?;
        ctx.services
            .native
            .steer_native_task(cwd, root, run, task, child, content)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
/// `CANCEL_NATIVE_TASK_STEER`: take back a message the child has not read yet.
pub(super) async fn cancel_native_task_steer(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task, child) = steer_scope(&ctx, &request)?;
        let message = request
            .payload_non_empty_str("messageId")
            .ok_or("messageId required")?;
        ctx.services
            .native
            .cancel_native_task_steer(cwd, root, run, task, child, message)
    })();
    answer(&ctx, &request, result);
    Ok(())
}
pub(super) async fn answer_native_task_permission(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (cwd, root, run, task) = task_scope(&request)?;
        let child = request
            .payload_non_empty_str("childSessionId")
            .ok_or("childSessionId required")?;
        // The window answering shows this request: on the root's task panel or in the child chat.
        let subscribed = ctx.services.sessions.subscribed_session(&ctx.connection);
        if subscribed.as_deref() != Some(root) && subscribed.as_deref() != Some(child) {
            return Err(
                "Subscribe to the exact native root or child before answering child permissions"
                    .into(),
            );
        }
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
        let network = request
            .payload
            .as_ref()
            .and_then(|p| p["network"].as_bool())
            .unwrap_or(false);
        let session = request
            .payload
            .as_ref()
            .and_then(|p| p["session"].as_bool())
            .unwrap_or(false);
        let reason = request.payload_non_empty_str("reason").map(str::to_owned);
        ctx.services.native.answer_native_task(
            cwd, root, run, task, child, child_run, permission, call, approved, network, session,
            reason,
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

    /// The Host's two dialogs, then the file: a chat goes out, comes back as a new one, and a broken
    /// file changes nothing.
    #[tokio::test]
    async fn a_chat_goes_out_through_the_save_dialog_and_comes_back_through_the_pickers() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("transfer");
        two_turns(&rig, &cwd, "source");
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("chat.aibridge-chat.json");
        let path = file.display().to_string();

        rig.host.set_picked(vec![]);
        let export = json!({"sessionId":"source","workingDir":cwd});
        let answers = request(&rig, MessageType::EXPORT_NATIVE_CHAT, export.clone()).await;
        assert_eq!(answers[0].payload.as_ref().unwrap()["status"], "cancelled");
        assert!(!file.exists());

        rig.host.set_picked(vec![path.clone()]);
        let answers = request(&rig, MessageType::EXPORT_NATIVE_CHAT, export).await;
        assert_eq!(answers[0].payload.as_ref().unwrap()["status"], "ok");
        assert!(file.is_file());

        // One answer serves both pickers here, so the file itself is asked for by a second rig call.
        let native = rig.services.native.clone();
        let id = native.import_chat(&cwd, &file).unwrap();
        assert_ne!(id, "source");
        assert!(native.store.exists(&cwd, &id));

        rig.host.set_picked(vec![]);
        let answers = request(&rig, MessageType::IMPORT_NATIVE_CHAT, json!({})).await;
        assert_eq!(answers[0].payload.as_ref().unwrap()["status"], "cancelled");

        std::fs::write(&file, "not a chat").unwrap();
        assert!(native.import_chat(&cwd, &file).is_err());
        let chats = native.store.list(&cwd).unwrap();
        assert_eq!(chats.len(), 2);
        let missing = json!({"sessionId":"nobody","workingDir":cwd});
        rig.host.set_picked(vec![path]);
        let answers = request(&rig, MessageType::EXPORT_NATIVE_CHAT, missing).await;
        assert_eq!(answers[0].payload.as_ref().unwrap()["status"], "error");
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
    async fn get_native_image_answers_only_the_exact_stored_file() {
        use base64::Engine as _;
        let rig = TestRig::new();
        let cwd = source(&rig);
        let dir = rig.services.native.store.directory(&cwd, "source").unwrap();
        let bytes = b"\x89PNG\r\n\x1a\nimage";
        let hash = crate::native::mcp::digest(bytes);
        std::fs::create_dir_all(dir.join("images")).unwrap();
        std::fs::write(dir.join("images").join(format!("{hash}.png")), bytes).unwrap();
        std::fs::write(dir.join("secret.txt"), "secret").unwrap();
        let ask = |payload: Value| {
            let rig = &rig;
            async move {
                let answers = request(rig, MessageType::GET_NATIVE_IMAGE, payload).await;
                let answer = answers
                    .iter()
                    .find(|e| e.kind == "ACK" || e.kind == "ERROR")
                    .unwrap();
                answer.payload.clone().unwrap()
            }
        };
        let path = format!("images/{hash}.png");
        let found = ask(json!({"workingDir":cwd,"sessionId":"source","path":path,"sha256":hash,"bytes":bytes.len()})).await;
        assert_eq!(found["mimeType"], "image/png", "{found}");
        assert_eq!(
            found["base64"],
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        for refused in [
            json!({"workingDir":cwd,"sessionId":"source","path":"secret.txt","sha256":hash,"bytes":6}),
            json!({"workingDir":cwd,"sessionId":"source","path":format!("images/../{hash}.png"),"sha256":hash,"bytes":bytes.len()}),
            json!({"workingDir":cwd,"sessionId":"source","path":path,"sha256":"0".repeat(64),"bytes":bytes.len()}),
            json!({"workingDir":cwd,"sessionId":"source","path":path,"sha256":hash,"bytes":1}),
            json!({"workingDir":cwd,"sessionId":"missing","path":path,"sha256":hash,"bytes":bytes.len()}),
            json!({"workingDir":cwd,"sessionId":"source"}),
        ] {
            let answer = ask(refused).await;
            assert!(answer["error"].is_string(), "{answer}");
            assert!(answer.get("base64").is_none());
        }
    }

    async fn ask(rig: &TestRig, kind: MessageType, payload: Value) -> Value {
        let answers = request(rig, kind, payload).await;
        answers
            .iter()
            .find(|e| e.kind == "ACK" || e.kind == "ERROR")
            .unwrap()
            .payload
            .clone()
            .unwrap()
    }

    #[tokio::test]
    async fn the_turn_inspector_reads_one_turn_and_refuses_what_is_not_asked_exactly() {
        let rig = TestRig::new();
        let cwd = source(&rig);
        let here = json!({"workingDir":cwd,"sessionId":"source"});
        let with = |extra: Value| {
            let mut payload = here.clone();
            payload
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            payload
        };

        let turns = ask(&rig, MessageType::GET_NATIVE_TURNS, here.clone()).await;
        assert_eq!(turns["turns"][0]["preview"], "second", "{turns}");
        assert_eq!(turns["turns"][1]["seq"], 1);
        assert_eq!(turns["turnsOmitted"], 0);

        let trace = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_TRACE,
            with(json!({"turnSeq":1})),
        )
        .await;
        assert_eq!(trace["turn"]["status"], "completed", "{trace}");
        assert_eq!(trace["turn"]["runId"], "run-1");
        let open = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_TRACE,
            with(json!({"turnSeq":3})),
        )
        .await;
        assert_eq!(open["turn"]["status"], "interrupted", "{open}");

        let records = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_RECORDS,
            with(json!({"turnSeq":1,"seqs":[1,2]})),
        )
        .await;
        assert_eq!(
            records["records"][0]["event"]["content"], "first",
            "{records}"
        );
        assert_eq!(records["records"].as_array().unwrap().len(), 2);

        let missing = |answer: &Value, text: &str| {
            assert!(
                answer["error"].as_str().is_some_and(|e| e.contains(text)),
                "{answer}"
            );
        };
        let no_session = ask(
            &rig,
            MessageType::GET_NATIVE_TURNS,
            json!({"workingDir":cwd}),
        )
        .await;
        missing(&no_session, "sessionId is required");
        let no_turn = ask(&rig, MessageType::GET_NATIVE_TURN_TRACE, here.clone()).await;
        missing(&no_turn, "turnSeq is required");
        let unknown = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_TRACE,
            with(json!({"turnSeq":2})),
        )
        .await;
        missing(&unknown, "This turn was not found.");
        let too_many: Vec<u64> = (1..=65).collect();
        let many = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_RECORDS,
            with(json!({"turnSeq":1,"seqs":too_many})),
        )
        .await;
        missing(&many, "1 to 64");
        let none = ask(
            &rig,
            MessageType::GET_NATIVE_TURN_RECORDS,
            with(json!({"turnSeq":1,"seqs":[]})),
        )
        .await;
        missing(&none, "1 to 64");
        let absent = ask(
            &rig,
            MessageType::GET_NATIVE_TURNS,
            json!({"workingDir":cwd,"sessionId":"nobody"}),
        )
        .await;
        missing(&absent, "not found");
    }

    #[tokio::test]
    async fn a_child_chat_is_inspected_only_with_the_exact_task_that_owns_it() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-child");
        two_turns(&rig, &cwd, "child");
        rig.services
            .native
            .store
            .set_delegation(
                &cwd,
                "child",
                &json!({"rootSessionId":"root","rootRunId":"run-r","taskId":"task-1","depth":1}),
            )
            .unwrap();
        let ask_with = |native_task: Option<Value>| {
            let mut payload = json!({"workingDir":cwd,"sessionId":"child"});
            if let Some(native_task) = native_task {
                payload["nativeTask"] = native_task;
            }
            payload
        };
        let bare = ask(&rig, MessageType::GET_NATIVE_TURNS, ask_with(None)).await;
        assert!(
            bare["error"].as_str().unwrap().contains("ownership"),
            "{bare}"
        );
        let wrong = ask(
            &rig,
            MessageType::GET_NATIVE_TURNS,
            ask_with(Some(
                json!({"rootSessionId":"other","rootRunId":"run-r","taskId":"task-1"}),
            )),
        )
        .await;
        assert!(
            wrong["error"].as_str().unwrap().contains("mismatch"),
            "{wrong}"
        );
        let right = ask(
            &rig,
            MessageType::GET_NATIVE_TURNS,
            ask_with(Some(
                json!({"rootSessionId":"root","rootRunId":"run-r","taskId":"task-1"}),
            )),
        )
        .await;
        assert_eq!(right["turns"].as_array().unwrap().len(), 2, "{right}");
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
            .contains("A turn or a file restore"));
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

    #[tokio::test]
    async fn the_users_commands_are_listed_from_the_data_directory_only() {
        let rig = TestRig::new();
        let folder = rig.paths.data_dir().join("commands");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("review.md"),
            "---\ndescription: Review it\n---\nLook at $ARGUMENTS",
        )
        .unwrap();
        let answers = request(&rig, MessageType::GET_NATIVE_COMMANDS, json!({})).await;
        let payload = answers
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        // The list itself is the answer; there is no separate status field to assert on.
        assert_eq!(payload["folder"], json!(folder.display().to_string()));
        assert_eq!(payload["commands"][0]["name"], "review");
        assert_eq!(payload["commands"][0]["description"], "Review it");
        assert_eq!(payload["commands"][0]["body"], "Look at $ARGUMENTS");
        // Opening the folder creates it and asks the host, which is the only way to the OS.
        std::fs::remove_dir_all(&folder).unwrap();
        let answers = request(&rig, MessageType::OPEN_NATIVE_COMMANDS_FOLDER, json!({})).await;
        let payload = answers
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        assert_eq!(payload["folder"], json!(folder.display().to_string()));
        assert!(folder.is_dir());
        assert!(rig.host.calls().iter().any(|call| matches!(
            call,
            crate::testing::HostCall::RevealPath(path) if path == &folder.display().to_string()
        )));
    }

    #[tokio::test]
    async fn an_agent_file_can_be_turned_off_and_on_from_settings() {
        let rig = TestRig::new();
        let folder = rig.paths.data_dir().join("agents");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("reviewer.md"),
            "---\ndescription: Reviews\nread_only: true\n---\nFind bugs.",
        )
        .unwrap();
        let listed = request(&rig, MessageType::GET_NATIVE_AGENTS, json!({})).await;
        let payload = listed
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .as_ref()
            .unwrap();
        assert_eq!(payload["agents"][0]["name"], json!("reviewer"));
        assert_eq!(payload["agents"][0]["enabled"], json!(true));
        assert_eq!(payload["agents"][0]["readOnly"], json!(true));
        let off = request(
            &rig,
            MessageType::SET_NATIVE_AGENT_ENABLED,
            json!({"name": "reviewer", "enabled": false}),
        )
        .await;
        let payload = off
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .as_ref()
            .unwrap();
        assert_eq!(payload["agents"][0]["enabled"], json!(false));
        assert!(rig.paths.data_dir().join("native-agents.json").is_file());
    }

    #[tokio::test]
    async fn a_skill_can_be_turned_off_and_on_from_settings() {
        let rig = TestRig::new();
        let folder = rig.paths.data_dir().join("skills").join("release");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            "---\nname: release\ndescription: Tag a release\n---\nbody",
        )
        .unwrap();
        let listed = request(&rig, MessageType::GET_NATIVE_SKILLS, json!({})).await;
        let payload = listed
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        // The user's folder is listed among the app's own skills, by name.
        let release = |list: &Value| {
            list["skills"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["name"] == "release")
                .cloned()
                .unwrap()
        };
        assert!(payload["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["bundled"] == json!(true)));
        assert_eq!(release(&payload)["bundled"], json!(false));
        assert_eq!(release(&payload)["enabled"], json!(true));
        let saved = request(
            &rig,
            MessageType::SET_NATIVE_SKILL_ENABLED,
            json!({"name":"release","enabled":false}),
        )
        .await;
        let payload = saved
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .clone()
            .unwrap();
        assert_eq!(release(&payload)["enabled"], json!(false));
        let offered = rig.services.native.skills.for_prompt().0;
        // Only the user's skill went: the app's own are still offered.
        assert!(offered.iter().all(|row| row["name"] != "release"));
        assert!(offered
            .iter()
            .any(|row| row["name"] == "develop-with-subagents"));
        // A name that is not installed is refused and changes nothing. The handler's `answer`
        // sends an ERROR envelope for a refusal (the webview's Bridge rejects the request with
        // that text), not an ACK with a status; the row shows it and the switch stays where it was.
        let refused = request(
            &rig,
            MessageType::SET_NATIVE_SKILL_ENABLED,
            json!({"name":"missing","enabled":true}),
        )
        .await;
        let error = refused
            .iter()
            .find(|e| e.kind == "ERROR")
            .expect("a refused toggle answers with an ERROR envelope");
        assert_eq!(
            error.payload.as_ref().unwrap()["error"],
            json!("Unknown skill")
        );
        // Nothing changed: the real skill is still off.
        assert_eq!(
            release(&rig.services.native.skills.list())["enabled"],
            json!(false)
        );
    }

    #[tokio::test]
    async fn a_file_key_moves_into_the_store_only_after_it_reads_back() {
        let rig = TestRig::new();
        let path = rig.paths.data_dir().join("native-provider.json");
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            &path,
            json!({"schemaVersion":2,"activeProfileId":"default","profiles":[{"id":"default","name":"Default","protocol":"openai_chat_completions","endpoint":"https://gateway.example/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"file-secret"}]})
                .to_string(),
        )
        .unwrap();
        let answers = request(&rig, MessageType::MOVE_NATIVE_CREDENTIAL, json!({})).await;
        let ack = answers.iter().find(|e| e.kind == "ACK").unwrap();
        // The answer is the provider's public view, so the move is read from where the key now is.
        let moved = ack.payload.as_ref().unwrap();
        assert_eq!(
            moved["credentialLocation"], "windows_credential_manager",
            "{ack:?}"
        );
        assert_eq!(moved["hasApiKey"], json!(true), "{ack:?}");
        assert_eq!(
            rig.host
                .credentials()
                .stored("ai-bridge/native-provider/default"),
            Some("file-secret".to_owned())
        );
        let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(stored["profiles"][0].get("apiKey").is_none());
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("file-secret"));

        // A store that refuses leaves the file exactly as it was.
        std::fs::write(
            &path,
            json!({"schemaVersion":2,"activeProfileId":"default","profiles":[{"id":"default","name":"Default","protocol":"openai_chat_completions","endpoint":"https://gateway.example/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"second-secret"}]})
                .to_string(),
        )
        .unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        rig.host.credentials().fail("the store is closed");
        let answers = request(&rig, MessageType::MOVE_NATIVE_CREDENTIAL, json!({})).await;
        // A refusal is an ERROR envelope, not an ACK with a status field.
        let error = answers.iter().find(|e| e.kind == "ERROR").unwrap();
        assert!(error.payload.as_ref().unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("store"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    fn ack(answers: &[Envelope]) -> Value {
        answers
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap_or_else(|| panic!("no ACK in {answers:?}"))
            .payload
            .clone()
            .unwrap()
    }

    fn refusal(answers: &[Envelope]) -> String {
        answers
            .iter()
            .find(|e| e.kind == "ERROR")
            .unwrap_or_else(|| panic!("no ERROR in {answers:?}"))
            .payload
            .as_ref()
            .unwrap()["error"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[tokio::test]
    async fn tool_approval_modes_are_read_set_and_refused_by_the_message_handlers() {
        let rig = TestRig::new();
        let empty = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        assert_eq!(empty["modes"], json!({}));
        assert_eq!(empty["grants"], json!([]));
        assert!(empty.get("notice").is_none());

        let set = |group: &'static str, mode: &'static str| {
            request(
                &rig,
                MessageType::UPDATE_NATIVE_TOOL_APPROVAL_MODE,
                json!({"group":group,"mode":mode}),
            )
        };
        assert_eq!(ack(&set("mcp", "always").await)["status"], "ok");
        assert_eq!(ack(&set("git", "ask").await)["status"], "ok");
        let read = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        assert_eq!(read["modes"], json!({"mcp":"always","git":"ask"}));
        // default removes the key.
        assert_eq!(ack(&set("git", "default").await)["status"], "ok");
        let read = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        assert_eq!(read["modes"], json!({"mcp":"always"}));

        // An unknown group or mode, and a mode the group does not offer, are errors.
        assert!(refusal(&set("nope", "ask").await).contains("group"));
        assert!(refusal(&set("mcp", "nope").await).contains("mode"));
        assert!(refusal(&set("commands", "always").await).contains("every chat"));
        let missing = request(
            &rig,
            MessageType::UPDATE_NATIVE_TOOL_APPROVAL_MODE,
            json!({"group":"mcp"}),
        )
        .await;
        assert!(refusal(&missing).contains("mode is required"));
    }

    #[tokio::test]
    async fn a_saved_tool_grant_is_listed_and_deleted_by_its_exact_id() {
        let rig = TestRig::new();
        let grant = |key: &str| json!({"id":uuid::Uuid::new_v4().to_string(),"group":"webFetch","key":key,"label":key,"createdAt":"2026-11-06T10:00:00Z"});
        let path = rig.paths.data_dir().join("native-permission-rules.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            json!({"version":1,"rules":[],"grants":[grant("a.com"),grant("b.com")]}).to_string(),
        )
        .unwrap();
        let read = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        let grants = read["grants"].as_array().unwrap().clone();
        assert_eq!(grants.len(), 2);
        assert_eq!(grants[0]["group"], "webFetch");
        assert_eq!(grants[0]["label"], "a.com");
        let gone = ack(&request(
            &rig,
            MessageType::DELETE_NATIVE_TOOL_GRANT,
            json!({"id":grants[0]["id"]}),
        )
        .await);
        assert_eq!(gone["status"], "ok");
        let read = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        assert_eq!(read["grants"].as_array().unwrap().len(), 1);
        assert_eq!(read["grants"][0]["key"], "b.com");
        let missing = request(&rig, MessageType::DELETE_NATIVE_TOOL_GRANT, json!({})).await;
        assert!(refusal(&missing).contains("id is required"));
    }

    #[tokio::test]
    async fn a_broken_approvals_file_reads_as_empty_with_a_notice_and_is_not_rewritten() {
        let rig = TestRig::new();
        let path = rig.paths.data_dir().join("native-permission-rules.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let broken = r#"{"version":1,"rules":[],"tools":{"commands":"always"}}"#;
        std::fs::write(&path, broken).unwrap();
        let read = ack(&request(&rig, MessageType::GET_NATIVE_TOOL_APPROVALS, json!({})).await);
        assert_eq!(read["modes"], json!({}));
        assert_eq!(read["grants"], json!([]));
        assert!(read["notice"].as_str().unwrap().contains("unusable"));
        let set = request(
            &rig,
            MessageType::UPDATE_NATIVE_TOOL_APPROVAL_MODE,
            json!({"group":"mcp","mode":"ask"}),
        )
        .await;
        assert!(
            refusal(&set).contains("refusing to overwrite") || refusal(&set).contains("unusable")
        );
        let delete = request(
            &rig,
            MessageType::DELETE_NATIVE_TOOL_GRANT,
            json!({"id":"anything"}),
        )
        .await;
        assert!(!refusal(&delete).is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }

    #[tokio::test]
    async fn a_chats_remembered_approvals_are_read_and_forgotten_by_session() {
        let rig = TestRig::new();
        let empty = ack(&request(
            &rig,
            MessageType::GET_NATIVE_CHAT_GRANTS,
            json!({"sessionId":"chat-1"}),
        )
        .await);
        assert_eq!(empty["edits"], json!(false));
        assert_eq!(empty["commands"], json!(0));
        assert_eq!(empty["webHosts"], json!([]));
        assert_eq!(empty["rules"], json!([]));
        let missing = request(&rig, MessageType::GET_NATIVE_CHAT_GRANTS, json!({})).await;
        assert!(refusal(&missing).contains("sessionId"));
        let cleared = ack(&request(
            &rig,
            MessageType::CLEAR_NATIVE_CHAT_GRANTS,
            json!({"sessionId":"chat-1"}),
        )
        .await);
        assert_eq!(cleared["status"], "ok");
        let missing = request(&rig, MessageType::CLEAR_NATIVE_CHAT_GRANTS, json!({})).await;
        assert!(refusal(&missing).contains("sessionId"));
    }

    #[tokio::test]
    async fn a_message_to_a_task_names_the_exact_child_and_comes_from_a_window_that_shows_it() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("steer-handler");
        let scope = |extra: Value| {
            let mut payload =
                json!({"workingDir":cwd,"rootSessionId":"root","rootRunId":"run","taskId":"task"});
            payload
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            payload
        };
        for kind in [
            MessageType::STEER_NATIVE_TASK,
            MessageType::CANCEL_NATIVE_TASK_STEER,
        ] {
            let missing = request(&rig, kind, scope(json!({"content":"hi","messageId":"m"}))).await;
            assert!(refusal(&missing).contains("childSessionId"), "{kind}");
            let unsubscribed = request(
                &rig,
                kind,
                scope(json!({"childSessionId":"child","content":"hi","messageId":"m"})),
            )
            .await;
            assert!(
                refusal(&unsubscribed).contains("Subscribe to the exact"),
                "{kind}"
            );
        }
        rig.services.sessions.subscribe("main", "child", Some(&cwd));
        let empty = request(
            &rig,
            MessageType::STEER_NATIVE_TASK,
            scope(json!({"childSessionId":"child"})),
        )
        .await;
        assert!(refusal(&empty).contains("content"));
        let nameless = request(
            &rig,
            MessageType::CANCEL_NATIVE_TASK_STEER,
            scope(json!({"childSessionId":"child"})),
        )
        .await;
        assert!(refusal(&nameless).contains("messageId"));
        // No task of that name is running, so there is nothing to write to.
        let gone = request(
            &rig,
            MessageType::STEER_NATIVE_TASK,
            scope(json!({"childSessionId":"child","content":"hi"})),
        )
        .await;
        assert_eq!(refusal(&gone), "This task is no longer running.");
    }

    fn acked(answers: &[Envelope]) -> Value {
        let answer = answers
            .iter()
            .find(|e| e.kind == "ACK")
            .unwrap_or_else(|| panic!("no ACK in {answers:?}"));
        answer.payload.clone().unwrap()
    }

    fn pushed(rig: &TestRig, kind: MessageType) -> Vec<Value> {
        rig.sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == kind.as_str())
            .map(|e| e.payload.unwrap_or(Value::Null))
            .collect()
    }

    /// The editors' messages are routed; every write tells each window and paired device, and a
    /// refusal or a cancelled dialog tells nobody.
    #[tokio::test]
    async fn the_agent_and_skill_editors_write_through_the_router_and_push_each_change() {
        use crate::host::PickMode;
        use crate::testing::HostCall;
        let rig = TestRig::new();
        let router = rig.router();
        for kind in [
            MessageType::GET_NATIVE_AGENT,
            MessageType::CREATE_NATIVE_AGENT,
            MessageType::UPDATE_NATIVE_AGENT,
            MessageType::DELETE_NATIVE_AGENT,
            MessageType::IMPORT_NATIVE_AGENT,
            MessageType::GET_NATIVE_TOOLS,
            MessageType::GET_NATIVE_SKILL,
            MessageType::CREATE_NATIVE_SKILL,
            MessageType::UPDATE_NATIVE_SKILL,
            MessageType::DELETE_NATIVE_SKILL,
            MessageType::IMPORT_NATIVE_SKILL,
            MessageType::GET_NATIVE_SKILL_FILE,
            MessageType::UPDATE_NATIVE_SKILL_FILE,
            MessageType::DELETE_NATIVE_SKILL_FILE,
            MessageType::ADD_NATIVE_SKILL_FILES,
        ] {
            assert!(router.is_registered(kind), "{kind}");
        }
        for push in [
            MessageType::NATIVE_AGENTS_UPDATED,
            MessageType::NATIVE_SKILLS_UPDATED,
            MessageType::NATIVE_TEAM_TEMPLATES_UPDATED,
        ] {
            assert!(!router.is_registered(push), "{push} is only pushed");
        }

        // An agent: a refusal pushes nothing, a create does.
        let refused = request(
            &rig,
            MessageType::CREATE_NATIVE_AGENT,
            json!({"name":"postgis","description":"","instructions":"Index it."}),
        )
        .await;
        assert!(refusal(&refused).starts_with("[field description] "));
        assert!(pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED).is_empty());
        let created = acked(
            &request(
                &rig,
                MessageType::CREATE_NATIVE_AGENT,
                json!({"name":"postgis","description":"Writes SQL","instructions":"Index it.","color":"blue","icon":"database"}),
            )
            .await,
        );
        assert_eq!(created["agent"]["color"], "blue");
        assert_eq!(
            pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED),
            [json!({"name":"postgis"})]
        );
        let detail = acked(
            &request(
                &rig,
                MessageType::GET_NATIVE_AGENT,
                json!({"name":"postgis"}),
            )
            .await,
        );
        assert_eq!(detail["sha256"], created["agent"]["sha256"]);

        // A team that names it, then a rename that renames it there: both lists are pushed.
        let team = acked(
            &request(
                &rig,
                MessageType::CREATE_NATIVE_TEAM_TEMPLATE,
                json!({"name":"GIS","agents":["postgis"],"color":"green","icon":"globe"}),
            )
            .await,
        );
        assert_eq!(team["template"]["icon"], "globe");
        assert_eq!(
            pushed(&rig, MessageType::NATIVE_TEAM_TEMPLATES_UPDATED).len(),
            1
        );
        let renamed = acked(
            &request(
                &rig,
                MessageType::UPDATE_NATIVE_AGENT,
                json!({"name":"postgis","newName":"spatial-sql","baseDigest":detail["sha256"],"description":"Writes SQL","instructions":"Index it."}),
            )
            .await,
        );
        assert_eq!(
            renamed["renamed"],
            json!({"from":"postgis","to":"spatial-sql"})
        );
        assert_eq!(renamed["teams"][0]["name"], "GIS");
        assert_eq!(pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED).len(), 2);
        assert_eq!(
            pushed(&rig, MessageType::NATIVE_TEAM_TEMPLATES_UPDATED).len(),
            2
        );
        let stale = request(
            &rig,
            MessageType::UPDATE_NATIVE_AGENT,
            json!({"name":"spatial-sql","baseDigest":detail["sha256"],"description":"d","instructions":"x"}),
        )
        .await;
        assert!(refusal(&stale).contains("changed outside the app"));
        acked(
            &request(
                &rig,
                MessageType::SET_NATIVE_AGENT_ENABLED,
                json!({"name":"spatial-sql","enabled":false}),
            )
            .await,
        );
        assert_eq!(pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED).len(), 3);

        // Import through the Host's file dialog: cancelled, then picked.
        rig.host.set_picked(vec![]);
        let cancelled = acked(&request(&rig, MessageType::IMPORT_NATIVE_AGENT, json!({})).await);
        assert_eq!(cancelled["status"], "cancelled");
        assert!(rig
            .host
            .calls()
            .contains(&HostCall::PickFiles(PickMode::Files, false)));
        let downloads = tempfile::tempdir().unwrap();
        let file = downloads.path().join("reviewer.md");
        std::fs::write(&file, "---\ndescription: Reviews\n---\nReview it.\n").unwrap();
        rig.host.set_picked(vec![file.display().to_string()]);
        let imported = acked(&request(&rig, MessageType::IMPORT_NATIVE_AGENT, json!({})).await);
        assert_eq!(imported["status"], "ok");
        assert_eq!(imported["agent"]["name"], "reviewer");
        assert_eq!(pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED).len(), 4);
        let deleted = acked(
            &request(
                &rig,
                MessageType::DELETE_NATIVE_AGENT,
                json!({"name":"spatial-sql"}),
            )
            .await,
        );
        assert_eq!(deleted["teams"][0]["name"], "GIS");
        assert_eq!(pushed(&rig, MessageType::NATIVE_AGENTS_UPDATED).len(), 5);
        let tools = acked(&request(&rig, MessageType::GET_NATIVE_TOOLS, json!({})).await);
        assert!(tools["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "read_file"));

        // A skill and its files.
        let skill = acked(
            &request(
                &rig,
                MessageType::CREATE_NATIVE_SKILL,
                json!({"name":"tidy","description":"Tidies","instructions":"Tidy it."}),
            )
            .await,
        );
        assert_eq!(skill["skill"]["source"], "user");
        let file = acked(
            &request(
                &rig,
                MessageType::UPDATE_NATIVE_SKILL_FILE,
                json!({"name":"tidy","path":"references/api.md","content":"API"}),
            )
            .await,
        );
        assert_eq!(file["file"]["path"], "references/api.md");
        let read = acked(
            &request(
                &rig,
                MessageType::GET_NATIVE_SKILL_FILE,
                json!({"name":"tidy","path":"references/api.md"}),
            )
            .await,
        );
        assert_eq!(read["content"], "API");
        let outside = request(
            &rig,
            MessageType::UPDATE_NATIVE_SKILL_FILE,
            json!({"name":"tidy","path":"../escape.md","content":"x"}),
        )
        .await;
        assert!(refusal(&outside).starts_with("[field path] "));
        // A folder outside the bundle is refused before the dialog opens.
        let calls = rig.host.calls().len();
        let refused = request(
            &rig,
            MessageType::ADD_NATIVE_SKILL_FILES,
            json!({"name":"tidy","folder":"elsewhere"}),
        )
        .await;
        assert!(refusal(&refused).starts_with("[field path] "));
        assert_eq!(rig.host.calls().len(), calls);
        let notes = downloads.path().join("notes.md");
        std::fs::write(&notes, "notes").unwrap();
        rig.host.set_picked(vec![notes.display().to_string()]);
        let added = acked(
            &request(
                &rig,
                MessageType::ADD_NATIVE_SKILL_FILES,
                json!({"name":"tidy","folder":"references"}),
            )
            .await,
        );
        assert_eq!(added["added"], json!(["references/notes.md"]));
        assert!(rig
            .host
            .calls()
            .contains(&HostCall::PickFiles(PickMode::Files, true)));
        acked(
            &request(
                &rig,
                MessageType::DELETE_NATIVE_SKILL_FILE,
                json!({"name":"tidy","path":"references/notes.md"}),
            )
            .await,
        );
        let base =
            acked(&request(&rig, MessageType::GET_NATIVE_SKILL, json!({"name":"tidy"})).await)
                ["sha256"]
                .clone();
        let renamed = acked(
            &request(
                &rig,
                MessageType::UPDATE_NATIVE_SKILL,
                json!({"name":"tidy","newName":"neat","baseDigest":base,"description":"Tidies","instructions":"Tidy it."}),
            )
            .await,
        );
        assert_eq!(renamed["renamed"], json!({"from":"tidy","to":"neat"}));
        let folder = downloads.path().join("release");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            "---\nname: release\ndescription: Releases\n---\nShip it.\n",
        )
        .unwrap();
        rig.host.set_picked(vec![folder.display().to_string()]);
        let imported = acked(&request(&rig, MessageType::IMPORT_NATIVE_SKILL, json!({})).await);
        assert_eq!(imported["skill"]["name"], "release");
        assert!(rig
            .host
            .calls()
            .contains(&HostCall::PickFiles(PickMode::Folders, false)));
        acked(
            &request(
                &rig,
                MessageType::DELETE_NATIVE_SKILL,
                json!({"name":"neat"}),
            )
            .await,
        );
        // Create, file, add, delete file, rename, import and delete: seven writes, seven pushes.
        assert_eq!(pushed(&rig, MessageType::NATIVE_SKILLS_UPDATED).len(), 7);
    }
}
