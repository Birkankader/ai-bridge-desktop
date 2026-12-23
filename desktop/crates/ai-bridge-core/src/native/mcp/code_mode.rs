//! Code Mode: instead of every MCP tool's schema in every request, the model has three tools that
//! never change, whatever the servers offer. `mcp_search` looks through the catalogue this turn
//! discovered, `mcp_run` calls one tool, and `mcp_script` runs a small program that calls several
//! ([`super::script`]). Every call they make is an ordinary MCP call: the same schema check, hook,
//! exact approval and journal record, and the same grant a call from the tool list would use.
//!
//! The choice belongs to a chat: its first turn takes it from the setting and its journal keeps it,
//! so turning the setting over never changes the bytes of a running chat's tool list. Delegated
//! children keep their tool list, which an agent's allow-list narrows by exact tool name.
use super::{
    super::{hooks, provider, store, tools::ToolContext, NativeRuntime, Run},
    execution::ScriptStep,
    lock, results, script, NativeMcp, Route, TurnClients,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{atomic::Ordering, Arc, Mutex},
    time::Duration,
};

pub const SEARCH: &str = "mcp_search";
pub const RUN: &str = "mcp_run";
pub const SCRIPT: &str = "mcp_script";
/// What a chat in Code Mode may discover: the tool list no longer has to carry it.
pub(super) const MAX_TOOLS: usize = 1024;
pub(super) const MAX_CATALOGUE: usize = 8 * 1024 * 1024;
/// What one call hands a script. The journal keeps the response whatever its size.
const MAX_STEP_VALUE: usize = 1024 * 1024;
const DEFAULT_RESULTS: usize = 10;
const MAX_RESULTS: usize = 50;

pub fn is_surface(name: &str) -> bool {
    matches!(name, SEARCH | RUN | SCRIPT)
}

/// The surface. These bytes reach the provider in every request of the chat, so nothing here may
/// depend on the servers, the catalogue or the turn.
pub fn definitions() -> Vec<Value> {
    vec![
        json!({"type":"function","function":{"name":SEARCH,"description":"Find tools of the user's MCP servers. They are not in your tool list. Search with words for what you want to do, or an empty query to list them. Returns each tool's exact name, description and inputSchema. Makes no server call and needs no approval.","parameters":{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":MAX_RESULTS}},"required":["query"],"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":RUN,"description":"Call one MCP tool found with mcp_search, by its exact name, with arguments that satisfy its inputSchema. It needs the same exact approval as any MCP call.","parameters":{"type":"object","properties":{"tool":{"type":"string"},"arguments":{"type":"object"}},"required":["tool","arguments"],"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":SCRIPT,"description":format!("Run a small Rhai program that calls several MCP tools, for calls that depend on each other or output to filter before it reaches you; for one call use mcp_run. Rhai reads like JavaScript: `let`, `if`, `for x in list`, `fn`, `#{{ key: value }}` for a map, `[1, 2]` for an array, `try {{ }} catch (e) {{ }}`. `run_tool(name, #{{ ... }})` calls a tool by its exact name and returns `#{{ text: [strings], isError: bool, structuredContent: ... }}`, and throws when the call did not run. Each call needs the same exact approval as any MCP call. `search_tools(query)` and `search_tools(query, limit)` search the catalogue, `parse_json(text)` reads JSON, `print(value)` adds to the logs. The result is the last expression or `return value`, and it is what you get back with the logs and the list of calls made. Nothing else is available: no files, network, processes, modules or time. A script makes at most {} calls and a limited amount of work; calls already made are not undone when it fails, and the result lists them.", script::MAX_CALLS),"parameters":{"type":"object","properties":{"code":{"type":"string"}},"required":["code"],"additionalProperties":false}}}),
    ]
}

/// One tool the model can reach through the surface. Its name is the server's and the tool's own,
/// because a program has to spell it. Server names are unique.
#[derive(Clone)]
pub struct CodeTool {
    pub model: String,
    pub description: String,
    pub schema: Value,
}
pub(super) fn code_name(route: &Route) -> String {
    format!("{}/{}", route.server.name, route.original)
}

/// Whether a chat's next turn is in Code Mode: what its journal says, or for a chat that has no
/// toolset on record yet, the setting.
pub fn for_chat(records: &[Value], setting: bool) -> bool {
    records
        .iter()
        .rev()
        .map(|record| &record["event"])
        .find(|event| event["type"] == "toolset_snapshot")
        .map_or(setting, |event| event["codeMode"] == true)
}

/// The turn's own line, after the conversation and outside the cached prefix.
pub fn system_message(catalogue: &BTreeMap<String, CodeTool>) -> Value {
    let mut servers = catalogue
        .keys()
        .filter_map(|name| name.split('/').next())
        .collect::<Vec<_>>();
    servers.dedup();
    let content = if servers.is_empty() {
        "No MCP server is connected this turn.".to_owned()
    } else {
        format!(
            "MCP servers connected this turn: {}. Their tools are reached with mcp_search, mcp_run and mcp_script.",
            servers.join(", ")
        )
    };
    json!({"role":"system","content":content})
}

/// The catalogue entries that best match the words, most matches first and by name after that, with
/// the count of all that matched.
pub(super) fn search(catalogue: &BTreeMap<String, CodeTool>, query: &str, limit: usize) -> Value {
    let words = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    let mut found = catalogue
        .iter()
        .filter_map(|(name, tool)| {
            let lower_name = name.to_lowercase();
            let lower_text = format!("{} {}", tool.description, tool.schema).to_lowercase();
            let score = words
                .iter()
                .map(|word| {
                    if lower_name.contains(word) {
                        3
                    } else {
                        usize::from(lower_text.contains(word))
                    }
                })
                .sum::<usize>();
            (words.is_empty() || score > 0).then_some((score, name, tool))
        })
        .collect::<Vec<_>>();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let total = found.len();
    let tools = found
        .into_iter()
        .take(limit)
        .map(|(_, name, tool)| json!({"name":name,"description":tool.description,"inputSchema":tool.schema}))
        .collect::<Vec<_>>();
    json!({"tools":tools,"total":total})
}

/// How a script's call ended, for the script.
enum Step {
    Value(Value),
    /// It did not run, or there is nothing to hand over. Thrown in the script.
    Thrown(String),
    /// The turn cannot go on: the error `mcp_call` gave.
    Ended(String),
}

impl NativeMcp {
    /// The setting, from the global file only. A file that cannot be read says no.
    pub fn code_mode_on(&self) -> bool {
        self.settings()
            .is_some_and(|settings| settings.get("mcpCodeMode") == Some(&Value::Bool(true)))
    }
}

impl NativeRuntime {
    /// One call of the surface. An `Err` means what the same `Err` of `mcp_call` means.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::native) async fn code_mode_call(
        self: &Arc<Self>,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        hook_context: &hooks::apply::HookContext<'_>,
        context: &mut ToolContext,
        name: &str,
        args: &Value,
    ) -> Result<(), String> {
        let id = context.tool_call_id.clone();
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let refuse = |message: &str| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":name,"content":{"error":message},"isError":true,"outcome":"not_started"}),
            )
        };
        match name {
            SEARCH => {
                let Some(query) = args["query"].as_str() else {
                    return refuse("mcp_search needs a query; an empty one lists every tool.");
                };
                let verdict = self.hook_pre_tool(hook_context, name, args, &id).await;
                if let Some(reason) = hooks::apply::refusal(verdict, false) {
                    return refuse(&reason);
                }
                let limit = args["limit"].as_u64().map_or(DEFAULT_RESULTS, |limit| {
                    (limit as usize).clamp(1, MAX_RESULTS)
                });
                let Some(catalogue) = clients.snapshot.code_mode.as_ref() else {
                    return refuse("This turn has no MCP catalogue to search.");
                };
                let found = search(catalogue, query, limit);
                let content = results::project_value(
                    context,
                    results::Origin {
                        server: "MCP catalogue",
                        item: query,
                    },
                    &found,
                )
                .unwrap_or_else(|error| json!({"error":error}));
                let is_error = content.get("error").is_some();
                emit(
                    json!({"type":"tool_result","toolCallId":id,"name":name,"content":content.clone(),"isError":is_error}),
                )?;
                self.hook_post_tool(hook_context, name, args, &id, &content)
                    .await;
                Ok(())
            }
            RUN => {
                let (Some(tool), true) = (args["tool"].as_str(), args["arguments"].is_object())
                else {
                    return refuse("mcp_run needs a tool name and an arguments object.");
                };
                let Some(model) = clients
                    .snapshot
                    .code_mode
                    .as_ref()
                    .and_then(|catalogue| catalogue.get(tool))
                    .map(|tool| tool.model.clone())
                else {
                    return refuse(&format!(
                        "No MCP tool is named {tool} this turn. Use mcp_search to find its exact name."
                    ));
                };
                let arguments = &args["arguments"];
                let hook_name = clients.snapshot.hook_name(&model);
                let verdict = self
                    .hook_pre_tool(hook_context, &hook_name, arguments, &id)
                    .await;
                context.force_card = matches!(verdict, hooks::apply::PreVerdict::Ask);
                if let Some(reason) = hooks::apply::refusal(verdict, true) {
                    return refuse(&reason);
                }
                self.mcp_call(clients, run, journal, context, &model, arguments)
                    .await?;
                self.hook_after_mcp(hook_context, &hook_name, arguments, &id)
                    .await;
                Ok(())
            }
            _ => {
                let Some(code) = args["code"].as_str() else {
                    return refuse("mcp_script needs its program as code.");
                };
                let verdict = self.hook_pre_tool(hook_context, name, args, &id).await;
                if let Some(reason) = hooks::apply::refusal(verdict, false) {
                    return refuse(&reason);
                }
                self.run_script(clients, run, journal, hook_context, context, code, args)
                    .await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_script(
        self: &Arc<Self>,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        hook_context: &hooks::apply::HookContext<'_>,
        context: &mut ToolContext,
        code: &str,
        args: &Value,
    ) -> Result<(), String> {
        let id = context.tool_call_id.clone();
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let catalogue = clients.snapshot.code_mode.clone().unwrap_or_default();
        let mut running = match script::start(code.to_owned(), move |query, limit| {
            search(&catalogue, query, limit)["tools"].clone()
        }) {
            Ok(running) => running,
            Err(error) => {
                return emit(
                    json!({"type":"tool_result","toolCallId":id,"name":SCRIPT,"content":{"error":error},"isError":true,"outcome":"not_started"}),
                );
            }
        };
        emit(json!({"type":"tool_started","toolCallId":id,"name":SCRIPT}))?;
        let mut calls: Vec<Value> = vec![];
        let mut ended = None;
        loop {
            let request = tokio::select! {
                request = running.requests.recv() => request,
                _ = provider::cancelled(&run.cancel) => {
                    ended = Some("MCP script cancelled".to_owned());
                    None
                }
                _ = tokio::time::sleep(script::QUIET_LIMIT) => None,
            };
            let Some(request) = request else {
                break;
            };
            let step = self
                .script_step(
                    clients,
                    run,
                    journal,
                    hook_context,
                    context,
                    &request,
                    &mut calls,
                )
                .await;
            context.force_card = false;
            match step {
                Step::Value(value) => {
                    let _ = request.reply.send(Ok(value));
                }
                Step::Thrown(message) => {
                    let _ = request.reply.send(Err(message));
                }
                Step::Ended(error) => {
                    ended = Some(error);
                    break;
                }
            }
        }
        running.stop.store(true, Ordering::SeqCst);
        // Stopped, it ends at its next operation. A run that does not is left behind, not waited for.
        let outcome = tokio::time::timeout(Duration::from_secs(30), &mut running.finished)
            .await
            .ok()
            .and_then(Result::ok);
        let ran = calls
            .iter()
            .any(|call| call["outcome"] != "not_started" && !call["outcome"].is_null());
        let (value, logs) = match outcome {
            Some(outcome) => (outcome.value, outcome.logs),
            None => (Err("The script did not end.".to_owned()), vec![]),
        };
        let (body, failed) = match (&ended, value) {
            (Some(error), _) => (json!({"error":error,"calls":calls,"logs":logs}), true),
            (None, Ok(result)) => (json!({"result":result,"calls":calls,"logs":logs}), false),
            (None, Err(error)) => (json!({"error":error,"calls":calls,"logs":logs}), true),
        };
        let content = results::project_value(
            context,
            results::Origin {
                server: "mcp_script",
                item: "result",
            },
            &body,
        )
        .unwrap_or_else(|error| json!({"error":error}));
        let unknown = ended.as_deref().is_some_and(super::unknown_outcome);
        let outcome = if unknown {
            "unknown"
        } else if !failed {
            "completed"
        } else if ran {
            "error"
        } else {
            "not_started"
        };
        emit(
            json!({"type":"tool_result","toolCallId":id,"name":SCRIPT,"content":content.clone(),"isError":failed,"outcome":outcome}),
        )?;
        if let Some(error) = ended {
            return Err(error);
        }
        self.hook_post_tool(hook_context, SCRIPT, args, &id, &content)
            .await;
        Ok(())
    }

    /// One tool call of a script, through everything a call from the tool list goes through.
    #[allow(clippy::too_many_arguments)]
    async fn script_step(
        self: &Arc<Self>,
        clients: &mut TurnClients,
        run: &Run,
        journal: &Mutex<store::Journal>,
        hook_context: &hooks::apply::HookContext<'_>,
        context: &mut ToolContext,
        request: &script::ToolRequest,
        calls: &mut Vec<Value>,
    ) -> Step {
        let id = context.tool_call_id.clone();
        let tool = &request.tool;
        let Some(model) = clients
            .snapshot
            .code_mode
            .as_ref()
            .and_then(|catalogue| catalogue.get(tool))
            .map(|tool| tool.model.clone())
        else {
            calls.push(json!({"tool":tool,"outcome":"not_started"}));
            return Step::Thrown(format!(
                "No MCP tool is named {tool} this turn. Use search_tools to find its exact name."
            ));
        };
        let hook_name = clients.snapshot.hook_name(&model);
        let verdict = self
            .hook_pre_tool(hook_context, &hook_name, &request.arguments, &id)
            .await;
        if run.cancel.load(Ordering::SeqCst) {
            return Step::Ended("MCP script cancelled".to_owned());
        }
        context.force_card = matches!(verdict, hooks::apply::PreVerdict::Ask);
        if let Some(reason) = hooks::apply::refusal(verdict, true) {
            calls.push(json!({"tool":tool,"outcome":"not_started"}));
            return Step::Thrown(reason);
        }
        let step = ScriptStep::default();
        let called = self
            .mcp_step(
                clients,
                run,
                journal,
                context,
                &model,
                &request.arguments,
                Some(&step),
                None,
            )
            .await;
        let event = std::mem::take(&mut *lock(&step.event));
        calls.push(json!({"tool":tool,"outcome":event["outcome"]}));
        if let Err(error) = called {
            return Step::Ended(error);
        }
        self.hook_post_tool(
            hook_context,
            &hook_name,
            &request.arguments,
            &id,
            &event["content"],
        )
        .await;
        if run.cancel.load(Ordering::SeqCst) {
            return Step::Ended("MCP script cancelled".to_owned());
        }
        if event["outcome"] == "not_started" {
            return Step::Thrown(
                event["content"]["error"]
                    .as_str()
                    .unwrap_or("This MCP call did not run.")
                    .to_owned(),
            );
        }
        let value = std::mem::take(&mut *lock(&step.value));
        let bytes = value.to_string().len();
        if bytes > MAX_STEP_VALUE {
            return Step::Thrown(format!(
                "This call ran, and its result of {bytes} bytes is too large for a script. Call it with mcp_run instead, or ask it for less."
            ));
        }
        Step::Value(value)
    }
}
