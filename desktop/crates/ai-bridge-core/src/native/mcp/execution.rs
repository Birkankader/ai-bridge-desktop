//! Single-call authority is never inferred from launch grants or server annotations.
use super::super::{
    provider, store,
    tools::{paths, ToolContext},
    NativeRuntime, Pending, Run,
};
use super::{lock, response, TurnClients};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Mutex},
    time::Duration,
};
impl NativeRuntime {
    pub(in crate::native) async fn mcp_call(
        &self,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        context: &ToolContext,
        name: &str,
        args: &Value,
    ) -> Result<(), String> {
        let route = clients
            .snapshot
            .routes
            .get(name)
            .ok_or("MCP tool is absent from this request's snapshot")?
            .clone();
        let emit = |e| self.emit(journal, &run.id, e, None);
        let id = &context.tool_call_id;
        let metadata = json!({"serverId":route.server.id,"serverName":route.server.name,"originalToolName":route.original,"configRevision":route.server.revision,"catalogueRevision":route.catalogue});
        let rejected = |message: &str| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":message},"isError":true,"outcome":"not_started","mcp":metadata}),
            )
        };
        if context.plan_mode || run.cancel.load(Ordering::SeqCst) {
            rejected("MCP execution is unavailable in plan mode or after cancellation")?;
            return Err("MCP execution refused".into());
        }
        if !args.is_object() || !route.validator.is_valid(args) {
            rejected("Arguments do not satisfy the discovered inputSchema")?;
            return Ok(());
        }
        self.mcp.valid_turn(clients, &context.roots)?;
        let connection = clients
            .connections
            .get(&route.server.id)
            .ok_or("MCP client is no longer connected")?;
        if route.client_id != connection.generation {
            return Err("MCP client generation changed; approval refused".into());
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
        if let Some((_, child)) = &run.child {
            preview["workspace"] = json!({"kind":"worktree","worktreeId":child.worktree.worktree_id,"cwd":context.roots[0],"sourceCwd":child.worktree.source_cwd,"note":"MCP servers can address paths and services outside this worktree."});
        }
        let grant_key = format!(
            "{}:{}:{}:{}",
            route.server.id, route.server.revision, route.catalogue, route.original
        );
        let handed_over =
            super::computer_use::owned(&route.server) && self.mcp.computer_use_handed_over();
        let session_granted = self.granted(
            &context.session_id,
            &super::super::GrantKind::Mcp(&grant_key),
            &context.roots,
        );
        let automatic = !context.force_card && (handed_over || run.bypass() || session_granted);
        let request = uuid::Uuid::new_v4().to_string();
        let mut remember_session = false;
        if automatic {
            let scope = if handed_over {
                "setting"
            } else if session_granted {
                "session"
            } else {
                "mode"
            };
            emit(
                json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":name,"preview":preview,"scope":scope}),
            )?;
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            *lock(&run.pending) = Some(Pending {
                request: request.clone(),
                call: id.clone(),
                sender: tx,
                command: None,
            });
            emit(
                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":name,"arguments":args,"preview":preview}),
            )?;
            let decision = tokio::select! {
                _=provider::cancelled(&run.cancel)=>Err("Native MCP permission cancelled"),
                _=self.mcp.invalidated(clients,&context.roots)=>Err("Native MCP configuration changed; permission cancelled"),
                approved=rx=>Ok(approved.unwrap_or_default())
            };
            lock(&run.pending).take();
            let approved = decision.as_ref().is_ok_and(|decision| decision.approved);
            remember_session = decision
                .as_ref()
                .is_ok_and(|decision| decision.session && decision.approved);
            emit(
                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved}),
            )?;
            if !approved {
                let invalidated = decision.is_err();
                let error = decision.err().unwrap_or("The user declined this MCP call");
                rejected(error)?;
                return if invalidated || run.cancel.load(Ordering::SeqCst) {
                    Err("MCP permission cancelled or stale".into())
                } else {
                    Ok(())
                };
            }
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
        let effect_roots = run
            .child
            .as_ref()
            .map(|(_, child)| super::super::lock(&child.effect_roots).clone())
            .unwrap_or_else(|| context.roots.clone());
        let _lease = self.effects.acquire(&effect_roots, &run.cancel).await?;
        if let Some((_, child)) = &run.child {
            let baseline = super::super::lock(&child.baseline_sha256)
                .clone()
                .ok_or("Child prepared baseline is missing")?;
            if self
                .worktrees
                .verify_live_prepared(&child.worktree, &baseline)?
                != context.roots[0]
            {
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
        if run.plan_mode()
            || run.cancel.load(Ordering::SeqCst)
            || paths::canonical_roots(&context.roots)? != context.roots
        {
            rejected("MCP permission became stale")?;
            return Err("MCP permission became stale".into());
        }
        if let Err(e) = self.mcp.valid_turn(clients, &context.roots) {
            rejected(&e)?;
            return Err(e);
        }
        emit(
            json!({"type":"tool_intent","toolCallId":id,"name":name,"arguments":args,"preview":preview}),
        )?;
        emit(json!({"type":"tool_started","toolCallId":id,"name":name}))?;
        let c = clients.connections.get_mut(&route.server.id).unwrap();
        let mcp = &self.mcp;
        let s = c.server.clone();
        let resolved = c.resolved.clone();
        let changed = async {
            loop {
                tokio::time::sleep(Duration::from_millis(25)).await;
                if mcp.check(&s, &resolved, &context.roots).is_err() {
                    break;
                }
            }
        };
        // After polling the request, any failure is conservatively unknown. No retry/reconnect.
        let dispatched_before = c.client.request_generation();
        let result = tokio::select! {
            biased;
            _=provider::cancelled(&run.cancel)=>Err("MCP call cancelled after dispatch may have external effects".to_owned()),
            _=changed=>Err("MCP configuration changed during dispatch; external effects may have occurred".to_owned()),
            result=tokio::time::timeout(Duration::from_secs(60),c.client.call_tool(&route.original,args))=>match result {Ok(Ok(raw))=>Ok(raw),_=>Err("MCP response was lost, malformed, oversized or timed out; complete capture unavailable".to_owned())}
        };
        if result.is_err() && c.client.request_generation() == dispatched_before {
            rejected("MCP call cancelled before dispatch")?;
            return Err("MCP call was not started".into());
        }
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
                match images {
                    Err(error) => Err(error),
                    Ok(images) => match super::results::project_with_images(context, &raw, &images)
                    {
                        Ok((value, is_error)) => {
                            let outcome = if raw.get("error").is_some() {
                                "error"
                            } else {
                                "completed"
                            };
                            return emit(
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
        c.client.cancel_request().await;
        let notice=format!("MCP server {} / {} (call {}) has an unknown outcome. External systems may have changed. This call will not be replayed automatically. Inspect before acting. {}",route.server.name,route.original,id,error);
        let uncertain = emit(
            json!({"type":"mcp_uncertain","toolCallId":id,"serverId":route.server.id,"serverName":route.server.name,"originalToolName":route.original,"configRevision":route.server.revision,"message":notice}),
        );
        let _ = emit(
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
            return Err("MCP resource read refused".into());
        }
        self.mcp.valid_turn(clients, &context.roots)?;
        let connection = clients
            .connections
            .get(&route.server.id)
            .ok_or("MCP client is no longer connected")?;
        if route.client_id != connection.generation {
            return Err("MCP client generation changed; approval refused".into());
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
        if let Some((_, child)) = &run.child {
            preview["workspace"] = json!({"kind":"worktree","worktreeId":child.worktree.worktree_id,"cwd":context.roots[0],"sourceCwd":child.worktree.source_cwd,"note":"MCP servers can address paths and services outside this worktree."});
        }
        let grant_key = format!(
            "resource:{}:{}:{}:{}",
            route.server.id, route.server.revision, route.catalogue, route.uri
        );
        let session_granted = self.granted(
            &context.session_id,
            &super::super::GrantKind::Mcp(&grant_key),
            &context.roots,
        );
        let automatic = !context.force_card && (run.bypass() || session_granted);
        let request = uuid::Uuid::new_v4().to_string();
        let mut remember_session = false;
        if automatic {
            let scope = if session_granted { "session" } else { "mode" };
            emit(
                json!({"type":"permission_granted","requestId":request,"toolCallId":id,"name":"read_mcp_resource","preview":preview,"scope":scope}),
            )?;
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            *lock(&run.pending) = Some(Pending {
                request: request.clone(),
                call: id.clone(),
                sender: tx,
                command: None,
            });
            emit(
                json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":"read_mcp_resource","arguments":args,"preview":preview}),
            )?;
            let decision = tokio::select! {
                _=provider::cancelled(&run.cancel)=>Err("Native MCP permission cancelled"),
                _=self.mcp.invalidated(clients,&context.roots)=>Err("Native MCP configuration changed; permission cancelled"),
                approved=rx=>Ok(approved.unwrap_or_default())
            };
            lock(&run.pending).take();
            let approved = decision.as_ref().is_ok_and(|decision| decision.approved);
            remember_session = decision
                .as_ref()
                .is_ok_and(|decision| decision.session && decision.approved);
            emit(
                json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":approved}),
            )?;
            if !approved {
                let invalidated = decision.is_err();
                let error = decision
                    .err()
                    .unwrap_or("The user declined this MCP resource read");
                rejected(error)?;
                return if invalidated || run.cancel.load(Ordering::SeqCst) {
                    Err("MCP resource permission cancelled or stale".into())
                } else {
                    Ok(())
                };
            }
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
        let effect_roots = run
            .child
            .as_ref()
            .map(|(_, child)| super::super::lock(&child.effect_roots).clone())
            .unwrap_or_else(|| context.roots.clone());
        let _lease = self.effects.acquire(&effect_roots, &run.cancel).await?;
        if let Some((_, child)) = &run.child {
            let baseline = super::super::lock(&child.baseline_sha256)
                .clone()
                .ok_or("Child prepared baseline is missing")?;
            if self
                .worktrees
                .verify_live_prepared(&child.worktree, &baseline)?
                != context.roots[0]
            {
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
        if run.plan_mode()
            || run.cancel.load(Ordering::SeqCst)
            || paths::canonical_roots(&context.roots)? != context.roots
        {
            rejected("MCP permission became stale")?;
            return Err("MCP permission became stale".into());
        }
        if let Err(e) = self.mcp.valid_turn(clients, &context.roots) {
            rejected(&e)?;
            return Err(e);
        }
        emit(
            json!({"type":"tool_intent","toolCallId":id,"name":"read_mcp_resource","arguments":args,"preview":preview}),
        )?;
        emit(json!({"type":"tool_started","toolCallId":id,"name":"read_mcp_resource"}))?;
        let c = clients.connections.get_mut(&route.server.id).unwrap();
        let mcp = &self.mcp;
        let s = c.server.clone();
        let resolved = c.resolved.clone();
        let changed = async {
            loop {
                tokio::time::sleep(Duration::from_millis(25)).await;
                if mcp.check(&s, &resolved, &context.roots).is_err() {
                    break;
                }
            }
        };
        // After dispatch, any failure is conservatively unknown. No retry/reconnect.
        let dispatched_before = c.client.request_generation();
        let result = tokio::select! {
            biased;
            _=provider::cancelled(&run.cancel)=>Err("MCP resource read cancelled after dispatch may have external effects".to_owned()),
            _=changed=>Err("MCP configuration changed during dispatch; external effects may have occurred".to_owned()),
            result=tokio::time::timeout(Duration::from_secs(60),c.client.read_resource(&route.uri))=>match result {Ok(Ok(raw))=>Ok(raw),_=>Err("MCP resource response was lost, malformed, oversized or timed out; complete capture unavailable".to_owned())}
        };
        if result.is_err() && c.client.request_generation() == dispatched_before {
            rejected("MCP resource read cancelled before dispatch")?;
            return Err("MCP resource read was not started".into());
        }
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
                    match super::results::project_resource(context, &raw) {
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
        c.client.cancel_request().await;
        let notice=format!("MCP server {} / resource {} (call {}) has an unknown outcome. External systems may have changed. This call will not be replayed automatically. Inspect before acting. {}",route.server.name,route.uri,id,error);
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
