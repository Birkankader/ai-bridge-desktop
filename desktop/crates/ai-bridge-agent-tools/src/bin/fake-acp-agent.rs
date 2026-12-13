//! `fake-acp-agent`: a stand-in for a third-party ACP harness (`opencode acp`, `dsh --profile acp`,
//! `codex-acp`),
//! for tests that must not start a real one, reach a network or need Node. The tests point the
//! `harnessPaths` setting (or `AI_BRIDGE_HARNESS_COMMAND`) at it.
//!
//! It speaks the Agent Client Protocol on stdio the way the bridge needs, and nothing more:
//!
//! * `--version` anywhere in the arguments prints `9.9.9 (fake ACP agent)` and exits 0;
//! * `initialize` answers the capabilities (images, `session/delete`);
//! * `session/new` answers a session id `fake-<n>` with a model and a mode option;
//! * `session/prompt` streams `echo: <the prompt's text>` in two chunks and ends the turn. A prompt
//!   that starts with `tool:` makes it call a `bash` tool with the rest as the command, ask the
//!   client's permission through `session/request_permission`, wait for the answer, and report the
//!   call completed (allowed) or failed (refused);
//! * `session/delete` answers `{}`; every other request answers `{}`.
//!
//! What it saw is appended, one JSON line per event, to `<working directory>/.fake-acp/record.jsonl`
//! (the working directory is the project, so each test project is its own fake): `{"event":"start",
//! "pid","argv","cwd","env"}` once, then `{"event":"request"|"notification","method","params"}` for
//! each message. `env` holds the `AI_BRIDGE_*`, `OPENCODE_*`, `INITIAL_AGENT_MODE` and
//! `CLAUDE_CONFIG_DIR` variables.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

fn record_file() -> Option<PathBuf> {
    let dir = std::env::current_dir().ok()?.join(".fake-acp");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("record.jsonl"))
}

fn record(value: &Value) {
    if let Some(file) = record_file() {
        if let Ok(mut out) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
        {
            let _ = writeln!(out, "{value}");
        }
    }
}

fn send(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn prompt_text(params: &Value) -> String {
    params["prompt"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

fn update(session: &str, update: Value) {
    send(&json!({ "jsonrpc": "2.0", "method": "session/update",
        "params": { "sessionId": session, "update": update } }));
}

fn chunk(session: &str, text: &str) {
    update(
        session,
        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }),
    );
}

/// The tool call of a `tool:` prompt: ask permission, wait for the answer on stdin.
fn run_tool(session: &str, command: &str, lines: &mut impl Iterator<Item = String>) {
    update(
        session,
        json!({ "sessionUpdate": "tool_call", "toolCallId": "call-1", "title": "bash",
            "kind": "execute", "status": "pending", "rawInput": { "command": command } }),
    );
    send(
        &json!({ "jsonrpc": "2.0", "id": 900, "method": "session/request_permission",
        "params": { "sessionId": session, "toolCall": { "toolCallId": "call-1", "kind": "execute", "title": "bash" },
            "options": [
                { "optionId": "once", "name": "Allow", "kind": "allow_once" },
                { "optionId": "no", "name": "Reject", "kind": "reject_once" }
            ] } }),
    );
    let mut allowed = false;
    for line in lines.by_ref() {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message["id"] == 900 && message.get("method").is_none() {
            record(&json!({ "event": "permission", "answer": message["result"] }));
            allowed = message["result"]["outcome"]["optionId"] == "once";
            break;
        }
    }
    if allowed {
        update(
            session,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed",
                "content": [{ "type": "content", "content": { "type": "text", "text": format!("ran: {command}") } }] }),
        );
    } else {
        update(
            session,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "failed" }),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("9.9.9 (fake ACP agent)");
        return;
    }
    let env: serde_json::Map<String, Value> = std::env::vars()
        .filter(|(name, _)| {
            name.starts_with("AI_BRIDGE_")
                || name.starts_with("OPENCODE_")
                || name == "INITIAL_AGENT_MODE"
                || name == "CLAUDE_CONFIG_DIR"
        })
        .map(|(name, value)| (name, Value::String(value)))
        .collect();
    record(&json!({
        "event": "start", "pid": std::process::id(), "argv": args,
        "cwd": std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        "env": env
    }));

    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines().map_while(Result::ok);
    let mut sessions = 0;
    while let Some(line) = lines.next() {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(method) = message["method"].as_str().map(str::to_owned) else {
            continue;
        };
        let params = message["params"].clone();
        let id = message.get("id").cloned();
        record(&json!({
            "event": if id.is_some() { "request" } else { "notification" },
            "method": method, "params": params
        }));
        let Some(id) = id else { continue };
        let result = match method.as_str() {
            "initialize" => json!({
                "protocolVersion": 1,
                "agentInfo": { "name": "fake-acp-agent", "version": "0.0.1" },
                "agentCapabilities": {
                    "loadSession": false,
                    "promptCapabilities": { "image": true },
                    "sessionCapabilities": { "delete": {} }
                }
            }),
            "session/new" => {
                sessions += 1;
                json!({
                    "sessionId": format!("fake-{sessions}"),
                    "configOptions": [
                        { "id": "model", "category": "model", "type": "select", "currentValue": "fake/model-a",
                          "options": [{ "value": "fake/model-a", "name": "Model A" }, { "value": "fake/model-b", "name": "Model B" }] },
                        { "id": "mode", "category": "mode", "type": "select", "currentValue": "build",
                          "options": [{ "value": "build", "name": "Build" }, { "value": "plan", "name": "Plan" }] }
                    ]
                })
            }
            "session/prompt" => {
                let session = params["sessionId"].as_str().unwrap_or("fake-1").to_owned();
                let text = prompt_text(&params);
                if let Some(command) = text.strip_prefix("tool:") {
                    run_tool(&session, command.trim(), &mut lines);
                } else {
                    chunk(&session, "echo: ");
                    chunk(&session, &text);
                }
                json!({ "stopReason": "end_turn", "usage": { "inputTokens": 3, "outputTokens": 2 } })
            }
            _ => json!({}),
        };
        send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }
}
