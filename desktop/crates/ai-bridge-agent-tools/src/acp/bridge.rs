//! The ACP bridge: runs a harness that speaks the Agent Client Protocol and presents it to the app
//! as a Claude CLI in `-p --input-format stream-json --output-format stream-json` mode.
//!
//! Ports `backend/src/agent-tools/acp/bridge.ts` and its tests (`acp-bridge.test.ts`, in
//! `bridge/tests.rs`).
//!
//! The app spawns this in place of `claude` with the very same flags, writes the same stdin
//! messages (user turns, control requests, permission answers) and reads the same stdout events.
//! Process supervision, permission prompts, steering, the task limiter and the whole webview
//! therefore work unchanged; the harness-specific knowledge lives here and nowhere else.
//!
//! # How the Node code's single thread became a lock
//!
//! The Node bridge ran on one event loop, so every synchronous stretch of it was atomic. Here the
//! state is behind one mutex that is never held across an `.await`: a stretch that emits events
//! (a notification from the agent, a step of a turn) runs entirely under the lock, so the order of
//! the lines on stdout is the order of the state changes, as it was. Every `await` of the Node code
//! (a request to the agent, a delay, the user's answer) is outside it.

use super::agent::{spawn_agent, AgentConnection, AgentExit, AgentHandle, SpawnAgent};
use super::json_rpc::{JsonRpcPeer, PeerHandler, RpcFailure, METHOD_NOT_FOUND};
use super::transcript::HarnessTranscript;
use super::translate::{
    config_options, find_option, find_option_mut, harness_api_error, is_command_prompt,
    join_prompts, js_string, merge_tool_call, normalize_mode, pick_effort_value, pick_mode_value,
    picker_models, plan_to_todos, same_json, session_failure_message, to_acp_prompt,
    to_claude_tool, tool_call_ready, tool_result_text, AcpToolCall, BridgeArgs, ClaudeMode,
    ConfigOption, ConfigOptionValue, HarnessApiError, RpcError,
};
use ai_bridge_core::chat::text_only::is_text_only_model;
use ai_bridge_core::chat::tool_decision::build_user_declined_content;
use ai_bridge_core::harness::{harness_label, install_hint, sign_in_command};
use ai_bridge_core::images::{summarize_images, ImageAttachment, SummaryOptions};
use ai_bridge_core::paths::Paths;
use async_trait::async_trait;
use futures_util::future::BoxFuture;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot, watch};

const PROTOCOL_VERSION: i64 = 1;
const BRIDGE_VERSION: &str = "1";
/// How much of the agent's stderr is kept for the message of its death.
const STDERR_KEPT: usize = 8000;

/// Describes images in text (`describeImages`): a test seam over [`summarize_images`].
pub type DescribeImages = Arc<
    dyn Fn(Vec<ImageAttachment>) -> BoxFuture<'static, Result<Vec<String>, String>> + Send + Sync,
>;

pub struct BridgeOptions {
    pub harness: String,
    pub agent_command: Vec<String>,
    pub cwd: String,
    pub args: BridgeArgs,
    /// Where the home directory is (the conversation record goes under it).
    pub paths: Paths,
    /// MCP servers handed to the harness session (ACP `McpServer[]`).
    pub mcp_servers: Vec<Value>,
    /// The `textOnlyModels` setting: models whose images go as a text description.
    pub text_only_models: Value,
    /// Environment the agent gets over this process's own.
    pub agent_env: Vec<(String, String)>,
    /// Test seam: describe images in text.
    pub describe_images: Option<DescribeImages>,
    /// Test seam: start the agent process.
    pub spawn_agent: Option<SpawnAgent>,
    /// Test seam: called instead of ending the process; the code.
    pub exit: Option<Arc<dyn Fn(i32) + Send + Sync>>,
}

impl BridgeOptions {
    pub fn new(harness: &str, agent_command: Vec<String>, cwd: &str, paths: Paths) -> Self {
        Self {
            harness: harness.to_owned(),
            agent_command,
            cwd: cwd.to_owned(),
            args: BridgeArgs::default(),
            paths,
            mcp_servers: Vec::new(),
            text_only_models: Value::Null,
            agent_env: Vec::new(),
            describe_images: None,
            spawn_agent: None,
            exit: None,
        }
    }
}

// --- State ---------------------------------------------------------------------------------------

struct ToolState {
    id: String,
    call: AcpToolCall,
    emitted: bool,
    resulted: bool,
    name: String,
    input: Value,
    /// Shown instead of the harness's own result text when the user declined the call.
    decline_note: Option<String>,
}

struct OpenBlock {
    thinking: bool,
    index: u64,
    text: String,
}

/// Numbers the turns of the process, so an answer can tell the turn that asked from a later one.
static NEXT_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct TurnState {
    /// Which turn this is. Tools are numbered inside a turn, and a harness may reuse a call id in the
    /// next one.
    serial: u64,
    started_at: Instant,
    message_id: Option<String>,
    message_has_tool_use: bool,
    block_index: u64,
    open_block: Option<OpenBlock>,
    tools: Vec<ToolState>,
    last_text: String,
    num_turns: u64,
    cancelled: bool,
}

impl TurnState {
    fn new() -> Self {
        Self {
            serial: NEXT_TURN.fetch_add(1, Ordering::SeqCst),
            started_at: Instant::now(),
            message_id: None,
            message_has_tool_use: false,
            block_index: 0,
            open_block: None,
            tools: Vec::new(),
            last_text: String::new(),
            num_turns: 0,
            cancelled: false,
        }
    }
}

struct QueuedPrompt {
    content: Value,
    uuid: Option<String>,
}

struct AgentCommand {
    name: String,
    description: Option<String>,
    hint: Option<String>,
}

#[derive(Default)]
struct Usage {
    used: Option<Value>,
    size: Option<Value>,
    cost: Option<Value>,
}

enum SessionSlot {
    Closed,
    Opening(watch::Receiver<Option<Result<(), String>>>),
    Open,
}

enum OutMsg {
    Line(String),
    Flush(oneshot::Sender<()>),
}

struct State {
    out: mpsc::UnboundedSender<OutMsg>,
    peer: Option<JsonRpcPeer>,
    agent: Option<Arc<dyn AgentHandle>>,
    transcript: HarnessTranscript,
    session_id: String,
    harness: String,
    label: String,
    cwd: String,
    agent_info: Value,
    agent_caps: Value,
    agent_session_id: Option<String>,
    session: SessionSlot,
    config_options: Vec<ConfigOption>,
    initial_model: Option<String>,
    base_mode_value: Option<String>,
    commands: Vec<AgentCommand>,
    mode: ClaudeMode,
    requested_model: Option<String>,
    effort: Option<String>,
    suppress_updates: bool,
    turn: Option<TurnState>,
    turn_running: bool,
    /// How many queued prompts a Stop covered while their turn was still opening its session,
    /// before it had any state. Prompts sent after the Stop are not covered: as with the CLI, they
    /// start the next turn.
    stopped_while_opening: usize,
    queue: VecDeque<QueuedPrompt>,
    pending_permissions: HashMap<String, oneshot::Sender<Option<Value>>>,
    usage: Usage,
    shutting_down: bool,
    /// The `textOnlyModels` setting the backend passed along.
    text_only: Value,
}

fn new_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// `{...liveFields(entry), ...fields}`: the uuid and the timestamp the transcript gave the entry,
/// then the fields of the live event.
fn live_event(entry: &Map<String, Value>, fields: Vec<(&str, Value)>) -> Value {
    let mut event = Map::new();
    event.insert(
        "uuid".into(),
        entry.get("uuid").cloned().unwrap_or(Value::Null),
    );
    event.insert(
        "timestamp".into(),
        entry.get("timestamp").cloned().unwrap_or(Value::Null),
    );
    for (key, value) in fields {
        event.insert(key.to_owned(), value);
    }
    Value::Object(event)
}

fn entry_of(fields: Vec<(&str, Value)>) -> Map<String, Value> {
    fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

impl State {
    fn emit(&self, event: Value) {
        // The backend is gone when this fails; its stdin ending shuts the bridge down.
        let _ = self.out.send(OutMsg::Line(event.to_string()));
    }

    fn emit_stream(&self, event: Value) {
        self.emit(json!({
            "type": "stream_event",
            "event": event,
            "session_id": self.session_id,
            "parent_tool_use_id": null,
            "uuid": new_uuid()
        }));
    }

    fn current_model(&self) -> String {
        find_option(&self.config_options, "model")
            .and_then(|model| model.current_value.clone())
            .or_else(|| self.initial_model.clone())
            .unwrap_or_else(|| "default".to_owned())
    }

    /// The permission mode actually in effect, as the CLI would report it.
    fn reported_mode(&self) -> ClaudeMode {
        if self.mode != ClaudeMode::Plan {
            return self.mode;
        }
        match find_option(&self.config_options, "mode") {
            Some(option) if option.current_value.as_deref() == Some("plan") => ClaudeMode::Plan,
            _ => ClaudeMode::Default,
        }
    }

    fn accepts_images(&self) -> bool {
        self.agent_caps
            .get("promptCapabilities")
            .and_then(|caps| caps.get("image"))
            == Some(&Value::Bool(true))
    }

    /// Queue a prompt from the backend. `true` when no turn is running, so the caller starts the
    /// runner: the flag is set here, in the same step that queued the prompt. `false` when a
    /// runner is going and will find the prompt ([`State::next_turn_or_finish`]).
    fn enqueue_prompt(&mut self, prompt: QueuedPrompt) -> bool {
        self.queue.push_back(prompt);
        let start = !self.turn_running;
        if start {
            self.turn_running = true;
        }
        start
    }

    /// The runner's next step: `true` when a prompt is waiting and a turn is to run, else the
    /// runner is over (`turn_running` is cleared in this same step, so a prompt queued afterwards
    /// starts a runner of its own). A bridge that is shutting down runs nothing more.
    fn next_turn_or_finish(&mut self) -> bool {
        if self.queue.is_empty() || self.shutting_down {
            self.turn_running = false;
            self.stopped_while_opening = 0;
            return false;
        }
        true
    }

    fn message_usage(&self) -> Value {
        json!({
            "input_tokens": self.usage.used.clone().unwrap_or(json!(0)),
            "output_tokens": 0,
            "cache_read_input_tokens": 0,
            "cache_creation_input_tokens": 0
        })
    }

    fn turn(&mut self) -> &mut TurnState {
        self.turn.as_mut().expect("a turn is running")
    }

    // --- Output ---------------------------------------------------------------------------------

    fn emit_init(&mut self) {
        let commands: Vec<&str> = self.commands.iter().map(|c| c.name.as_str()).collect();
        self.emit(json!({
            "type": "system",
            "subtype": "init",
            "cwd": self.cwd,
            "session_id": self.session_id,
            "tools": [],
            "mcp_servers": [],
            "model": self.current_model(),
            "permissionMode": self.reported_mode().as_str(),
            "slash_commands": commands,
            "apiKeySource": "none",
            "output_style": "default",
            "agents": [],
            "skills": [],
            "plugins": [],
            "uuid": new_uuid(),
            "harness": self.harness,
            "harness_agent": self.agent_info
        }));
    }

    fn emit_result(
        &mut self,
        stop_reason: &str,
        is_error: bool,
        prompt_usage: &Value,
        result_text: Option<&str>,
    ) {
        let model = self.current_model();
        let count = |key: &str| prompt_usage.get(key).cloned().unwrap_or(json!(0));
        let (input_tokens, output_tokens, cache_read) = (
            count("inputTokens"),
            count("outputTokens"),
            count("cachedReadTokens"),
        );
        let elapsed = self.turn().started_at.elapsed().as_millis() as u64;
        let num_turns = self.turn().num_turns.max(1);
        let result = match result_text {
            Some(text) => text.to_owned(),
            None => self.turn().last_text.clone(),
        };
        let cost = self.usage.cost.clone().unwrap_or(json!(0));
        let mut model_usage = Map::new();
        model_usage.insert(
            model,
            json!({
                "inputTokens": input_tokens,
                "outputTokens": output_tokens,
                "cacheReadInputTokens": cache_read,
                "cacheCreationInputTokens": 0,
                "costUSD": cost,
                "contextWindow": self.usage.size.clone().unwrap_or(json!(0)),
                "maxOutputTokens": 0
            }),
        );
        self.emit(json!({
            "type": "result",
            "subtype": if is_error { "error_during_execution" } else { "success" },
            "is_error": is_error,
            "duration_ms": elapsed,
            "duration_api_ms": elapsed,
            "num_turns": num_turns,
            "result": result,
            "stop_reason": stop_reason,
            "session_id": self.session_id,
            "total_cost_usd": cost,
            "usage": {
                "input_tokens": input_tokens,
                "output_tokens": output_tokens,
                "cache_read_input_tokens": cache_read,
                "cache_creation_input_tokens": 0
            },
            "modelUsage": Value::Object(model_usage),
            "permission_denials": [],
            "uuid": new_uuid(),
            "harness": self.harness
        }));
    }

    /// An error the harness reported, shown in the chat as Claude's own errors are: as text.
    fn emit_error(&mut self, text: &str) {
        self.close_open_block();
        self.ensure_message();
        let index = self.turn().block_index;
        self.turn().block_index += 1;
        self.emit_stream(json!({ "type": "content_block_start", "index": index, "content_block": { "type": "text", "text": "" } }));
        self.emit_stream(json!({ "type": "content_block_delta", "index": index, "delta": { "type": "text_delta", "text": text } }));
        self.emit_assistant(json!({ "type": "text", "text": text }), Vec::new());
        self.emit_stream(json!({ "type": "content_block_stop", "index": index }));
    }

    /// A temporary provider failure, as the Claude CLI reports its own: a synthetic assistant entry
    /// with the error markers, unstreamed. Automatic recovery retries it and the chat folds it into
    /// a one-line notice.
    fn emit_api_error(&mut self, failure: &HarnessApiError) {
        let message = json!({
            "id": new_uuid(), "type": "message", "role": "assistant", "model": "<synthetic>",
            "content": [{ "type": "text", "text": failure.text }],
            "stop_reason": "stop_sequence", "stop_sequence": "",
            "usage": { "input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 }
        });
        // The CLI writes the markers in camelCase to its transcript and in snake_case to stdout.
        let mut fields = vec![
            ("type", json!("assistant")),
            ("message", message.clone()),
            ("isApiErrorMessage", json!(true)),
            ("error", json!(failure.error)),
        ];
        if let Some(status) = failure.status {
            fields.push(("apiErrorStatus", json!(status)));
        }
        let entry = self.transcript.record(entry_of(fields));
        let mut live = vec![
            ("type", json!("assistant")),
            ("message", message),
            ("parent_tool_use_id", Value::Null),
            ("session_id", json!(self.session_id)),
            ("is_api_error_message", json!(true)),
            ("error", json!(failure.error)),
        ];
        if let Some(status) = failure.status {
            live.push(("api_error_status", json!(status)));
        }
        self.emit(live_event(&entry, live));
    }

    fn emit_compact_boundary(&self, pre_tokens: &Value) {
        self.emit(json!({
            "type": "system", "subtype": "compact_boundary", "session_id": self.session_id,
            "uuid": new_uuid(),
            "compact_metadata": { "trigger": "manual", "pre_tokens": pre_tokens }
        }));
    }

    // --- Assistant content ----------------------------------------------------------------------

    fn ensure_message(&mut self) {
        if self.turn().message_id.is_some() {
            return;
        }
        let id = format!("msg_{}_{}", self.harness, &short_id()[..24]);
        {
            let turn = self.turn();
            turn.message_id = Some(id.clone());
            turn.message_has_tool_use = false;
            turn.block_index = 0;
            turn.num_turns += 1;
        }
        self.emit_stream(json!({
            "type": "message_start",
            "message": {
                "id": id, "type": "message", "role": "assistant", "model": self.current_model(),
                "content": [], "stop_reason": null, "stop_sequence": null, "usage": self.message_usage()
            }
        }));
    }

    fn finish_message(&mut self, stop_reason: &str) {
        if self
            .turn
            .as_ref()
            .and_then(|t| t.message_id.as_ref())
            .is_none()
        {
            return;
        }
        self.close_open_block();
        self.emit_stream(json!({
            "type": "message_delta",
            "delta": { "stop_reason": stop_reason, "stop_sequence": null },
            "usage": { "output_tokens": 0 }
        }));
        self.emit_stream(json!({ "type": "message_stop" }));
        self.turn().message_id = None;
    }

    fn emit_assistant(&mut self, block: Value, extra: Vec<(&str, Value)>) {
        let message_id = self
            .turn
            .as_ref()
            .and_then(|t| t.message_id.clone())
            .map_or(Value::Null, Value::String);
        let message = json!({
            "id": message_id, "type": "message", "role": "assistant", "model": self.current_model(),
            "content": [block], "stop_reason": null, "stop_sequence": null, "usage": self.message_usage()
        });
        let mut record = vec![("type", json!("assistant")), ("message", message.clone())];
        record.extend(extra.iter().map(|(key, value)| (*key, value.clone())));
        let entry = self.transcript.record(entry_of(record));
        let mut live = vec![
            ("type", json!("assistant")),
            ("message", message),
            ("parent_tool_use_id", Value::Null),
            ("session_id", json!(self.session_id)),
        ];
        live.extend(extra);
        self.emit(live_event(&entry, live));
    }

    fn append_text(&mut self, thinking: bool, text: &str) {
        if self.turn.is_none() || text.is_empty() {
            return;
        }
        if self
            .turn()
            .open_block
            .as_ref()
            .is_some_and(|open| open.thinking != thinking)
        {
            self.close_open_block();
        }
        if self.turn().open_block.is_none() {
            // Text after a tool call belongs to the model's next message, as in Claude.
            if self.turn().message_has_tool_use {
                self.finish_message("tool_use");
            }
            self.ensure_message();
            let index = self.turn().block_index;
            self.turn().block_index += 1;
            self.turn().open_block = Some(OpenBlock {
                thinking,
                index,
                text: String::new(),
            });
            let block = if thinking {
                json!({ "type": "thinking", "thinking": "", "signature": "" })
            } else {
                json!({ "type": "text", "text": "" })
            };
            self.emit_stream(
                json!({ "type": "content_block_start", "index": index, "content_block": block }),
            );
        }
        let index = {
            let open = self.turn().open_block.as_mut().expect("opened above");
            open.text.push_str(text);
            open.index
        };
        let delta = if thinking {
            json!({ "type": "thinking_delta", "thinking": text })
        } else {
            json!({ "type": "text_delta", "text": text })
        };
        self.emit_stream(json!({ "type": "content_block_delta", "index": index, "delta": delta }));
    }

    fn close_open_block(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        let Some(block) = turn.open_block.take() else {
            return;
        };
        if block.thinking {
            self.emit_assistant(
                json!({ "type": "thinking", "thinking": block.text, "signature": "" }),
                Vec::new(),
            );
        } else {
            self.turn().last_text = block.text.clone();
            self.emit_assistant(json!({ "type": "text", "text": block.text }), Vec::new());
        }
        self.emit_stream(json!({ "type": "content_block_stop", "index": block.index }));
    }

    // --- Tool calls -----------------------------------------------------------------------------

    /// The place of a call in the turn's tools, added when it is new, with `update` merged in.
    fn tool_state(&mut self, update: &AcpToolCall) -> usize {
        let id = update
            .get("toolCallId")
            .map(js_string)
            .unwrap_or_else(|| "undefined".to_owned());
        let turn = self.turn();
        let at = match turn.tools.iter().position(|state| state.id == id) {
            Some(at) => at,
            None => {
                let mut call = Map::new();
                if let Some(call_id) = update.get("toolCallId") {
                    call.insert("toolCallId".into(), call_id.clone());
                }
                turn.tools.push(ToolState {
                    id,
                    call,
                    emitted: false,
                    resulted: false,
                    name: String::new(),
                    input: json!({}),
                    decline_note: None,
                });
                turn.tools.len() - 1
            }
        };
        let merged = merge_tool_call(Some(&turn.tools[at].call), update);
        turn.tools[at].call = merged;
        at
    }

    /// The tool `id` of the turn `serial`, when that turn is still the one running. An answer to a
    /// permission request belongs to the tool it was asked for in the turn it was asked in: the
    /// turn can end with the question still open, and the next one has tools of its own (numbered
    /// from the start, and perhaps called by the same ids).
    fn tool_of_turn(&mut self, serial: u64, id: &str) -> Option<&mut ToolState> {
        let turn = self.turn.as_mut().filter(|turn| turn.serial == serial)?;
        turn.tools.iter_mut().find(|tool| tool.id == id)
    }

    fn on_tool_call(&mut self, update: &AcpToolCall) {
        if self.turn.is_none() || !truthy(update.get("toolCallId")) {
            return;
        }
        let at = self.tool_state(update);
        let (emitted, ready) = {
            let state = &self.turn().tools[at];
            (state.emitted, tool_call_ready(&state.call))
        };
        if !emitted && ready {
            self.emit_tool_use(at);
        }
        let (emitted, resulted, finished, failed) = {
            let state = &self.turn().tools[at];
            let status = state.call.get("status").and_then(Value::as_str);
            (
                state.emitted,
                state.resulted,
                matches!(status, Some("completed" | "failed")),
                status == Some("failed"),
            )
        };
        if emitted && !resulted && finished {
            self.emit_tool_result(at, failed, None);
            self.deliver_steering_at_boundary();
        }
    }

    /// The CLI hands a steering message (Send now) to the model at the next step, as a tool
    /// returns. A harness takes input only between prompts, so once the turn's last running tool
    /// returns while one waits, the prompt is cancelled and the message goes next instead of after
    /// the whole answer. While no tool runs, the backend interrupts before writing the message.
    fn deliver_steering_at_boundary(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        if turn.cancelled || self.queue.is_empty() {
            return;
        }
        let Some(agent_session_id) = self.agent_session_id.clone() else {
            return;
        };
        for state in &turn.tools {
            let status = state.call.get("status").and_then(Value::as_str);
            if !state.resulted && !matches!(status, Some("completed" | "failed")) {
                return;
            }
        }
        turn.cancelled = true;
        if let Some(peer) = &self.peer {
            peer.notify("session/cancel", json!({ "sessionId": agent_session_id }));
        }
    }

    fn emit_tool_use(&mut self, at: usize) {
        self.close_open_block();
        self.ensure_message();
        let cwd = self.cwd.clone();
        let (name, input, id, call) = {
            let state = &mut self.turn().tools[at];
            let claude = to_claude_tool(&state.call, &cwd);
            state.name = claude.name.clone();
            state.input = claude.input.clone();
            state.emitted = true;
            (
                claude.name,
                claude.input,
                state.call.get("toolCallId").cloned().unwrap_or(Value::Null),
                state.call.clone(),
            )
        };
        self.turn().message_has_tool_use = true;
        let index = self.turn().block_index;
        self.turn().block_index += 1;
        self.emit_stream(json!({ "type": "content_block_start", "index": index,
            "content_block": { "type": "tool_use", "id": id, "name": name, "input": {} } }));
        self.emit_stream(json!({ "type": "content_block_delta", "index": index,
            "delta": { "type": "input_json_delta", "partial_json": input.to_string() } }));
        // The harness's own description of the call travels with it, unedited.
        self.emit_assistant(
            json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
            vec![("acp_tool_call", Value::Object(call))],
        );
        self.emit_stream(json!({ "type": "content_block_stop", "index": index }));
    }

    fn emit_tool_result(&mut self, at: usize, is_error: bool, override_text: Option<&str>) {
        if self.turn().message_has_tool_use && self.turn().message_id.is_some() {
            self.finish_message("tool_use");
        }
        let (call, text, declined) = {
            let state = &mut self.turn().tools[at];
            state.resulted = true;
            let text = match (override_text, &state.decline_note) {
                (Some(text), _) => text.to_owned(),
                (None, Some(note)) => note.clone(),
                (None, None) => tool_result_text(&state.call),
            };
            (state.call.clone(), text, state.decline_note.is_some())
        };
        let content = json!([{
            "tool_use_id": call.get("toolCallId").cloned().unwrap_or(Value::Null),
            "type": "tool_result",
            "content": text,
            "is_error": is_error || declined
        }]);
        let tool_use_result = match call.get("rawOutput") {
            None | Some(Value::Null) => json!(text),
            Some(output) => output.clone(),
        };
        let acp_call = Value::Object(call);
        let message = json!({ "role": "user", "content": content });
        let entry = self.transcript.record(entry_of(vec![
            ("type", json!("user")),
            ("message", message.clone()),
            ("toolUseResult", tool_use_result.clone()),
            ("acp_tool_call", acp_call.clone()),
        ]));
        self.emit(live_event(
            &entry,
            vec![
                ("type", json!("user")),
                ("message", message),
                ("parent_tool_use_id", Value::Null),
                ("session_id", json!(self.session_id)),
                ("tool_use_result", tool_use_result),
                ("acp_tool_call", acp_call),
            ],
        ));
    }

    /// At turn end no tool card may stay spinning.
    fn settle_open_tools(&mut self, cancelled: bool) {
        if self.turn.is_none() {
            return;
        }
        let label = self.label.clone();
        for at in 0..self.turn().tools.len() {
            let (emitted, resulted) = {
                let state = &self.turn().tools[at];
                (state.emitted, state.resulted)
            };
            if emitted && !resulted {
                let text = if cancelled {
                    "Interrupted.".to_owned()
                } else {
                    format!("{label} did not report a result for this tool.")
                };
                self.emit_tool_result(at, true, Some(&text));
            }
        }
    }

    fn on_plan(&mut self, entries: &Value) {
        if self.turn.is_none() {
            return;
        }
        let todos = plan_to_todos(entries);
        let id = format!("plan_{}", &short_id()[..16]);
        let mut call = Map::new();
        call.insert("toolCallId".into(), json!(id));
        call.insert("title".into(), json!("TodoWrite"));
        call.insert("kind".into(), json!("think"));
        call.insert("status".into(), json!("completed"));
        call.insert("rawInput".into(), json!({ "entries": entries }));
        let input = json!({ "todos": todos });
        self.turn().tools.push(ToolState {
            id: id.clone(),
            call,
            emitted: false,
            resulted: false,
            name: "TodoWrite".to_owned(),
            input: input.clone(),
            decline_note: None,
        });
        let at = self.turn().tools.len() - 1;
        self.close_open_block();
        self.ensure_message();
        self.turn().tools[at].emitted = true;
        self.turn().message_has_tool_use = true;
        let index = self.turn().block_index;
        self.turn().block_index += 1;
        self.emit_stream(json!({ "type": "content_block_start", "index": index,
            "content_block": { "type": "tool_use", "id": id, "name": "TodoWrite", "input": {} } }));
        self.emit_stream(json!({ "type": "content_block_delta", "index": index,
            "delta": { "type": "input_json_delta", "partial_json": input.to_string() } }));
        self.emit_assistant(
            json!({ "type": "tool_use", "id": id, "name": "TodoWrite", "input": input }),
            vec![("acp_plan", entries.clone())],
        );
        self.emit_stream(json!({ "type": "content_block_stop", "index": index }));
        self.emit_tool_result(at, false, Some("Todos have been modified successfully."));
    }

    // --- Agent notifications --------------------------------------------------------------------

    fn on_agent_notification(&mut self, method: &str, params: &Value) {
        if method != "session/update" {
            return;
        }
        let Some(update) = params.get("update").filter(|u| u.is_object()) else {
            return;
        };
        if let Some(current) = &self.agent_session_id {
            if params.get("sessionId").and_then(Value::as_str) != Some(current.as_str()) {
                return;
            }
        }
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        match kind {
            Some("available_commands_update") => {
                self.commands = update
                    .get("availableCommands")
                    .and_then(Value::as_array)
                    .map(|commands| {
                        commands
                            .iter()
                            .filter_map(|command| {
                                Some(AgentCommand {
                                    name: command.get("name")?.as_str()?.to_owned(),
                                    description: command
                                        .get("description")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned),
                                    hint: command
                                        .get("input")
                                        .and_then(|input| input.get("hint"))
                                        .and_then(Value::as_str)
                                        .map(str::to_owned),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return;
            }
            Some("config_option_update") => {
                if let Some(list) = update.get("configOptions").and_then(Value::as_array) {
                    self.config_options = config_options(list);
                }
                return;
            }
            Some("current_mode_update") => {
                if let (Some(option), Some(mode)) = (
                    find_option_mut(&mut self.config_options, "mode"),
                    update.get("currentModeId").and_then(Value::as_str),
                ) {
                    option.current_value = Some(mode.to_owned());
                }
                return;
            }
            Some("usage_update") => {
                let number = |value: Option<&Value>| value.filter(|v| v.is_number()).cloned();
                self.usage = Usage {
                    used: number(update.get("used")).or(self.usage.used.take()),
                    size: number(update.get("size")).or(self.usage.size.take()),
                    cost: number(update.get("cost").and_then(|cost| cost.get("amount")))
                        .or(self.usage.cost.take()),
                };
                return;
            }
            _ => {}
        }
        if self.suppress_updates || self.turn.is_none() {
            return;
        }
        match kind {
            Some("agent_message_chunk") => {
                self.append_text(false, &chunk_text(update.get("content")));
            }
            Some("agent_thought_chunk") => {
                self.append_text(true, &chunk_text(update.get("content")));
            }
            Some("tool_call" | "tool_call_update") => {
                if let Value::Object(call) = update {
                    self.on_tool_call(call);
                }
            }
            Some("plan") => {
                self.on_plan(update.get("entries").unwrap_or(&Value::Null));
            }
            _ => {}
        }
    }

    /// Stop: settle a pending permission, cancel the running prompt.
    fn interrupt(&mut self) {
        let pending: Vec<(String, oneshot::Sender<Option<Value>>)> =
            self.pending_permissions.drain().collect();
        for (request_id, waiter) in pending {
            let _ = waiter.send(None);
            self.emit(json!({ "type": "control_cancel_request", "request_id": request_id }));
        }
        // Opening a session takes as long as starting the harness. A Stop pressed then used to
        // find no turn and was lost, and the prompt ran to the end.
        if self.turn.is_none() {
            if self.turn_running {
                self.stopped_while_opening = self.queue.len();
            }
            return;
        }
        self.turn().cancelled = true;
        if let (Some(session), Some(peer)) = (&self.agent_session_id, &self.peer) {
            peer.notify("session/cancel", json!({ "sessionId": session }));
        }
    }
}

fn chunk_text(content: Option<&Value>) -> String {
    match content {
        Some(content) if content.get("type").and_then(Value::as_str) == Some("text") => content
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        _ => String::new(),
    }
}

// --- Helpers -------------------------------------------------------------------------------------

/// The ACP permission option to answer with: the one of that kind, else of its family (`choose`).
fn choose(options: &[Value], kind: &str) -> Value {
    let family = kind.split('_').next().unwrap_or("");
    let kind_of = |option: &Value| {
        option
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let found = options
        .iter()
        .find(|o| kind_of(o).as_deref() == Some(kind))
        .or_else(|| {
            options.iter().find(|o| {
                kind_of(o).is_some_and(|k| k.starts_with(family))
                    && (family != "allow"
                        || kind != "allow_once"
                        || kind_of(o).as_deref() == Some("allow_once"))
            })
        })
        .or_else(|| {
            options
                .iter()
                .find(|o| kind_of(o).is_some_and(|k| k.starts_with(family)))
        });
    match found {
        Some(option) => json!({ "outcome": {
            "outcome": "selected",
            "optionId": option.get("optionId").cloned().unwrap_or(Value::Null)
        } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// cmd.exe exits 9009 for an unknown command and a POSIX shell 127; the text check covers shells
/// that say so in English (`isCommandNotFound`).
pub fn is_command_not_found(code: Option<i32>, stderr: &str) -> bool {
    static NOT_FOUND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)is not recognized as an internal or external command|command not found|ENOENT",
        )
        .expect("a valid pattern")
    });
    code == Some(9009) || code == Some(127) || NOT_FOUND.is_match(stderr)
}

/// The part of a stopped agent's stderr that says why. Node prints the error, then its stack
/// frames, any error properties and `Node.js vX`, so the end of stderr is mostly frames; keep the
/// last error line and what follows it, without the frames (`stderrSummary`).
pub fn stderr_summary(stderr: &str, max: usize) -> String {
    static FRAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*at\s").expect("a valid pattern"));
    static NODE_VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^Node\.js v\d").expect("a valid pattern"));
    static ERROR_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b\w*(?:Error|Exception)\b").expect("a valid pattern"));
    let lines: Vec<&str> = stderr
        .split('\n')
        .map(str::trim_end)
        .filter(|line| {
            !line.trim().is_empty() && !FRAME.is_match(line) && !NODE_VERSION.is_match(line.trim())
        })
        .collect();
    let start = lines.iter().rposition(|line| ERROR_LINE.is_match(line));
    let kept = match start {
        Some(start) => &lines[start..(start + max).min(lines.len())],
        None => &lines[lines.len().saturating_sub(max)..],
    };
    kept.join("\n")
}

/// The last `count` characters of `text` (`.slice(-count)`).
fn last_chars(text: &str, count: usize) -> &str {
    let total = text.chars().count();
    if total <= count {
        return text;
    }
    let at = text
        .char_indices()
        .nth(total - count)
        .map_or(0, |(at, _)| at);
    &text[at..]
}

// --- The bridge ----------------------------------------------------------------------------------

struct Inner {
    harness: String,
    label: String,
    agent_command: Vec<String>,
    cwd: String,
    mcp_servers: Vec<Value>,
    agent_env: Vec<(String, String)>,
    describe_images: Option<DescribeImages>,
    exit_hook: Option<Arc<dyn Fn(i32) + Send + Sync>>,
    exit_signal: Mutex<Option<oneshot::Sender<i32>>>,
    exited: AtomicBool,
    no_persistence: bool,
    state: Mutex<State>,
    ready: watch::Receiver<Option<Result<(), String>>>,
    spawn_agent: Mutex<Option<SpawnAgent>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// A running bridge. Dropping it does not stop it.
pub struct AcpBridge {
    exited: Mutex<Option<oneshot::Receiver<i32>>>,
    inner: Arc<Inner>,
}

impl AcpBridge {
    /// Start the agent and listen to the backend on `input`, answering on `output`. Must be called
    /// inside a Tokio runtime.
    pub fn start(
        options: BridgeOptions,
        input: Box<dyn AsyncRead + Send + Unpin>,
        output: Box<dyn AsyncWrite + Send + Unpin>,
    ) -> AcpBridge {
        let BridgeOptions {
            harness,
            agent_command,
            cwd,
            args,
            paths,
            mcp_servers,
            text_only_models,
            agent_env,
            describe_images,
            spawn_agent,
            exit,
        } = options;
        let session_id = args.session_id.clone().unwrap_or_else(new_uuid);
        let transcript =
            HarnessTranscript::new(&paths, &harness, &session_id, &cwd, args.no_persistence);
        let (out, out_rx) = mpsc::unbounded_channel();
        tokio::spawn(write_output(output, out_rx));
        let (ready_tx, ready) = watch::channel(None);
        let (exit_tx, exit_rx) = oneshot::channel();
        let state = State {
            out,
            peer: None,
            agent: None,
            transcript,
            session_id,
            harness: harness.clone(),
            label: harness_label(&harness).to_owned(),
            cwd: cwd.clone(),
            agent_info: json!({}),
            agent_caps: json!({}),
            agent_session_id: None,
            session: SessionSlot::Closed,
            config_options: Vec::new(),
            initial_model: None,
            base_mode_value: None,
            commands: Vec::new(),
            mode: normalize_mode(args.permission_mode.as_deref()),
            requested_model: args.model.clone(),
            effort: args.effort.clone(),
            suppress_updates: false,
            turn: None,
            turn_running: false,
            stopped_while_opening: 0,
            queue: VecDeque::new(),
            pending_permissions: HashMap::new(),
            usage: Usage::default(),
            shutting_down: false,
            text_only: text_only_models,
        };
        let inner = Arc::new(Inner {
            label: harness_label(&harness).to_owned(),
            harness,
            agent_command,
            cwd,
            mcp_servers,
            agent_env,
            describe_images,
            exit_hook: exit,
            exit_signal: Mutex::new(Some(exit_tx)),
            exited: AtomicBool::new(false),
            no_persistence: args.no_persistence,
            state: Mutex::new(state),
            ready,
            spawn_agent: Mutex::new(spawn_agent),
        });
        let starting = Arc::clone(&inner);
        tokio::spawn(async move {
            let outcome = Arc::clone(&starting).start_agent().await;
            let _ = ready_tx.send(Some(outcome));
        });
        let listening = Arc::clone(&inner);
        tokio::spawn(listening.listen_to_backend(input));
        AcpBridge {
            exited: Mutex::new(Some(exit_rx)),
            inner,
        }
    }

    /// The process was asked to stop (`SIGTERM`, `SIGINT`, `SIGHUP`): end the agent's process group
    /// and the bridge, the way the end of the backend's input does. The agent runs in a group of
    /// its own, which the signal that stopped the bridge did not reach.
    pub async fn stop(&self) {
        self.inner.shutdown().await;
    }

    /// End the agent's process group if there is one. However the bridge ended, the agent does not
    /// outlive it.
    pub fn kill_agent(&self) {
        let agent = self.inner.state().agent.clone();
        if let Some(agent) = agent {
            agent.kill();
        }
    }

    /// Wait until the bridge has decided to end and return the exit code. Only for a bridge started
    /// without an `exit` hook.
    pub async fn wait(&self) -> i32 {
        let receiver = lock(&self.exited).take();
        match receiver {
            Some(receiver) => receiver.await.unwrap_or(1),
            None => 1,
        }
    }
}

/// Writes the bridge's lines to the backend, in order, and answers a flush once they are out.
async fn write_output(
    mut output: Box<dyn AsyncWrite + Send + Unpin>,
    mut lines: mpsc::UnboundedReceiver<OutMsg>,
) {
    while let Some(message) = lines.recv().await {
        match message {
            OutMsg::Line(line) => {
                let mut bytes = line.into_bytes();
                bytes.push(b'\n');
                // Backend gone; its stdin ending shuts us down.
                if output.write_all(&bytes).await.is_err() {
                    continue;
                }
                let _ = output.flush().await;
            }
            OutMsg::Flush(done) => {
                let _ = output.flush().await;
                let _ = done.send(());
            }
        }
    }
}

fn describe(error: &RpcFailure) -> String {
    error.message()
}

impl Inner {
    fn log(&self, message: &str) {
        eprintln!("[acp-bridge] {message}");
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    // --- Agent lifecycle ------------------------------------------------------------------------

    /// What a refused `session/new` tells the user: the agent's words, with the harness's sign-in
    /// command when it wants a sign-in ([`session_failure_message`]).
    fn session_refused(&self, error: &RpcFailure) -> String {
        match error {
            RpcFailure::Rpc(rpc) => {
                session_failure_message(rpc, &self.label, sign_in_command(&self.harness))
            }
            RpcFailure::Closed(_) => describe(error),
        }
    }

    fn not_found_message(&self, detail: &str) -> String {
        let command = self.agent_command.join(" ");
        format!(
            "{} could not be started (`{command}`): {detail}. Install it from Settings \u{203a} Agents & models (or run `{}`), enter where it lives there, or start a new chat on another agent.",
            self.label,
            install_hint(&self.harness)
        )
    }

    fn agent_stderr(&self) -> String {
        match &self.state().agent {
            Some(agent) => last_chars(&agent.stderr_tail(), STDERR_KEPT).to_owned(),
            None => String::new(),
        }
    }

    /// Why the agent stopped, from its exit code and the error in its stderr.
    fn exit_message(&self, exit: AgentExit) -> String {
        let stderr = self.agent_stderr();
        let detail = stderr_summary(&stderr, 6);
        // A missing command's text comes from the shell in the console's code page (localized, and
        // mis-decoded on a Turkish Windows), so the exit code decides.
        if is_command_not_found(exit.code, &stderr) {
            return self.not_found_message("command not found");
        }
        format!(
            "{} stopped with exit code {}{}",
            self.label,
            exit.describe(),
            if detail.is_empty() {
                String::new()
            } else {
                format!(":\n{detail}")
            }
        )
    }

    /// The reason to report when a request to the agent failed. A dying agent closes its output
    /// before it exits, so the JSON-RPC error alone ("The agent closed its output.") says nothing;
    /// once that has happened, wait briefly for the exit and report its code and stderr instead.
    async fn explain_agent_failure(&self, original: String) -> String {
        let (output_closed, agent) = {
            let state = self.state();
            (
                state.peer.as_ref().is_some_and(JsonRpcPeer::output_closed),
                state.agent.clone(),
            )
        };
        let Some(agent) = agent else {
            return original;
        };
        if !output_closed && !agent.exited() {
            return original;
        }
        match tokio::time::timeout(Duration::from_secs(2), agent.wait_exit()).await {
            Ok(exit) => self.exit_message(exit),
            Err(_) => original,
        }
    }

    async fn start_agent(self: Arc<Self>) -> Result<(), String> {
        let spawn = lock(&self.spawn_agent).take();
        let connection: Result<AgentConnection, String> = match spawn {
            Some(spawn) => spawn(&self.agent_command, Path::new(&self.cwd)),
            None => spawn_agent(&self.agent_command, Path::new(&self.cwd), &self.agent_env),
        };
        let connection = connection.map_err(|detail| self.not_found_message(&detail))?;
        let AgentConnection {
            messages,
            lines,
            handle,
        } = connection;
        let handler = Arc::new(BridgeHandler {
            inner: Arc::clone(&self),
        });
        let peer = JsonRpcPeer::start(
            messages,
            lines,
            handler,
            Arc::new(|message| eprintln!("[acp-bridge] {message}")),
        );
        {
            let mut state = self.state();
            state.peer = Some(peer.clone());
            state.agent = Some(Arc::clone(&handle));
        }
        let watcher = Arc::clone(&self);
        tokio::spawn(async move {
            let exit = handle.wait_exit().await;
            watcher.on_agent_exit(exit).await;
        });
        let initialized = peer
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                    "clientInfo": { "name": "ai-bridge", "title": "AI Bridge", "version": BRIDGE_VERSION }
                }),
            )
            .await;
        match initialized {
            Err(error) => Err(self.explain_agent_failure(describe(&error)).await),
            Ok(result) => {
                let mut state = self.state();
                state.agent_info = result
                    .get("agentInfo")
                    .filter(|info| !info.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                state.agent_caps = result
                    .get("agentCapabilities")
                    .filter(|caps| !caps.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                Ok(())
            }
        }
    }

    async fn wait_ready(&self) -> Result<(), String> {
        let mut ready = self.ready.clone();
        loop {
            if let Some(outcome) = ready.borrow_and_update().clone() {
                return outcome;
            }
            if ready.changed().await.is_err() {
                return Err(format!("{} could not be started.", self.label));
            }
        }
    }

    async fn on_agent_exit(self: &Arc<Self>, exit: AgentExit) {
        let (peer, shutting_down, turn_running) = {
            let state = self.state();
            (state.peer.clone(), state.shutting_down, state.turn_running)
        };
        if let Some(peer) = peer {
            peer.close(&format!("{} exited ({}).", self.label, exit.describe()));
        }
        if shutting_down {
            return;
        }
        let stderr = self.agent_stderr();
        let detail = stderr_summary(&stderr, 6);
        // A stopped agent cannot continue the conversation; the backend respawns us on the next
        // message. Exiting non-zero during a turn surfaces the reason.
        let failed = turn_running || exit.code != Some(0);
        if failed {
            let command = self.agent_command.join(" ");
            let message = if is_command_not_found(exit.code, &stderr) {
                self.not_found_message("command not found")
            } else {
                format!(
                    "{} (`{command}`) exited with {}{}",
                    self.label,
                    exit.describe(),
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(":\n{detail}")
                    }
                )
            };
            self.log(&message);
        }
        // Let a turn in flight write its error result before leaving.
        tokio::time::sleep(Duration::from_millis(50)).await;
        self.finish(if failed { 1 } else { 0 }).await;
    }

    async fn finish(self: &Arc<Self>, code: i32) {
        let already = {
            let mut state = self.state();
            let already = state.shutting_down;
            state.shutting_down = true;
            already
        };
        if already && code == 0 {
            self.exit(0).await;
            return;
        }
        let agent = self.state().agent.clone();
        if let Some(agent) = agent {
            agent.kill();
        }
        self.exit(code).await;
    }

    async fn shutdown(self: &Arc<Self>) {
        let pending: Vec<oneshot::Sender<Option<Value>>> = {
            let mut state = self.state();
            if state.shutting_down {
                return;
            }
            state.shutting_down = true;
            state.pending_permissions.drain().map(|(_, w)| w).collect()
        };
        for waiter in pending {
            let _ = waiter.send(None);
        }
        let agent = self.state().agent.clone();
        if let Some(agent) = agent {
            agent.kill();
        }
        self.exit(0).await;
    }

    /// End: everything written so far goes out first.
    async fn exit(&self, code: i32) {
        if self.exited.swap(true, Ordering::SeqCst) {
            return;
        }
        let (flushed, flush) = oneshot::channel();
        if self.state().out.send(OutMsg::Flush(flushed)).is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(2), flush).await;
        }
        if let Some(hook) = &self.exit_hook {
            hook(code);
        }
        if let Some(signal) = lock(&self.exit_signal).take() {
            let _ = signal.send(code);
        }
    }

    // --- Session --------------------------------------------------------------------------------

    async fn ensure_session(self: &Arc<Self>) -> Result<(), String> {
        let mut receiver = {
            let mut state = self.state();
            match &state.session {
                SessionSlot::Open => return Ok(()),
                SessionSlot::Opening(receiver) => receiver.clone(),
                SessionSlot::Closed => {
                    let (sender, receiver) = watch::channel(None);
                    state.session = SessionSlot::Opening(receiver.clone());
                    let opening = Arc::clone(self);
                    tokio::spawn(async move {
                        let outcome = opening.open_session().await;
                        {
                            let mut state = opening.state();
                            state.session = if outcome.is_ok() {
                                SessionSlot::Open
                            } else {
                                SessionSlot::Closed
                            };
                        }
                        let _ = sender.send(Some(outcome));
                    });
                    receiver
                }
            }
        };
        loop {
            if let Some(outcome) = receiver.borrow_and_update().clone() {
                return outcome;
            }
            if receiver.changed().await.is_err() {
                return Err("The session could not be opened.".to_owned());
            }
        }
    }

    async fn open_session(self: &Arc<Self>) -> Result<(), String> {
        self.wait_ready().await?;
        let (peer, previous, caps, load_session) = {
            let state = self.state();
            (
                state.peer.clone().ok_or("The agent is not running.")?,
                state.transcript.agent_session_id().map(str::to_owned),
                state.agent_caps.get("sessionCapabilities").cloned(),
                truthy(state.agent_caps.get("loadSession")),
            )
        };
        let params = json!({ "cwd": self.cwd, "mcpServers": self.mcp_servers });
        let mut result: Option<Value> = None;

        if let Some(previous) = previous {
            let with_session = |mut params: Value| {
                params["sessionId"] = json!(previous);
                params
            };
            let attempt: Result<Option<Value>, RpcFailure> =
                if truthy(caps.as_ref().and_then(|caps| caps.get("resume"))) {
                    peer.request("session/resume", with_session(params.clone()))
                        .await
                        .map(Some)
                } else if load_session {
                    // session/load replays the whole history as updates; the chat already has it.
                    self.state().suppress_updates = true;
                    let loaded = peer
                        .request("session/load", with_session(params.clone()))
                        .await;
                    self.state().suppress_updates = false;
                    loaded.map(Some)
                } else {
                    Ok(None)
                };
            match attempt {
                Ok(Some(value)) if !value.is_null() => {
                    result = Some(value);
                    self.state().agent_session_id = Some(previous);
                }
                Ok(_) => {}
                Err(error) => self.log(&format!(
                    "could not resume {} session {previous}: {}; starting a new one",
                    self.label,
                    describe(&error)
                )),
            }
            if result.is_none() {
                self.log(&format!(
                    "{} keeps no context from the earlier part of this conversation",
                    self.label
                ));
            }
        }

        let result = match result {
            Some(result) => result,
            None => {
                let created = peer
                    .request("session/new", params)
                    .await
                    .map_err(|error| self.session_refused(&error))?;
                self.state().agent_session_id = Some(
                    created
                        .get("sessionId")
                        .map(js_string)
                        .unwrap_or_else(|| "undefined".to_owned()),
                );
                created
            }
        };
        {
            let mut state = self.state();
            state.adopt_config(&result);
            state.initial_model =
                find_option(&state.config_options, "model").and_then(|o| o.current_value.clone());
            state.base_mode_value =
                find_option(&state.config_options, "mode").and_then(|o| o.current_value.clone());
            if !self.no_persistence {
                if let Some(agent_session) = state.agent_session_id.clone() {
                    state.transcript.record_agent_session(&agent_session);
                }
            }
        }
        self.apply_preferences().await;
        Ok(())
    }

    /// Select `value` of the config option `id`; a harness that answers with its new options
    /// replaces ours.
    async fn set_config(&self, id: &str, value: &str) -> Result<(), RpcFailure> {
        let (peer, session_id, current) = {
            let state = self.state();
            let current = state
                .config_options
                .iter()
                .find(|o| o.id == id)
                .and_then(|o| o.current_value.clone());
            (
                state.peer.clone(),
                state.agent_session_id.clone().unwrap_or_default(),
                current,
            )
        };
        if current.as_deref() == Some(value) {
            return Ok(());
        }
        let Some(peer) = peer else {
            return Err(RpcFailure::Closed("The agent is not running.".to_owned()));
        };
        let remember = |state: &mut State| {
            if let Some(option) = state.config_options.iter_mut().find(|o| o.id == id) {
                option.current_value = Some(value.to_owned());
            }
        };
        match id {
            "__model" => {
                peer.request(
                    "session/set_model",
                    json!({ "sessionId": session_id, "modelId": value }),
                )
                .await?;
                remember(&mut self.state());
            }
            "__mode" => {
                peer.request(
                    "session/set_mode",
                    json!({ "sessionId": session_id, "modeId": value }),
                )
                .await?;
                remember(&mut self.state());
            }
            _ => {
                let result = peer
                    .request(
                        "session/set_config_option",
                        json!({ "sessionId": session_id, "configId": id, "value": value }),
                    )
                    .await?;
                let mut state = self.state();
                match result.get("configOptions").and_then(Value::as_array) {
                    Some(list) => state.config_options = config_options(list),
                    None => remember(&mut state),
                }
            }
        }
        Ok(())
    }

    /// Bring the harness session in line with the requested model, effort and mode.
    async fn apply_preferences(&self) {
        self.apply_model().await;
        self.apply_effort().await;
        self.apply_mode().await;
    }

    async fn apply_model(&self) {
        let (option, wanted) = {
            let state = self.state();
            let Some(option) = find_option(&state.config_options, "model").cloned() else {
                return;
            };
            let wanted = match state.requested_model.as_deref() {
                None | Some("") | Some("default") => state.initial_model.clone(),
                Some(requested) => Some(requested.to_owned()),
            };
            (option, wanted)
        };
        let Some(wanted) = wanted.filter(|w| !w.is_empty()) else {
            return;
        };
        if !option.value_names().any(|v| v == wanted) {
            self.log(&format!(
                "{} does not offer model {wanted}; keeping {}",
                self.label,
                option.current_value.as_deref().unwrap_or("undefined")
            ));
            return;
        }
        if let Err(error) = self.set_config(&option.id, &wanted).await {
            self.log(&format!(
                "could not select model {wanted}: {}",
                describe(&error)
            ));
        }
    }

    async fn apply_effort(&self) {
        let (option, value) = {
            let state = self.state();
            let option = find_option(&state.config_options, "thought_level").cloned();
            let value = pick_effort_value(state.effort.as_deref(), option.as_ref());
            (option, value)
        };
        let (Some(option), Some(value)) = (option, value) else {
            return;
        };
        if let Err(error) = self.set_config(&option.id, &value).await {
            self.log(&format!(
                "could not set reasoning effort {value}: {}",
                describe(&error)
            ));
        }
    }

    async fn apply_mode(&self) {
        let (option, value) = {
            let state = self.state();
            let option = find_option(&state.config_options, "mode").cloned();
            let value = pick_mode_value(
                state.mode,
                option.as_ref(),
                state.base_mode_value.as_deref(),
            );
            (option, value)
        };
        let (Some(option), Some(value)) = (option, value) else {
            return;
        };
        if let Err(error) = self.set_config(&option.id, &value).await {
            self.log(&format!(
                "could not switch mode to {value}: {}",
                describe(&error)
            ));
        }
    }

    // --- Input from the backend -----------------------------------------------------------------

    async fn listen_to_backend(self: Arc<Self>, input: Box<dyn AsyncRead + Send + Unpin>) {
        let mut reader = BufReader::new(input);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&buffer).into_owned();
            let line = text.trim();
            if line.is_empty() {
                continue;
            }
            let message: Value = match serde_json::from_str(line) {
                Ok(message) => message,
                Err(_) => {
                    self.log(&format!(
                        "ignoring non-JSON input: {}",
                        line.chars().take(120).collect::<String>()
                    ));
                    continue;
                }
            };
            // One message at a time, in the order they arrived (`stdinChain`).
            self.on_backend_message(message).await;
        }
        self.shutdown().await;
    }

    async fn on_backend_message(self: &Arc<Self>, message: Value) {
        match message.get("type").and_then(Value::as_str) {
            Some("user") => self.on_user_message(&message),
            Some("control_request") => self.on_control_request(&message).await,
            Some("control_response") => self.on_control_response(&message),
            _ => {}
        }
    }

    fn on_user_message(self: &Arc<Self>, message: &Value) {
        let content = message
            .get("message")
            .and_then(|m| m.get("content"))
            .cloned()
            .unwrap_or(Value::Null);
        // A bare tool_result is the legacy permission path; harnesses never ask that way.
        if let Some(blocks) = content.as_array() {
            if blocks
                .iter()
                .all(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
            {
                return;
            }
        }
        let start = self.state().enqueue_prompt(QueuedPrompt {
            content,
            uuid: message
                .get("uuid")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
        if start {
            let running = Arc::clone(self);
            tokio::spawn(async move { running.run_turns().await });
        }
    }

    fn respond(&self, request_id: &str, response: Value) {
        self.state().emit(json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": request_id, "response": response }
        }));
    }

    fn respond_error(&self, request_id: &str, error: &str) {
        self.state().emit(json!({
            "type": "control_response",
            "response": { "subtype": "error", "request_id": request_id, "error": error }
        }));
    }

    async fn on_control_request(self: &Arc<Self>, message: &Value) {
        let request_id = message.get("request_id").map(js_string).unwrap_or_default();
        let request = message.get("request").cloned().unwrap_or_else(|| json!({}));
        match request.get("subtype").and_then(Value::as_str) {
            Some("initialize") => match self.catalog().await {
                Ok(catalog) => self.respond(&request_id, catalog),
                Err(error) => self.respond_error(&request_id, &error),
            },
            Some("interrupt") => {
                self.state().interrupt();
                self.respond(&request_id, json!({}));
            }
            Some("set_model") => {
                let has_session = {
                    let mut state = self.state();
                    state.requested_model = request
                        .get("model")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    state.agent_session_id.is_some()
                };
                if has_session {
                    self.apply_model().await;
                    self.apply_effort().await;
                }
                self.respond(&request_id, json!({}));
            }
            Some("set_permission_mode") => {
                let has_session = {
                    let mut state = self.state();
                    state.mode = normalize_mode(request.get("mode").and_then(Value::as_str));
                    state.agent_session_id.is_some()
                };
                if has_session {
                    self.apply_mode().await;
                }
                self.respond(&request_id, json!({}));
                let state = self.state();
                state.emit(json!({
                    "type": "system", "subtype": "status",
                    "permissionMode": state.reported_mode().as_str(),
                    "session_id": state.session_id, "uuid": new_uuid()
                }));
            }
            other => {
                let shown = match request.get("subtype") {
                    Some(value) => js_string(value),
                    None => other.unwrap_or("undefined").to_owned(),
                };
                self.respond_error(
                    &request_id,
                    &format!("{} does not support \"{shown}\".", self.label),
                );
            }
        }
    }

    fn on_control_response(&self, message: &Value) {
        let response = message
            .get("response")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let request_id = response
            .get("request_id")
            .map(js_string)
            .unwrap_or_default();
        let Some(waiter) = self.state().pending_permissions.remove(&request_id) else {
            return;
        };
        let answer = if response.get("subtype").and_then(Value::as_str) == Some("success") {
            response
                .get("response")
                .filter(|r| !r.is_null())
                .cloned()
                .unwrap_or_else(|| json!({}))
        } else {
            json!({
                "behavior": "deny",
                "message": response.get("error").filter(|e| !e.is_null()).map(js_string).unwrap_or_default()
            })
        };
        let _ = waiter.send(Some(answer));
    }

    /// The `initialize` answer: the same catalogue shape the Claude CLI returns.
    async fn catalog(self: &Arc<Self>) -> Result<Value, String> {
        self.ensure_session().await?;
        // Commands arrive as an update right after the session opens.
        for _ in 0..6 {
            if !self.state().commands.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let catalog = {
            let state = self.state();
            json!({
                "commands": state.commands.iter().map(|c| json!({
                    "name": c.name,
                    "description": c.description.clone().unwrap_or_default(),
                    "argumentHint": c.hint.clone().unwrap_or_default()
                })).collect::<Vec<_>>(),
                "agents": [],
                "output_style": "default",
                "available_output_styles": ["default"],
                "models": picker_models(&state.config_options, &state.label),
                "account": {},
                "pid": std::process::id(),
                "harness": state.harness,
                "harness_agent": state.agent_info
            })
        };
        if self.no_persistence {
            self.discard_probe_session().await;
        }
        Ok(catalog)
    }

    /// A catalogue probe must not leave an empty conversation in the harness's history.
    async fn discard_probe_session(&self) {
        let (peer, session_id, method) = {
            let state = self.state();
            let caps = state.agent_caps.get("sessionCapabilities");
            let method = if truthy(caps.and_then(|c| c.get("delete"))) {
                Some("session/delete")
            } else if truthy(caps.and_then(|c| c.get("close"))) {
                Some("session/close")
            } else {
                None
            };
            (state.peer.clone(), state.agent_session_id.clone(), method)
        };
        let (Some(method), Some(session_id), Some(peer)) = (method, session_id, peer) else {
            return;
        };
        // Best effort.
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            peer.request(method, json!({ "sessionId": session_id })),
        )
        .await;
    }

    // --- Turns ----------------------------------------------------------------------------------

    async fn run_turns(self: Arc<Self>) {
        // Looking at the queue and giving up the right to run turns are one step under one lock
        // (`State::next_turn_or_finish`): a prompt that arrives between the two would otherwise
        // find a runner that is about to leave and start none of its own.
        while self.state().next_turn_or_finish() {
            self.run_turn().await;
        }
    }

    /// One user turn. Messages that arrive while the harness is working (steering) are held and
    /// sent as the next prompt of the same turn, the moment the harness finishes, acknowledged
    /// with a replay exactly as the CLI does, and closed with a single `result`.
    async fn run_turn(self: &Arc<Self>) {
        let mut stop_reason = "end_turn".to_owned();
        let mut failure: Option<String> = None;
        let mut api_error: Option<HarnessApiError> = None;
        let mut prompt_usage = json!({});
        // A `/compact` the harness offers is confirmed as the CLI confirms its own, which is what
        // automatic recovery waits for before it sends anything else.
        let mut compacting = false;
        let tokens_before = self.state().usage.used.clone().unwrap_or(json!(0));
        if let Err(error) = self.ensure_session().await {
            {
                let mut state = self.state();
                state.queue.clear();
                state.stopped_while_opening = 0;
                state.turn = Some(TurnState::new());
            }
            let explained = self.explain_agent_failure(error).await;
            let mut state = self.state();
            let label = state.label.clone();
            state.emit_error(&format!("{label} could not open a session: {explained}"));
            state.emit_result("error", true, &json!({}), None);
            state.turn = None;
            return;
        }
        let stopped = {
            let mut state = self.state();
            let stopped = state.stopped_while_opening;
            state.stopped_while_opening = 0;
            state.turn = Some(TurnState::new());
            if stopped > 0 {
                state.turn().cancelled = true;
            }
            state.emit_init();
            stopped
        };
        let mut first = true;
        loop {
            let batch: Vec<QueuedPrompt> = {
                let mut state = self.state();
                if state.queue.is_empty() {
                    break;
                }
                let take = if first && stopped > 0 {
                    stopped
                } else {
                    state.queue.len()
                }
                .min(state.queue.len());
                let batch: Vec<QueuedPrompt> = state.queue.drain(..take).collect();
                if first {
                    compacting = batch.len() == 1
                        && is_command_prompt(&batch[0].content, "compact")
                        && state
                            .commands
                            .iter()
                            .any(|command| command.name == "compact");
                }
                batch
            };
            let mut prompts = Vec::new();
            for queued in &batch {
                {
                    let mut state = self.state();
                    if !first || queued.uuid.is_some() {
                        // A steering message is consumed here; the replay is the CLI's
                        // acknowledgement.
                        state.emit(json!({
                            "type": "user", "isReplay": true,
                            "uuid": queued.uuid.clone().unwrap_or_else(new_uuid),
                            "session_id": state.session_id,
                            "message": { "role": "user", "content": queued.content },
                            "parent_tool_use_id": null
                        }));
                    }
                    let mut fields = vec![
                        ("type", json!("user")),
                        (
                            "message",
                            json!({ "role": "user", "content": queued.content }),
                        ),
                        ("permissionMode", json!(state.reported_mode().as_str())),
                    ];
                    if let Some(uuid) = &queued.uuid {
                        fields.push(("uuid", json!(uuid)));
                    }
                    state.transcript.record(entry_of(fields));
                }
                let described = self.describe_images_for_model(&queued.content).await;
                let accepts = self.state().accepts_images();
                prompts.push(to_acp_prompt(&described, accepts));
            }
            first = false;
            // Stopped before the prompt left, while the session was opening or the images were
            // being described. Like the CLI, keep the prompt in the transcript but never send it.
            let (cancelled, peer, session_id) = {
                let state = self.state();
                (
                    state.turn.as_ref().is_some_and(|t| t.cancelled),
                    state.peer.clone(),
                    state.agent_session_id.clone(),
                )
            };
            if cancelled {
                stop_reason = "cancelled".to_owned();
                break;
            }
            let Some(peer) = peer else {
                failure = Some("The agent is not running.".to_owned());
                break;
            };
            let response = peer
                .request(
                    "session/prompt",
                    json!({ "sessionId": session_id, "prompt": join_prompts(prompts) }),
                )
                .await;
            match response {
                Ok(response) => {
                    stop_reason = response
                        .get("stopReason")
                        .filter(|r| !r.is_null())
                        .map(js_string)
                        .unwrap_or_else(|| "end_turn".to_owned());
                    prompt_usage = response
                        .get("usage")
                        .filter(|u| !u.is_null())
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                }
                Err(error) => {
                    failure = Some(describe(&error));
                    if let RpcFailure::Rpc(rpc) = &error {
                        api_error = harness_api_error(rpc, &self.label);
                    }
                    break;
                }
            }
            let mut state = self.state();
            state.close_open_block();
            if stop_reason == "cancelled" || state.turn.as_ref().is_some_and(|t| t.cancelled) {
                break;
            }
        }

        let mut state = self.state();
        state.close_open_block();
        let cancelled =
            state.turn.as_ref().is_some_and(|t| t.cancelled) || stop_reason == "cancelled";
        state.settle_open_tools(cancelled);
        state.finish_message(if stop_reason == "max_tokens" {
            "max_tokens"
        } else {
            "end_turn"
        });
        if cancelled {
            let message = json!({ "role": "user", "content": [{ "type": "text", "text": "[Request interrupted by user]" }] });
            let entry = state.transcript.record(entry_of(vec![
                ("type", json!("user")),
                ("message", message.clone()),
            ]));
            let session = json!(state.session_id);
            state.emit(live_event(
                &entry,
                vec![
                    ("type", json!("user")),
                    ("message", message),
                    ("session_id", session),
                    ("parent_tool_use_id", Value::Null),
                ],
            ));
        }
        if let Some(api_error) = &api_error {
            state.emit_api_error(api_error);
        } else if let Some(failure) = &failure {
            let label = state.label.clone();
            state.emit_error(&format!("{label}: {failure}"));
            state.finish_message("end_turn");
        }
        let cancelled =
            state.turn.as_ref().is_some_and(|t| t.cancelled) || stop_reason == "cancelled";
        if compacting && failure.is_none() && !cancelled {
            state.emit_compact_boundary(&tokens_before);
        }
        let is_error = failure.is_some() || stop_reason == "refusal";
        let result_stop = if failure.is_some() {
            "error"
        } else {
            stop_reason.as_str()
        };
        state.emit_result(
            result_stop,
            is_error,
            &prompt_usage,
            api_error.as_ref().map(|failure| failure.text.as_str()),
        );
        state.turn = None;
    }

    /// The backend already describes images for a text-only model it knows of, but before the
    /// first turn it may not know which model the harness runs. Here the model is certain, so any
    /// image still in a message for such a model becomes its description; the harness never sees
    /// an image block it would fail on.
    async fn describe_images_for_model(&self, content: &Value) -> Value {
        let Some(blocks) = content.as_array() else {
            return content.clone();
        };
        let is_image = |block: &Value| block.get("type").and_then(Value::as_str) == Some("image");
        if !blocks.iter().any(is_image) {
            return content.clone();
        }
        let (models, model) = {
            let state = self.state();
            (state.text_only.clone(), state.current_model())
        };
        if !is_text_only_model(&models, &[model.as_str()]) {
            return content.clone();
        }
        let is_base64 = |block: &Value| {
            block
                .get("source")
                .and_then(|s| s.get("type"))
                .and_then(Value::as_str)
                == Some("base64")
        };
        let images: Vec<ImageAttachment> = blocks
            .iter()
            .filter(|block| is_image(block) && is_base64(block))
            .filter_map(|block| {
                let source = block.get("source")?;
                Some(ImageAttachment {
                    file_name: "image".to_owned(),
                    mime_type: source
                        .get("media_type")
                        .filter(|m| !m.is_null())
                        .map(js_string)
                        .unwrap_or_else(|| "image/png".to_owned()),
                    base64: source.get("data")?.as_str()?.to_owned(),
                })
            })
            .collect();
        let described = match &self.describe_images {
            Some(describe) => describe(images).await,
            None => summarize_images(&images, &SummaryOptions::default()).await,
        };
        let summaries = match described {
            Ok(summaries) => summaries,
            Err(error) => {
                self.log(&format!("could not describe images: {error}"));
                Vec::new()
            }
        };
        let mut next = 0;
        Value::Array(
            blocks
                .iter()
                .map(|block| {
                    if !is_image(block) {
                        return block.clone();
                    }
                    let summary = if is_base64(block) {
                        let summary = summaries.get(next);
                        next += 1;
                        summary
                    } else {
                        None
                    };
                    json!({
                        "type": "text",
                        "text": summary.map(String::as_str).unwrap_or(
                            "[An attached image was left out: the current model does not read images.]")
                    })
                })
                .collect(),
        )
    }

    // --- Permissions ----------------------------------------------------------------------------

    /// A harness asking to run a tool becomes the CLI's `can_use_tool` request, so the chat's own
    /// permission prompt answers it.
    async fn request_permission(self: &Arc<Self>, params: Value) -> Value {
        let options: Vec<Value> = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let tool_call = params.get("toolCall").and_then(Value::as_object).cloned();
        let (answer, state_at) = {
            let mut state = self.state();
            let Some(tool_call) = tool_call.filter(|c| truthy(c.get("toolCallId"))) else {
                return choose(&options, "reject_once");
            };
            if state.turn.is_none() {
                return choose(&options, "reject_once");
            }
            let at = state.tool_state(&tool_call);
            if !state.turn().tools[at].emitted {
                state.emit_tool_use(at);
            }
            let asked_for = (state.turn().serial, state.turn().tools[at].id.clone());
            let kind = state.turn().tools[at]
                .call
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if state.mode == ClaudeMode::BypassPermissions
                || (state.mode == ClaudeMode::AcceptEdits && kind.as_deref() == Some("edit"))
            {
                return choose(&options, "allow_once");
            }
            let request_id = format!("acp_{}", new_uuid());
            let (waiter, answer) = oneshot::channel();
            state.pending_permissions.insert(request_id.clone(), waiter);
            let tool = &state.turn().tools[at];
            let mut request = Map::new();
            request.insert("subtype".into(), json!("can_use_tool"));
            request.insert("tool_name".into(), json!(tool.name));
            request.insert("input".into(), tool.input.clone());
            request.insert(
                "tool_use_id".into(),
                tool.call.get("toolCallId").cloned().unwrap_or(Value::Null),
            );
            if let Some(title) = tool
                .call
                .get("title")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                request.insert("title".into(), json!(title));
            }
            let event = json!({ "type": "control_request", "request_id": request_id, "request": Value::Object(request) });
            state.emit(event);
            (answer, asked_for)
        };
        let (turn_serial, tool_id) = state_at;
        let response = match answer.await {
            Ok(Some(response)) => response,
            _ => return json!({ "outcome": { "outcome": "cancelled" } }),
        };
        if response.get("behavior").and_then(Value::as_str) == Some("allow") {
            let updated = response.get("updatedInput").filter(|u| u.is_object());
            let current_input = self
                .state()
                .tool_of_turn(turn_serial, &tool_id)
                .map(|tool| tool.input.clone());
            if let (Some(updated), Some(current)) = (updated, current_input) {
                let has_fields = updated.as_object().is_some_and(|o| !o.is_empty());
                if has_fields && !same_json(updated, &current) {
                    // ACP has no way to hand back an amended call. Writing the whole proposal
                    // after the user kept only part of it would write what they refused.
                    let note = build_user_declined_content(Some(&format!(
                        "{} can only apply a change exactly as proposed, so the partly accepted change was not applied. Ask for the narrower change instead.",
                        self.label
                    )));
                    if let Some(tool) = self.state().tool_of_turn(turn_serial, &tool_id) {
                        tool.decline_note = Some(note);
                    }
                    return choose(&options, "reject_once");
                }
            }
            let always = response
                .get("updatedPermissions")
                .and_then(Value::as_array)
                .is_some_and(|permissions| !permissions.is_empty());
            return choose(&options, if always { "allow_always" } else { "allow_once" });
        }
        if let Some(message) = response
            .get("message")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        {
            if let Some(tool) = self.state().tool_of_turn(turn_serial, &tool_id) {
                tool.decline_note = Some(message.to_owned());
            }
        }
        choose(&options, "reject_once")
    }
}

impl State {
    /// Read config from a `session/new|load|resume` result.
    fn adopt_config(&mut self, result: &Value) {
        if let Some(list) = result.get("configOptions").and_then(Value::as_array) {
            self.config_options = config_options(list);
            return;
        }
        // Older agents expose models and modes as separate lists instead.
        let mut synthesized = Vec::new();
        let describe_entry = |entry: &Value, id_key: &str| -> Option<ConfigOptionValue> {
            Some(ConfigOptionValue {
                value: entry.get(id_key)?.as_str()?.to_owned(),
                name: entry.get("name").and_then(Value::as_str).map(str::to_owned),
                description: entry
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        };
        if let Some(models) = result
            .get("models")
            .and_then(|m| m.get("availableModels"))
            .and_then(Value::as_array)
        {
            synthesized.push(ConfigOption {
                id: "__model".to_owned(),
                category: Some("model".to_owned()),
                current_value: result
                    .get("models")
                    .and_then(|m| m.get("currentModelId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                values: models
                    .iter()
                    .filter_map(|m| describe_entry(m, "modelId"))
                    .collect(),
            });
        }
        if let Some(modes) = result
            .get("modes")
            .and_then(|m| m.get("availableModes"))
            .and_then(Value::as_array)
        {
            synthesized.push(ConfigOption {
                id: "__mode".to_owned(),
                category: Some("mode".to_owned()),
                current_value: result
                    .get("modes")
                    .and_then(|m| m.get("currentModeId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                values: modes
                    .iter()
                    .filter_map(|m| describe_entry(m, "id"))
                    .collect(),
            });
        }
        if !synthesized.is_empty() {
            self.config_options = synthesized;
        }
    }
}

struct BridgeHandler {
    inner: Arc<Inner>,
}

#[async_trait]
impl PeerHandler for BridgeHandler {
    async fn on_request(&self, method: &str, params: Value) -> Result<Value, RpcFailure> {
        if method == "session/request_permission" {
            return Ok(self.inner.request_permission(params).await);
        }
        // The bridge declares no fs or terminal capability, so a conforming agent never asks.
        Err(RpcFailure::Rpc(RpcError {
            code: METHOD_NOT_FOUND,
            message: format!("{method} is not supported by this client"),
            data: None,
        }))
    }

    fn on_notification(&self, method: &str, params: &Value) {
        self.inner.state().on_agent_notification(method, params);
    }
}

#[cfg(test)]
mod tests;
