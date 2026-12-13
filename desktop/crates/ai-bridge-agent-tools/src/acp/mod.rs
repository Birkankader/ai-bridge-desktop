//! `ai-bridge-agent-tools acp-bridge --harness <id> [claude flags...]`: runs a third-party agent
//! over the Agent Client Protocol while speaking the Claude CLI's stream-json protocol on stdio.
//!
//! Ports `backend/src/agent-tools/main.ts` (the `acp-bridge` subcommand) and `agent-tools/acp/*`:
//!
//! | Module | Ports |
//! |---|---|
//! | [`bridge`] | `acp/bridge.ts`: the stream-json side, the turns, the permission flow |
//! | [`translate`] | `acp/translate.ts`: ACP <-> Claude vocabulary, pure |
//! | [`json_rpc`] | `acp/json-rpc.ts`: the JSON-RPC 2.0 peer |
//! | [`transcript`] | `acp/transcript.ts`: the conversation record (`~/.ai-bridge/harness-sessions`) |
//! | [`agent`] | the `spawn` of `bridge.ts`, on the supervised funnel of the core |
//!
//! The environment the app hands the bridge:
//!
//! * `AI_BRIDGE_HARNESS_COMMAND`: a JSON array, the command that serves the harness over ACP stdio
//!   (the app puts the one it found there; a user may set it for a harness installed off PATH);
//! * `AI_BRIDGE_HARNESS_MODEL`: the model, which cannot survive a Windows command line as an
//!   argument (DeepSeek Harness's ids are JSON);
//! * `AI_BRIDGE_MCP_SERVERS`: the app's own MCP servers to hand the harness session, as
//!   `[{name, command, args}]`;
//! * `AI_BRIDGE_TEXT_ONLY_MODELS`: the `textOnlyModels` setting, as a JSON list.

pub mod agent;
pub mod bridge;
pub mod json_rpc;
pub mod transcript;
pub mod translate;

use ai_bridge_core::harness::launch::{HARNESS_MODEL_ENV, MCP_SERVERS_ENV};
use ai_bridge_core::harness::locator::{parse_command_override, HARNESS_COMMAND_ENV};
use ai_bridge_core::harness::{acp_command, is_acp_harness};
use ai_bridge_core::paths::Paths;
use bridge::{AcpBridge, BridgeOptions};
use serde_json::{json, Value};
use translate::{harness_agent_env, harness_agent_env_var, parse_bridge_args};

/// The environment variable of the `textOnlyModels` list.
pub const TEXT_ONLY_MODELS_ENV: &str = "AI_BRIDGE_TEXT_ONLY_MODELS";

fn env_text(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// The command that serves the harness over ACP stdio: the override for a harness installed off
/// PATH (`["C:/tools/opencode.exe","acp"]`), else the documented one (`harnessCommand`).
fn harness_command(harness: &str) -> Vec<String> {
    if let Some(raw) = env_text(HARNESS_COMMAND_ENV) {
        match parse_command_override(&raw) {
            Some(command) => return command,
            None => eprintln!("[acp-bridge] ignoring malformed {HARNESS_COMMAND_ENV}"),
        }
    }
    acp_command(harness)
        .iter()
        .map(|part| (*part).to_owned())
        .collect()
}

/// MCP servers the backend asks us to hand the harness session, in ACP's `McpServer` (stdio) shape:
/// the app's computer-use and web servers (`sessionMcpServers`).
fn session_mcp_servers() -> Vec<Value> {
    let Some(raw) = env_text(MCP_SERVERS_ENV) else {
        return Vec::new();
    };
    let servers = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|parsed| parsed.as_array().cloned());
    match servers {
        Some(servers) => servers
            .iter()
            .map(|server| {
                let field = |key: &str| server.get(key).cloned().unwrap_or(Value::Null);
                json!({ "name": field("name"), "command": field("command"), "args": field("args"), "env": [] })
            })
            .collect(),
        None => {
            eprintln!("[acp-bridge] ignoring malformed {MCP_SERVERS_ENV}");
            Vec::new()
        }
    }
}

/// The `textOnlyModels` setting the backend passes along (a JSON list), or none.
fn text_only_models() -> Value {
    let Some(raw) = env_text(TEXT_ONLY_MODELS_ENV) else {
        return Value::Null;
    };
    serde_json::from_str(&raw).unwrap_or_else(|_| {
        eprintln!("[acp-bridge] ignoring malformed {TEXT_ONLY_MODELS_ENV}");
        Value::Null
    })
}

/// Run the bridge: `args` are what follows `acp-bridge` on the command line. Returns the exit code.
pub async fn run(args: &[String]) -> i32 {
    // The core logs through `tracing` (the agent's stderr, a line that is not JSON); the bridge's
    // own stderr is where the app reads diagnostics.
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .try_init();

    let harness = args
        .iter()
        .position(|arg| arg == "--harness")
        .and_then(|at| args.get(at + 1));
    let Some(harness) = harness.filter(|harness| is_acp_harness(harness)) else {
        let shown = args
            .iter()
            .position(|arg| arg == "--harness")
            .and_then(|at| args.get(at + 1))
            .map_or("undefined", String::as_str);
        eprintln!("[acp-bridge] unknown harness: {shown}");
        return 2;
    };
    let Some(paths) = Paths::from_env() else {
        eprintln!("[acp-bridge] no home directory");
        return 1;
    };
    let cwd = match std::env::current_dir() {
        Ok(dir) => dir.to_string_lossy().into_owned(),
        Err(error) => {
            eprintln!("[acp-bridge] no working directory: {error}");
            return 1;
        }
    };
    // This process exists only for the bridge, so the agent gets what the harness needs to ask
    // before it acts on top of the environment it inherits.
    let existing = harness_agent_env_var(harness).and_then(env_text);
    let agent_env = harness_agent_env(harness, existing.as_deref());
    let mut options = BridgeOptions::new(harness, harness_command(harness), &cwd, paths);
    options.args = parse_bridge_args(args, env_text(HARNESS_MODEL_ENV).as_deref());
    options.mcp_servers = session_mcp_servers();
    options.text_only_models = text_only_models();
    options.agent_env = agent_env;
    let bridge = AcpBridge::start(
        options,
        Box::new(tokio::io::stdin()),
        Box::new(tokio::io::stdout()),
    );
    // The agent is in a process group of its own, so the signal that stops this process does not
    // reach it: stop it here, and again whichever way this ends (it is a no-op when it is gone).
    let code = tokio::select! {
        code = bridge.wait() => code,
        () = crate::stop::stop_requested() => {
            bridge.stop().await;
            0
        }
    };
    bridge.kill_agent();
    code
}
