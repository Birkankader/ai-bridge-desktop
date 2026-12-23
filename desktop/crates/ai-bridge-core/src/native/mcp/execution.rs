//! Single-call authority is never inferred from launch grants or server annotations.
use super::super::{
    early_steps::{EarlySteps, MAX_STEPS},
    provider, store,
    tools::ToolContext,
    NativeRuntime, Pending, Run,
};
use super::{lock, response, TurnClients};
const UNKNOWN_OUTCOME: &str = "has an unknown outcome.";
/// The error of a call whose outcome is on record as unknown, as opposed to one that could not be
/// recorded at all.
pub(in crate::native) fn unknown_outcome(error: &str) -> bool {
    error.starts_with("MCP server ") && error.contains(UNKNOWN_OUTCOME)
}
use super::results::Origin;
use serde_json::{json, Value};
use std::{
    future::Future,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};

/// How long one call may run with no word from the server. A slow tool is not a broken one, and a
/// call that runs out ends in an unknown outcome, so this is generous.
const CALL_QUIET_LIMIT: Duration = Duration::from_secs(600);
/// A server that keeps reporting progress may go on past the quiet limit, up to this. The protocol
/// asks clients for a maximum, because a server could otherwise hold a call for ever.
const CALL_TOTAL_LIMIT: Duration = Duration::from_secs(4 * 60 * 60);
/// The answer to a call whose own server changed during the turn: the turn goes on without it.
const STALE_SERVER: &str = "This MCP server changed during the turn (edited, turned off, removed or its program updated); nothing was sent. It is available again from the next turn.";

/// The notice of a permission file that could not be read, shown once per run.
fn notice_once(
    run: &Run,
    policy: &crate::native::tool_approvals::Policy,
    emit: &impl Fn(Value) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(notice) = &policy.notice {
        if !run.rule_notice.swap(true, Ordering::SeqCst) {
            emit(json!({"type":"permission_rule_notice","message":notice}))?;
        }
    }
    Ok(())
}

/// The preview the card is emitted with: the action's own preview plus what the card reads of the
/// user's tool approval settings. The preview the journal keeps as the action's identity is not
/// changed.
fn card_preview(
    preview: &Value,
    policy: &crate::native::tool_approvals::Policy,
    may_allow_every_chat: bool,
) -> Value {
    let mut card = preview.clone();
    if let Some(mode) = policy.card_mode() {
        card["approvalMode"] = json!(mode);
    }
    if may_allow_every_chat {
        card["mayAllowEveryChat"] = json!(true);
    }
    card
}

/// Keep the approved identity for every chat. A save that fails is a notice, never a failed call.
async fn save_every_chat(
    runtime: &NativeRuntime,
    saved: Option<&crate::native::tool_approvals::SavedGrant>,
    emit: &impl Fn(Value) -> Result<(), String>,
) -> Result<(), String> {
    let Some(saved) = saved else {
        return Ok(());
    };
    if let Err(error) = runtime
        .rules
        .save_grant(saved.group, &saved.key, &saved.label)
        .await
    {
        emit(json!({"type":"permission_rule_notice","message":error}))?;
    }
    Ok(())
}

/// `None` when `call` ran out of time. Each counted progress notification buys one more quiet window.
async fn within_call_limit<F: Future>(
    progress: &AtomicU64,
    quiet: Duration,
    total: Duration,
    call: F,
) -> Option<F::Output> {
    tokio::pin!(call);
    let end = tokio::time::Instant::now() + total;
    let mut seen = progress.load(Ordering::SeqCst);
    let mut wake = tokio::time::Instant::now() + quiet;
    loop {
        tokio::select! {
            output = &mut call => return Some(output),
            _ = tokio::time::sleep_until(wake.min(end)) => {
                let now = progress.load(Ordering::SeqCst);
                if now == seen || tokio::time::Instant::now() >= end {
                    return None;
                }
                seen = now;
                wake = tokio::time::Instant::now() + quiet;
            }
        }
    }
}

/// HTTP statuses that mean the server turned the request away without running it.
fn refused(code: Option<i64>) -> Option<i64> {
    code.filter(|code| matches!(code, 401 | 403 | 404 | 429))
}

#[derive(Clone, Copy)]
enum McpRequest<'a> {
    Tool { name: &'a str, arguments: &'a Value },
    Resource { uri: &'a str },
}

/// What became of one call a script made: its result record, and the value the script gets.
#[derive(Default)]
pub(super) struct ScriptStep {
    pub event: Mutex<Value>,
    pub value: Mutex<Value>,
}

enum Dispatched {
    Answered(Value),
    /// Stopped before the request was even attempted.
    NotStarted,
    /// The server did not run it, and the message says why. The turn goes on.
    NotRun(String),
    /// It may have run. The message says what happened.
    Lost(String),
}

impl NativeRuntime {
    /// Sends one approved request. A request that could not leave this process gets one reconnect
    /// and one more try, because nothing was sent; anything that may have reached the server is
    /// never sent twice.
    #[allow(clippy::too_many_arguments)]
    async fn dispatch(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        roots: &[PathBuf],
        server: &str,
        request: McpRequest<'_>,
        what: &str,
        lost: &str,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<Dispatched, String> {
        let mcp = &self.mcp;
        let mut reconnected = false;
        loop {
            let c = clients
                .connections
                .get_mut(server)
                .ok_or("MCP client is no longer connected")?;
            let s = c.server.clone();
            let resolved = c.resolved.clone();
            let progress = c.client.progress();
            let changed = async {
                loop {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    if mcp.check(&s, &resolved, roots).is_err() {
                        break;
                    }
                }
            };
            let dispatched_before = c.client.request_generation();
            let call = async {
                match request {
                    McpRequest::Tool { name, arguments } => {
                        c.client.call_tool(name, arguments).await
                    }
                    McpRequest::Resource { uri } => c.client.read_resource(uri).await,
                }
            };
            // Once the request has been polled, any failure below is conservatively unknown unless
            // it says otherwise. There is no replay.
            let answer = tokio::select! {
                biased;
                _ = provider::cancelled(&run.cancel) => Err(format!("MCP {what} cancelled after dispatch may have external effects")),
                _ = changed => Err("MCP configuration changed during dispatch; external effects may have occurred".to_owned()),
                answer = within_call_limit(&progress, CALL_QUIET_LIMIT, CALL_TOTAL_LIMIT, call) => Ok(answer),
            };
            let answer = match answer {
                Err(stopped) => {
                    return Ok(if c.client.request_generation() == dispatched_before {
                        Dispatched::NotStarted
                    } else {
                        Dispatched::Lost(stopped)
                    });
                }
                Ok(answer) => answer,
            };
            let failure = match answer {
                Some(Ok(raw)) => return Ok(Dispatched::Answered(raw)),
                None => return Ok(Dispatched::Lost(lost.to_owned())),
                Some(Err(failure)) => failure,
            };
            if failure.not_sent {
                if reconnected {
                    return Ok(Dispatched::NotRun(format!(
                        "The MCP server could not be reached, so this {what} was not sent."
                    )));
                }
                reconnected = true;
                match mcp
                    .reconnect(clients, server, roots, &run.cancel, emit)
                    .await
                {
                    Ok(()) => continue,
                    Err(error) => {
                        return Ok(Dispatched::NotRun(format!(
                            "The MCP server could not be reached and reconnecting failed, so this {what} was not sent. {error}"
                        )));
                    }
                }
            }
            if let Some(status) = refused(failure.code) {
                // A token that expired or a session the server forgot: the next call starts over.
                c.dead = matches!(status, 401 | 404);
                return Ok(Dispatched::NotRun(format!(
                    "The MCP server refused this {what} without running it (HTTP {status}). You may try again."
                )));
            }
            return Ok(Dispatched::Lost(lost.to_owned()));
        }
    }

    pub(in crate::native) async fn mcp_call(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        context: &ToolContext,
        name: &str,
        args: &Value,
    ) -> Result<(), String> {
        self.mcp_step(clients, run, journal, context, name, args, None, None)
            .await
    }

    /// Runs the steps of a computer-use call while the model still writes the rest of it
    /// (`native::early_steps`), one after another, until `ended` says the reply is over. A step that
    /// is under way then is waited for; one that has not begun is left to the call itself, and so is
    /// everything from the first thing that speaks against going on: the call then says what it is.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::native) async fn early_steps(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        roots: &[PathBuf],
        tool: Option<&str>,
        mut steps: tokio::sync::mpsc::UnboundedReceiver<Value>,
        ended: &tokio::sync::Notify,
    ) -> Result<EarlySteps, String> {
        let Some(tool) = tool else {
            return Ok(EarlySteps::default());
        };
        let emit = |event| self.emit(journal, &run.id, event, None);
        let mut early = EarlySteps::new(tool);
        let mut lease = None;
        let ended = ended.notified();
        tokio::pin!(ended);
        loop {
            let step = tokio::select! {
                biased;
                _ = &mut ended => break,
                step = steps.recv() => match step {
                    Some(step) => step,
                    None => break,
                },
            };
            // The folders as they were before the turn, and nothing else changing them, as for the
            // call itself.
            if lease.is_none() {
                if run.opening.taken(&run.cancel).await.is_err() {
                    break;
                }
                lease = tokio::select! {
                    biased;
                    _ = &mut ended => None,
                    lease = self.effects.acquire(roots, &[], &run.cancel) => lease.ok(),
                };
                if lease.is_none() {
                    break;
                }
            }
            let Some(route) = clients.snapshot.routes.get(tool).cloned() else {
                break;
            };
            let mut arguments = json!({"steps":[step],"then":"nothing"});
            let refused = early.steps.len() >= MAX_STEPS
                || !route.validator.is_valid(&arguments)
                || run.cancel.load(Ordering::SeqCst)
                || run.gives_way()
                || !self.steps_need_no_card(run)
                || crate::native::stale_approval(false, roots).is_some()
                || self
                    .mcp
                    .valid_server(clients, &route.server.id, roots)
                    .is_err()
                || clients
                    .connections
                    .get(&route.server.id)
                    .is_none_or(|connection| connection.generation != route.client_id)
                || self
                    .mcp
                    .ensure_connected(
                        clients,
                        &route.server.id,
                        roots,
                        &run.cancel,
                        &mut |event| emit(event),
                    )
                    .await
                    .is_err();
            // The reply may have ended meanwhile, and then the step is the call's own.
            let over = tokio::select! {
                biased;
                _ = &mut ended => true,
                _ = std::future::ready(()) => false,
            };
            if refused || over {
                break;
            }
            let number = early.steps.len() + 1;
            if number > 1 {
                arguments["ran"] = json!(number - 1);
            }
            let record = |phase: &str| json!({"type":"early_step","phase":phase,"toolCallId":early.id,"name":tool,"number":number,"step":step});
            let mut not_run = record("not_run");
            let mut finished = record("finished");
            let mut lost = record("lost");
            emit(record("started"))?;
            if !crate::native::journal_saved(run, journal).await {
                not_run["reason"] =
                    json!("The turn was stopped while the journal waited for the disk.");
                emit(not_run)?;
                break;
            }
            let sent = std::time::Instant::now();
            let dispatched = self
                .dispatch(
                    clients,
                    run,
                    roots,
                    &route.server.id,
                    McpRequest::Tool {
                        name: &route.original,
                        arguments: &arguments,
                    },
                    "call",
                    "its answer was lost, malformed, oversized or timed out",
                    &mut |event| emit(event),
                )
                .await?;
            match dispatched {
                Dispatched::Answered(raw) => {
                    early.steps.push(step);
                    finished["text"] = json!(early.answered(&raw));
                    finished["roundTripMs"] = json!(sent.elapsed().as_millis());
                    finished["raw"] = raw;
                    emit(finished)?;
                    if early.failed {
                        break;
                    }
                }
                Dispatched::NotStarted => {
                    not_run["reason"] = json!("The turn was stopped before it was sent.");
                    emit(not_run)?;
                    break;
                }
                Dispatched::NotRun(message) => {
                    not_run["reason"] = json!(message);
                    emit(not_run)?;
                    break;
                }
                Dispatched::Lost(reason) => {
                    lost["reason"] = json!(reason);
                    emit(lost)?;
                    early.steps.push(step);
                    early.lost = Some(reason);
                    if let Some(connection) = clients.connections.get_mut(&route.server.id) {
                        connection.unsettled = true;
                        connection.client.cancel_request().await;
                    }
                    break;
                }
            }
        }
        Ok(early)
    }

    /// The finished call whose first steps ran early: only what is left of it is sent, and its
    /// result tells of all of it.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::native) async fn mcp_call_after(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        context: &ToolContext,
        name: &str,
        args: &Value,
        early: &EarlySteps,
    ) -> Result<(), String> {
        let early = Some(early).filter(|early| early.any());
        self.mcp_step(clients, run, journal, context, name, args, None, early)
            .await
    }

    /// One MCP tool call. With a `step` it is one of a script's: its approval, intent and response
    /// records are the script's tool call's, and the assistant message has no call of its own for
    /// its result, which is therefore recorded as `mcp_script_call` and not as a `tool_result`.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn mcp_step(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        context: &ToolContext,
        name: &str,
        args: &Value,
        step: Option<&ScriptStep>,
        early: Option<&EarlySteps>,
    ) -> Result<(), String> {
        let started = std::time::Instant::now();
        let route = clients
            .snapshot
            .routes
            .get(name)
            .ok_or("MCP tool is absent from this request's snapshot")?
            .clone();
        let emit = |e| self.emit(journal, &run.id, e, None);
        let id = &context.tool_call_id;
        let mut metadata = json!({"serverId":route.server.id,"serverName":route.server.name,"originalToolName":route.original,"configRevision":route.server.revision,"catalogueRevision":route.catalogue});
        if let Some(early) = early {
            metadata["earlySteps"] = json!(early.steps.len());
        }
        let metadata = metadata;
        let finish = |mut event: Value| {
            if let Some(step) = step {
                *lock(&step.event) = event.clone();
                event["type"] = json!("mcp_script_call");
            }
            emit(event)
        };
        let rejected = |message: &str| {
            // Its first steps ran while it was being written, so "not started" would not be true.
            if let Some(early) = early {
                return finish(
                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":early.only(&format!("The rest of this call did not run: {message}")),"isError":true,"outcome":"error","mcp":metadata}),
                );
            }
            finish(
                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":message},"isError":true,"outcome":"not_started","mcp":metadata}),
            )
        };
        if context.plan_mode || run.cancel.load(Ordering::SeqCst) {
            rejected("MCP execution is unavailable in plan mode or after cancellation")?;
            return if run.cancel.load(Ordering::SeqCst) {
                Err("MCP execution refused".into())
            } else {
                Ok(())
            };
        }
        if !args.is_object() || !route.validator.is_valid(args) {
            rejected("Arguments do not satisfy the discovered inputSchema")?;
            return Ok(());
        }
        // Only this call's server is checked: another one changing costs neither the call nor the turn.
        if self
            .mcp
            .valid_server(clients, &route.server.id, &context.roots)
            .is_err()
        {
            rejected(STALE_SERVER)?;
            return Ok(());
        }
        // Nothing was sent: the model hears it and can go on, or call again with the current list.
        let Some(connection) = clients.connections.get(&route.server.id) else {
            rejected("This MCP server is no longer connected; nothing was sent.")?;
            return Ok(());
        };
        if route.client_id != connection.generation {
            rejected("This MCP server's connection changed since the tool list was made; nothing was sent. Call it again.")?;
            return Ok(());
        }
        let (transport, endpoint, cwd) = match &route.server.config {
            super::config::Config::Stdio {
                command, args, cwd, ..
            } => (
                "stdio",
                json!(format!("{} {}", command, json!(args))),
                Some(cwd.clone()),
            ),
            super::config::Config::Http { url, .. } => ("http", json!(url), None),
            super::config::Config::Sse { url, .. } => ("sse", json!(url), None),
        };
        let mut preview = json!({"tool":"mcp","proposalId":uuid::Uuid::new_v4().to_string(),"sessionId":context.session_id,"runId":context.run_id,"toolCallId":id,"serverId":route.server.id,"serverName":route.server.name,"configRevision":route.server.revision,"transport":transport,"endpointOrCommand":endpoint,"cwd":cwd,"originalToolName":route.original,"modelToolName":name,"arguments":args,"inputSchema":route.schema,"inputSchemaSha256":route.schema_hash,"catalogueRevision":route.catalogue,"protocolVersion":connection.client.protocol_version,"sideEffects":"unknown","checkpointCoverage":false});
        if let Some(worktree) = run
            .child
            .as_ref()
            .and_then(|(_, child)| child.worktree.as_ref())
        {
            preview["workspace"] = json!({"kind":"worktree","worktreeId":worktree.worktree_id,"cwd":context.roots[0],"sourceCwd":worktree.source_cwd,"note":"MCP servers can address paths and services outside this worktree."});
        }
        let grant_key = format!(
            "{}:{}:{}:{}",
            route.server.id, route.server.revision, route.catalogue, route.original
        );
        let computer_use = super::computer_use::owned(&route.server);
        let handed_over = computer_use && self.mcp.computer_use_handed_over();
        // The app's own computer-use server (screenshots, clicks, typing) is the highest-impact
        // tool there is: its approval is never kept for every chat, in any mode. It keeps the
        // card, the chat grant and the hand-over setting, which are separate explicit choices.
        let saved_key = (!computer_use).then_some(grant_key.as_str());
        let tool_policy = crate::native::tool_approvals::policy(
            &self.rules,
            crate::native::tool_approvals::ToolGroup::Mcp,
            saved_key,
            run.child.is_some(),
        );
        notice_once(run, &tool_policy, &emit)?;
        let session_granted = !tool_policy.asks_every_time()
            && self.granted(
                &context.session_id,
                &super::super::GrantKind::Mcp(&grant_key),
                &context.roots,
            );
        let saved_granted = tool_policy.saved;
        let mut automatic = !context.force_card
            && (handed_over || run.bypass() || session_granted || saved_granted);
        // A console run's `--allowed-tools` names a tool as the model calls it, as hooks see it
        // (`mcp__<server>__<tool>`) or a whole server (`mcp__<server>`).
        let mut allowed_by_command_line = None;
        if !automatic && !context.force_card {
            let hook_name = route.hook_name();
            let server = format!("mcp__{}", route.server.name);
            if let Some(entry) = self.headless_policy().and_then(|policy| {
                policy.allowing(&[name, hook_name.as_str(), server.as_str()], None)
            }) {
                allowed_by_command_line = Some(entry.text.clone());
                automatic = true;
            }
        }
        let request = uuid::Uuid::new_v4().to_string();
        let mut remember_session = false;
        let mut keep_every_chat = false;
        let mut offered_grant = None;
        if automatic {
            let scope = if handed_over {
                "setting"
            } else if session_granted {
                "session"
            } else if saved_granted {
                "saved"
            } else if allowed_by_command_line.is_some() {
                "commandLine"
            } else {
                "mode"
            };
            let mut granted = json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":scope});
            if let Some(entry) = &allowed_by_command_line {
                granted["rule"] = json!(entry);
            }
            emit(granted)?;
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            offered_grant = tool_policy.offer(
                Some(crate::native::tool_approvals::ToolGroup::Mcp),
                saved_key,
                crate::native::tool_approvals::label_for("mcp", &preview),
            );
            *lock(&run.pending) = Some(Pending {
                request: request.clone(),
                call: id.clone(),
                sender: tx,
                command: None,
                secret: false,
                saved: offered_grant.clone(),
            });
            // The only reason an MCP call asks in full-access mode, so the card can say it.
            if run.bypass() {
                preview["askReason"] = json!(crate::native::policy::bypass_card_reason(
                    context.force_card,
                    false,
                    false
                ));
            }
            let card = card_preview(&preview, &tool_policy, offered_grant.is_some());
            emit(
                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":card}),
            )?;
            let decision = tokio::select! {
                _=provider::cancelled(&run.cancel)=>Err("Native MCP permission cancelled"),
                _=self.mcp.invalidated_server(clients,&route.server.id,&context.roots)=>Err(STALE_SERVER),
                approved=rx=>Ok(approved.unwrap_or_default())
            };
            lock(&run.pending).take();
            let approved = decision.as_ref().is_ok_and(|decision| decision.approved);
            remember_session = decision.as_ref().is_ok_and(|decision| {
                ((decision.session && !tool_policy.asks_every_time())
                    || tool_policy.remembers_for_chat())
                    && decision.approved
            });
            keep_every_chat = decision.as_ref().is_ok_and(|decision| {
                decision.approved && (decision.always || tool_policy.saves_on_approval())
            });
            emit(
                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved}),
            )?;
            if !approved {
                // A server that changed while its card waited costs this call only.
                let error = decision.err().unwrap_or("The user declined this MCP call");
                rejected(error)?;
                return if run.cancel.load(Ordering::SeqCst) {
                    Err("MCP permission cancelled or stale".into())
                } else {
                    Ok(())
                };
            }
        }
        if keep_every_chat {
            save_every_chat(self, offered_grant.as_ref(), &emit).await?;
        }
        if remember_session {
            self.remember(
                &context.session_id,
                &super::super::GrantKind::Mcp(&grant_key),
                &context.roots,
            );
        }
        // The prepared route, schema, arguments and client are immutable and consumed once.
        if let Some((group, child)) = &run.child {
            group.status(child, "waiting_workspace")?;
        }
        // An MCP call of a child is held like its command: its own tree alone, the rest shared.
        let (exclusive, shared) = run
            .child
            .as_ref()
            .map(|(_, child)| child.effect_scope(super::super::workspace::ChildEffect::Command))
            .unwrap_or_else(|| (context.roots.clone(), Vec::new()));
        let _lease = self
            .effects
            .acquire(&exclusive, &shared, &run.cancel)
            .await?;
        if let Some((_, child)) = &run.child {
            if !child.on_prepared_worktree(&self.worktrees, &context.roots[0])? {
                return Err("Approved child worktree changed".into());
            }
        }
        if let Some((group, child)) = &run.child {
            group.safe()?;
            group.status(child, "running")?;
        }
        if let Some(group) = lock(&run.group).clone() {
            group.safe()?;
        }
        if run.cancel.load(Ordering::SeqCst) {
            rejected("The turn was stopped before this ran.")?;
            return Err("Cancelled".into());
        }
        if let Some(stale) = crate::native::stale_approval(run.plan_mode(), &context.roots) {
            rejected(
                stale["error"]
                    .as_str()
                    .unwrap_or("This approved action did not run."),
            )?;
            return Ok(());
        }
        if self
            .mcp
            .valid_server(clients, &route.server.id, &context.roots)
            .is_err()
        {
            rejected(STALE_SERVER)?;
            return Ok(());
        }
        // Nothing has been sent yet, so a server that died since the last call can be started again.
        if let Err(error) = self
            .mcp
            .ensure_connected(
                clients,
                &route.server.id,
                &context.roots,
                &run.cancel,
                &mut |event| emit(event),
            )
            .await
        {
            rejected(&error)?;
            return if run.cancel.load(Ordering::SeqCst) {
                Err("MCP call was not started".into())
            } else {
                Ok(())
            };
        }
        emit(
            json!({"type":"tool_intent","toolCallId":id,"name":name,"arguments":args,"preview":preview}),
        )?;
        if step.is_none() {
            emit(json!({"type":"tool_started","toolCallId":id,"name":name}))?;
        }
        if !crate::native::journal_saved(run, journal).await {
            rejected("The turn was stopped while the journal waited for the disk; this call was not sent.")?;
            return Err("Cancelled".into());
        }
        let sent = std::time::Instant::now();
        let rest = early.map(|early| early.rest(args));
        let dispatched = self
            .dispatch(
                clients,
                run,
                &context.roots,
                &route.server.id,
                McpRequest::Tool {
                    name: &route.original,
                    arguments: rest.as_ref().unwrap_or(args),
                },
                "call",
                "MCP response was lost, malformed, oversized or timed out; complete capture unavailable",
                &mut |event| emit(event),
            )
            .await?;
        let mut metadata = metadata.clone();
        if computer_use {
            metadata["beforeDispatchMs"] = json!(sent.duration_since(started).as_millis());
            metadata["roundTripMs"] = json!(sent.elapsed().as_millis());
        }
        let result = match dispatched {
            Dispatched::Answered(raw) => Ok(raw),
            Dispatched::NotStarted => {
                rejected("MCP call cancelled before dispatch")?;
                return Err("MCP call was not started".into());
            }
            Dispatched::NotRun(message) => {
                rejected(&message)?;
                return if run.cancel.load(Ordering::SeqCst) {
                    Err("MCP call was not started".into())
                } else {
                    Ok(())
                };
            }
            Dispatched::Lost(error) => Err(error),
        };
        let c = clients.connections.get_mut(&route.server.id).unwrap();
        let result: Result<(), String> = match result {
            Ok(mut raw) => {
                if c.client.catalogue_changed() {
                    self.mcp.mark_stale(&route.server.id);
                }
                let images = if super::computer_use::owned(&route.server) {
                    let dir = lock(journal).dir.clone();
                    super::results::store_images(&dir, &mut raw)
                } else {
                    Ok(vec![])
                };
                let images = images.and_then(|images| {
                    emit(response(
                        &route.server,
                        Some(&route.catalogue),
                        Some(id),
                        "tools/call",
                        &raw,
                    ))
                    .map(|()| images)
                    .map_err(|_| "MCP response could not be durably recorded; external effects may have occurred".to_owned())
                });
                // The response is on record as it came; what the model reads tells of the whole call.
                if let Some(early) = early {
                    if images.is_ok() && raw.get("error").is_some() {
                        return rejected(&format!(
                            "the computer-use server answered with an error: {}",
                            raw["error"]
                        ));
                    }
                    early.join(args, &mut raw);
                }
                match images {
                    Err(error) => Err(error),
                    Ok(images) => match super::results::project_with_images(
                        context,
                        Origin {
                            server: &route.server.name,
                            item: &route.original,
                        },
                        &raw,
                        &images,
                    ) {
                        Ok((value, is_error)) => {
                            let outcome = if raw.get("error").is_some() {
                                "error"
                            } else {
                                "completed"
                            };
                            if let Some(step) = step {
                                *lock(&step.value) = super::results::script_value(&raw);
                            }
                            return finish(
                                json!({"type":"tool_result","toolCallId":id,"name":name,"content":value,"isError":is_error,"outcome":outcome,"mcp":metadata}),
                            );
                        }
                        Err(_) => {
                            Err("MCP model projection could not be saved after dispatch".to_owned())
                        }
                    },
                }
            }
            Err(e) => Err(e),
        };
        let error = result.unwrap_err();
        c.unsettled = true;
        c.client.cancel_request().await;
        let mut notice=format!("MCP server {} / {} (call {}) {UNKNOWN_OUTCOME} External systems may have changed. This call will not be replayed automatically. Inspect before acting. {}",route.server.name,route.original,id,error);
        if let Some(early) = early {
            notice.push_str(&format!(
                "\nThese steps of it had run before:\n{}",
                early.lines.join("\n")
            ));
        }
        let uncertain = emit(
            json!({"type":"mcp_uncertain","toolCallId":id,"serverId":route.server.id,"serverName":route.server.name,"originalToolName":route.original,"configRevision":route.server.revision,"message":notice}),
        );
        let _ = finish(
            json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":notice},"isError":true,"outcome":"unknown","mcp":metadata}),
        );
        uncertain?;
        Err(notice)
    }

    /// One exact `resources/read` with the same authority and unknown-outcome rules as a tool call.
    pub(in crate::native) async fn mcp_resource_call(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        context: &ToolContext,
        args: &Value,
    ) -> Result<(), String> {
        let emit = |e| self.emit(journal, &run.id, e, None);
        let id = &context.tool_call_id;
        let route = args
            .as_object()
            .filter(|object| object.len() == 2)
            .and_then(|_| args["serverId"].as_str().filter(|s| !s.is_empty()))
            .and_then(|server| {
                clients
                    .snapshot
                    .resources
                    .iter()
                    .find(|r| r.server.id == server && args["uri"].as_str() == Some(r.uri.as_str()))
                    .cloned()
            });
        let Some(route) = route else {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":"read_mcp_resource","content":{"error":"MCP resource is absent from this request's snapshot"},"isError":true,"outcome":"not_started"}),
            )?;
            return Ok(());
        };
        let metadata = json!({"serverId":route.server.id,"serverName":route.server.name,"resourceUri":route.uri,"resourceName":route.name,"configRevision":route.server.revision,"catalogueRevision":route.catalogue});
        let rejected = |message: &str| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":"read_mcp_resource","content":{"error":message},"isError":true,"outcome":"not_started","mcp":metadata}),
            )
        };
        if context.plan_mode || run.cancel.load(Ordering::SeqCst) {
            rejected("MCP resource read is unavailable in plan mode or after cancellation")?;
            return if run.cancel.load(Ordering::SeqCst) {
                Err("MCP resource read refused".into())
            } else {
                Ok(())
            };
        }
        // Only this call's server is checked: another one changing costs neither the call nor the turn.
        if self
            .mcp
            .valid_server(clients, &route.server.id, &context.roots)
            .is_err()
        {
            rejected(STALE_SERVER)?;
            return Ok(());
        }
        // Nothing was sent: the model hears it and can go on, or call again with the current list.
        let Some(connection) = clients.connections.get(&route.server.id) else {
            rejected("This MCP server is no longer connected; nothing was sent.")?;
            return Ok(());
        };
        if route.client_id != connection.generation {
            rejected("This MCP server's connection changed since the tool list was made; nothing was sent. Call it again.")?;
            return Ok(());
        }
        let (transport, endpoint, cwd) = match &route.server.config {
            super::config::Config::Stdio {
                command, args, cwd, ..
            } => (
                "stdio",
                json!(format!("{} {}", command, json!(args))),
                Some(cwd.clone()),
            ),
            super::config::Config::Http { url, .. } => ("http", json!(url), None),
            super::config::Config::Sse { url, .. } => ("sse", json!(url), None),
        };
        let mut preview = json!({"tool":"mcp_resource","proposalId":uuid::Uuid::new_v4().to_string(),"sessionId":context.session_id,"runId":context.run_id,"toolCallId":id,"serverId":route.server.id,"serverName":route.server.name,"uri":route.uri,"resourceName":route.name,"description":route.description,"mimeType":route.mime_type,"configRevision":route.server.revision,"catalogueRevision":route.catalogue,"transport":transport,"endpointOrCommand":endpoint,"cwd":cwd,"protocolVersion":connection.client.protocol_version,"sideEffects":"unknown","checkpointCoverage":false});
        if let Some(worktree) = run
            .child
            .as_ref()
            .and_then(|(_, child)| child.worktree.as_ref())
        {
            preview["workspace"] = json!({"kind":"worktree","worktreeId":worktree.worktree_id,"cwd":context.roots[0],"sourceCwd":worktree.source_cwd,"note":"MCP servers can address paths and services outside this worktree."});
        }
        let grant_key = format!(
            "resource:{}:{}:{}:{}",
            route.server.id, route.server.revision, route.catalogue, route.uri
        );
        // The same rule as for a tool: nothing of the app's computer-use server is kept for every chat.
        let saved_key = (!super::computer_use::owned(&route.server)).then_some(grant_key.as_str());
        let tool_policy = crate::native::tool_approvals::policy(
            &self.rules,
            crate::native::tool_approvals::ToolGroup::Mcp,
            saved_key,
            run.child.is_some(),
        );
        notice_once(run, &tool_policy, &emit)?;
        let session_granted = !tool_policy.asks_every_time()
            && self.granted(
                &context.session_id,
                &super::super::GrantKind::Mcp(&grant_key),
                &context.roots,
            );
        let saved_granted = tool_policy.saved;
        let automatic = !context.force_card && (run.bypass() || session_granted || saved_granted);
        let request = uuid::Uuid::new_v4().to_string();
        let mut remember_session = false;
        let mut keep_every_chat = false;
        let mut offered_grant = None;
        if automatic {
            let scope = if session_granted {
                "session"
            } else if saved_granted {
                "saved"
            } else {
                "mode"
            };
            emit(
                json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":"read_mcp_resource","preview":preview,"scope":scope}),
            )?;
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            offered_grant = tool_policy.offer(
                Some(crate::native::tool_approvals::ToolGroup::Mcp),
                saved_key,
                crate::native::tool_approvals::label_for("mcp_resource", &preview),
            );
            *lock(&run.pending) = Some(Pending {
                request: request.clone(),
                call: id.clone(),
                sender: tx,
                command: None,
                secret: false,
                saved: offered_grant.clone(),
            });
            if run.bypass() {
                preview["askReason"] = json!(crate::native::policy::bypass_card_reason(
                    context.force_card,
                    false,
                    false
                ));
            }
            let card = card_preview(&preview, &tool_policy, offered_grant.is_some());
            emit(
                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":"read_mcp_resource","arguments":args,"preview":card}),
            )?;
            let decision = tokio::select! {
                _=provider::cancelled(&run.cancel)=>Err("Native MCP permission cancelled"),
                _=self.mcp.invalidated_server(clients,&route.server.id,&context.roots)=>Err(STALE_SERVER),
                approved=rx=>Ok(approved.unwrap_or_default())
            };
            lock(&run.pending).take();
            let approved = decision.as_ref().is_ok_and(|decision| decision.approved);
            remember_session = decision.as_ref().is_ok_and(|decision| {
                ((decision.session && !tool_policy.asks_every_time())
                    || tool_policy.remembers_for_chat())
                    && decision.approved
            });
            keep_every_chat = decision.as_ref().is_ok_and(|decision| {
                decision.approved && (decision.always || tool_policy.saves_on_approval())
            });
            emit(
                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved}),
            )?;
            if !approved {
                let error = decision
                    .err()
                    .unwrap_or("The user declined this MCP resource read");
                rejected(error)?;
                return if run.cancel.load(Ordering::SeqCst) {
                    Err("MCP resource permission cancelled or stale".into())
                } else {
                    Ok(())
                };
            }
        }
        if keep_every_chat {
            save_every_chat(self, offered_grant.as_ref(), &emit).await?;
        }
        if remember_session {
            self.remember(
                &context.session_id,
                &super::super::GrantKind::Mcp(&grant_key),
                &context.roots,
            );
        }
        if let Some((group, child)) = &run.child {
            group.status(child, "waiting_workspace")?;
        }
        // An MCP call of a child is held like its command: its own tree alone, the rest shared.
        let (exclusive, shared) = run
            .child
            .as_ref()
            .map(|(_, child)| child.effect_scope(super::super::workspace::ChildEffect::Command))
            .unwrap_or_else(|| (context.roots.clone(), Vec::new()));
        let _lease = self
            .effects
            .acquire(&exclusive, &shared, &run.cancel)
            .await?;
        if let Some((_, child)) = &run.child {
            if !child.on_prepared_worktree(&self.worktrees, &context.roots[0])? {
                return Err("Approved child worktree changed".into());
            }
        }
        if let Some((group, child)) = &run.child {
            group.safe()?;
            group.status(child, "running")?;
        }
        if let Some(group) = lock(&run.group).clone() {
            group.safe()?;
        }
        if run.cancel.load(Ordering::SeqCst) {
            rejected("The turn was stopped before this ran.")?;
            return Err("Cancelled".into());
        }
        if let Some(stale) = crate::native::stale_approval(run.plan_mode(), &context.roots) {
            rejected(
                stale["error"]
                    .as_str()
                    .unwrap_or("This approved action did not run."),
            )?;
            return Ok(());
        }
        if self
            .mcp
            .valid_server(clients, &route.server.id, &context.roots)
            .is_err()
        {
            rejected(STALE_SERVER)?;
            return Ok(());
        }
        if let Err(error) = self
            .mcp
            .ensure_connected(
                clients,
                &route.server.id,
                &context.roots,
                &run.cancel,
                &mut |event| emit(event),
            )
            .await
        {
            rejected(&error)?;
            return if run.cancel.load(Ordering::SeqCst) {
                Err("MCP resource read was not started".into())
            } else {
                Ok(())
            };
        }
        emit(
            json!({"type":"tool_intent","toolCallId":id,"name":"read_mcp_resource","arguments":args,"preview":preview}),
        )?;
        emit(json!({"type":"tool_started","toolCallId":id,"name":"read_mcp_resource"}))?;
        // As for a tool call: the server hears of the read only once its intent is on disk.
        if !crate::native::journal_saved(run, journal).await {
            rejected("The turn was stopped while the journal waited for the disk; this read was not sent.")?;
            return Err("Cancelled".into());
        }
        let dispatched = self
            .dispatch(
                clients,
                run,
                &context.roots,
                &route.server.id,
                McpRequest::Resource { uri: &route.uri },
                "resource read",
                "MCP resource response was lost, malformed, oversized or timed out; complete capture unavailable",
                &mut |event| emit(event),
            )
            .await?;
        let result = match dispatched {
            Dispatched::Answered(raw) => Ok(raw),
            Dispatched::NotStarted => {
                rejected("MCP resource read cancelled before dispatch")?;
                return Err("MCP resource read was not started".into());
            }
            Dispatched::NotRun(message) => {
                rejected(&message)?;
                return if run.cancel.load(Ordering::SeqCst) {
                    Err("MCP resource read was not started".into())
                } else {
                    Ok(())
                };
            }
            Dispatched::Lost(error) => Err(error),
        };
        let c = clients.connections.get_mut(&route.server.id).unwrap();
        let result: Result<(), String> = match result {
            Ok(raw) => {
                if c.client.catalogue_changed() {
                    self.mcp.mark_stale(&route.server.id);
                }
                if emit(response(
                    &route.server,
                    Some(&route.catalogue),
                    Some(id),
                    "resources/read",
                    &raw,
                ))
                .is_err()
                {
                    Err("MCP resource response could not be durably recorded; external effects may have occurred".to_owned())
                } else {
                    match super::results::project_resource(
                        context,
                        Origin {
                            server: &route.server.name,
                            item: &route.uri,
                        },
                        &raw,
                    ) {
                        Ok((value, is_error)) => {
                            let outcome = if raw.get("error").is_some() {
                                "error"
                            } else {
                                "completed"
                            };
                            return emit(
                                json!({"type":"tool_result","toolCallId":id,"name":"read_mcp_resource","content":value,"isError":is_error,"outcome":outcome,"mcp":metadata}),
                            );
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            Err(e) => Err(e),
        };
        let error = result.unwrap_err();
        c.unsettled = true;
        c.client.cancel_request().await;
        let notice=format!("MCP server {} / resource {} (call {}) {UNKNOWN_OUTCOME} External systems may have changed. This call will not be replayed automatically. Inspect before acting. {}",route.server.name,route.uri,id,error);
        let uncertain = emit(
            json!({"type":"mcp_uncertain","toolCallId":id,"serverId":route.server.id,"serverName":route.server.name,"resourceUri":route.uri,"configRevision":route.server.revision,"message":notice}),
        );
        let _ = emit(
            json!({"type":"tool_result","toolCallId":id,"name":"read_mcp_resource","content":{"error":notice},"isError":true,"outcome":"unknown","mcp":metadata}),
        );
        uncertain?;
        Err(notice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Duration = Duration::from_secs(600);
    const TOTAL: Duration = Duration::from_secs(4 * 60 * 60);

    #[tokio::test(start_paused = true)]
    async fn a_call_may_take_the_whole_quiet_limit_and_no_more() {
        let progress = AtomicU64::new(0);
        let slow = tokio::time::sleep(QUIET - Duration::from_secs(1));
        assert!(within_call_limit(&progress, QUIET, TOTAL, slow)
            .await
            .is_some());
        let too_slow = tokio::time::sleep(QUIET + Duration::from_secs(1));
        assert!(within_call_limit(&progress, QUIET, TOTAL, too_slow)
            .await
            .is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn progress_buys_more_time_up_to_the_total() {
        let progress = std::sync::Arc::new(AtomicU64::new(0));
        let ticking = progress.clone();
        let ticker = tokio::spawn(async move {
            loop {
                tokio::time::sleep(QUIET / 2).await;
                ticking.fetch_add(1, Ordering::SeqCst);
            }
        });
        let long = tokio::time::sleep(QUIET * 5);
        assert!(within_call_limit(&progress, QUIET, TOTAL, long)
            .await
            .is_some());
        // A server that reports for ever does not hold a call for ever.
        let started = tokio::time::Instant::now();
        let never = std::future::pending::<()>();
        assert!(within_call_limit(&progress, QUIET, TOTAL, never)
            .await
            .is_none());
        assert!(started.elapsed() >= TOTAL && started.elapsed() <= TOTAL + QUIET);
        ticker.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn progress_that_stops_ends_the_call_one_quiet_window_later() {
        let progress = std::sync::Arc::new(AtomicU64::new(0));
        let ticking = progress.clone();
        tokio::spawn(async move {
            tokio::time::sleep(QUIET / 2).await;
            ticking.fetch_add(1, Ordering::SeqCst);
        });
        let started = tokio::time::Instant::now();
        let never = std::future::pending::<()>();
        assert!(within_call_limit(&progress, QUIET, TOTAL, never)
            .await
            .is_none());
        assert_eq!(started.elapsed(), QUIET * 2);
    }

    #[test]
    fn only_what_a_server_says_it_turned_away_counts_as_refused() {
        for status in [401, 403, 404, 429] {
            assert_eq!(refused(Some(status)), Some(status));
        }
        for status in [400, 500, 502, 503] {
            assert_eq!(refused(Some(status)), None);
        }
        assert_eq!(refused(None), None);
    }
}
