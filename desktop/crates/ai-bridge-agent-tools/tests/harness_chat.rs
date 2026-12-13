//! A chat on a third-party harness, end to end: the app's real services and router, the real
//! `ai-bridge-agent-tools acp-bridge` process the chat driver starts in place of `claude`, and a fake
//! ACP agent (`src/bin/fake-acp-agent.rs`) behind it. No real `claude`, no real harness, no network.
//!
//! The rig writes the GLOBAL `settings.js` of a temporary home: `cliPath` names a program that does
//! not exist (a harness chat never starts `claude`, and the guard below refuses to go on should one
//! be about to), `env.CLAUDE_CONFIG_DIR` a folder of the test, `harnessPaths` the fake agent. Every
//! variable that configures or authenticates the Claude CLI is removed from the test process first.

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, MessageType, Paths, Router, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FAKE_ACP: &str = env!("CARGO_BIN_EXE_fake-acp-agent");
const AGENT_TOOLS: &str = env!("CARGO_BIN_EXE_ai-bridge-agent-tools");
const PATIENCE: Duration = Duration::from_secs(30);

fn is_claude_credential(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("CLAUDE_") || name.starts_with("ANTHROPIC_") || name.contains("OAUTH")
}

/// Once, before any rig: no Claude configuration or credentials of the parent in this process, no
/// harness override, and the helper program is the one just built.
fn isolate_process_environment() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let names: Vec<String> = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| {
                is_claude_credential(name)
                    || matches!(
                        name.as_str(),
                        "AI_BRIDGE_HARNESS_COMMAND"
                            | "AI_BRIDGE_MCP_SERVERS"
                            | "AI_BRIDGE_TEXT_ONLY_MODELS"
                            | "AI_BRIDGE_HARNESS_MODEL"
                            | "OPENCODE_CONFIG_CONTENT"
                            | "INITIAL_AGENT_MODE"
                    )
            })
            .collect();
        for name in names {
            std::env::remove_var(name);
        }
        std::env::set_var("AI_BRIDGE_AGENT_TOOLS", AGENT_TOOLS);
    });
}

#[derive(Default)]
struct QuietHost;

#[async_trait]
impl Host for QuietHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        Ok(())
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn watch_file(&self, _: PathBuf, _: FileChanged) -> HostResult<WatchHandle> {
        Ok(WatchHandle::inert())
    }
    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_url(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        Ok(vec![])
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn show_notification(&self, _: &str, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
}

/// One push: `window` is the window it went to, `None` for a broadcast.
#[derive(Clone)]
struct Entry {
    window: Option<String>,
    envelope: Envelope,
}

impl Entry {
    fn payload(&self) -> Value {
        self.envelope.payload.clone().unwrap_or(Value::Null)
    }
}

#[derive(Default)]
struct Recorder {
    entries: Mutex<Vec<Entry>>,
}

impl Sink for Recorder {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.entries.lock().unwrap().push(Entry {
            window: Some(connection.to_owned()),
            envelope,
        });
        Ok(())
    }

    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.entries.lock().unwrap().push(Entry {
            window: None,
            envelope,
        });
        Ok(())
    }
}

impl Recorder {
    fn entries(&self) -> Vec<Entry> {
        self.entries.lock().unwrap().clone()
    }

    /// The CLI events `window` received, as the values the CLI (here, the bridge) printed.
    fn cli_events(&self, window: &str) -> Vec<Value> {
        self.entries()
            .into_iter()
            .filter(|e| {
                e.envelope.kind == MessageType::CLI_EVENT.as_str()
                    && (e.window.is_none() || e.window.as_deref() == Some(window))
            })
            .map(|e| e.payload())
            .collect()
    }

    async fn wait_for_cli_event(
        &self,
        window: &str,
        what: &str,
        predicate: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(found) = self.cli_events(window).into_iter().find(|e| predicate(e)) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}; saw {:?}",
                self.cli_events(window)
                    .iter()
                    .map(|e| e["type"].as_str().unwrap_or("?").to_owned())
                    .collect::<Vec<_>>()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

struct Rig {
    dir: tempfile::TempDir,
    paths: Paths,
    services: Arc<Services>,
    router: Arc<Router>,
    recorder: Arc<Recorder>,
    next_request: Mutex<u32>,
}

impl Rig {
    /// A rig whose global settings also hold `extra` (the body of the settings object, after a
    /// comma).
    fn new(extra: &str) -> Self {
        Self::on("opencode", extra)
    }

    /// A rig whose new chats run on `harness`; every ACP harness is found as the fake agent.
    fn on(harness: &str, extra: &str) -> Self {
        isolate_process_environment();
        let dir = tempfile::tempdir().expect("temp dir");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths::new(&home);
        let recorder = Arc::new(Recorder::default());
        let services = Services::with_chat_config(
            paths.clone(),
            Arc::new(QuietHost),
            recorder.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
            ChatConfig::default(),
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        let rig = Self {
            dir,
            paths,
            services,
            router: Arc::new(router),
            recorder,
            next_request: Mutex::new(0),
        };
        rig.write_settings(harness, extra);
        rig
    }

    fn write_settings(&self, harness: &str, extra: &str) {
        let no_claude = self.dir.path().join("no-claude").join("claude.exe");
        let config_dir = self.dir.path().join("claude-config");
        std::fs::create_dir_all(self.paths.data_dir()).unwrap();
        std::fs::write(
            self.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, harness: {}, harnessPaths: {{ opencode: {}, deepseek: {}, codex: {} }}, env: {{ CLAUDE_CONFIG_DIR: {} }}{extra} }};\n",
                json!(no_claude.to_string_lossy()),
                json!(harness),
                json!(FAKE_ACP),
                json!(FAKE_ACP),
                json!(FAKE_ACP),
                json!(config_dir.to_string_lossy()),
            ),
        )
        .unwrap();
    }

    /// The guard of every request that can start something: the real `claude` is never what a chat
    /// here would start, and the CLI's data directory is the test's.
    async fn assert_no_real_claude(&self, working_dir: &str) {
        let context = self.services.cli.context(Some(working_dir)).await;
        assert!(
            Path::new(&context.command).starts_with(self.dir.path()),
            "REFUSING TO RUN: a chat in {working_dir:?} would start {:?}, a program of the machine",
            context.command
        );
        for (name, value) in context.env.iter() {
            if is_claude_credential(name) {
                assert!(
                    name == "CLAUDE_CONFIG_DIR" && Path::new(value).starts_with(self.dir.path()),
                    "REFUSING TO RUN: the chat in {working_dir:?} would carry {name} of the parent"
                );
            }
        }
    }

    fn project(&self, name: &str) -> PathBuf {
        let dir = self.dir.path().join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        dir
    }

    async fn request(&self, window: &str, kind: MessageType, payload: Value) -> Value {
        if let Some(working_dir) = payload.get("workingDir").and_then(Value::as_str) {
            self.assert_no_real_claude(working_dir).await;
        }
        let id = {
            let mut next = self.next_request.lock().unwrap();
            *next += 1;
            format!("req-{next}")
        };
        let message = json!({ "type": kind.as_str(), "requestId": id, "payload": payload });
        self.router
            .handle(window, Envelope::from_value(message).expect("an envelope"))
            .await;
        self.recorder
            .entries()
            .into_iter()
            .rev()
            .find(|e| {
                e.window.as_deref() == Some(window)
                    && e.envelope.request_id.as_deref() == Some(id.as_str())
            })
            .unwrap_or_else(|| panic!("{kind} was not answered"))
            .payload()
    }

    async fn send_message(&self, project: &Path, session: &str, content: &str) -> Value {
        self.request(
            "w1",
            MessageType::SEND_MESSAGE,
            json!({ "sessionId": session, "workingDir": project.to_string_lossy(), "content": content }),
        )
        .await
    }

    async fn wait_for_idle_queue(&self) {
        let deadline = Instant::now() + PATIENCE;
        while !self.services.tasks.limiter().snapshot().tasks.is_empty() {
            assert!(Instant::now() < deadline, "the queue never emptied");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.services.shutdown();
        // The fake agents run inside the rig's folder; the ones just ended may still hold it, and
        // `TempDir`'s own drop tries once and ignores the failure (it left the folder behind).
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match std::fs::remove_dir_all(self.dir.path()) {
                Ok(()) => break,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) if Instant::now() >= deadline => break,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

/// What the fake agent recorded in a project: one JSON line per event.
fn agent_record(project: &Path) -> Vec<Value> {
    std::fs::read_to_string(project.join(".fake-acp").join("record.jsonl"))
        .map(|text| {
            text.lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn requests_of(record: &[Value], method: &str) -> Vec<Value> {
    record
        .iter()
        .filter(|e| e["event"] == "request" && e["method"] == method)
        .map(|e| e["params"].clone())
        .collect()
}

fn harness_transcript(rig: &Rig, project: &Path, session: &str) -> PathBuf {
    ai_bridge_core::harness::sessions::harness_sessions_path(&rig.paths, &project.to_string_lossy())
        .join(format!("{session}.jsonl"))
}

#[tokio::test]
async fn a_chat_on_a_harness_streams_its_answer_as_the_clis_own_events_and_is_recorded() {
    let rig = Rig::new("");
    let project = rig.project("chat");

    let ack = rig.send_message(&project, "sess-chat", "hello").await;
    assert_eq!(ack["queued"], false);
    let result = rig
        .recorder
        .wait_for_cli_event("w1", "the result", |e| e["type"] == "result")
        .await;
    rig.wait_for_idle_queue().await;

    // The turn, in the stream-json shape the chat already reads.
    assert_eq!(result["subtype"], "success");
    assert_eq!(result["result"], "echo: hello");
    assert_eq!(result["session_id"], "sess-chat");
    assert_eq!(result["harness"], "opencode");
    let events = rig.recorder.cli_events("w1");
    let init = events
        .iter()
        .find(|e| e["type"] == "system" && e["subtype"] == "init")
        .expect("a system/init");
    assert_eq!(init["harness"], "opencode");
    assert_eq!(init["model"], "fake/model-a");
    assert_eq!(init["harness_agent"]["name"], "fake-acp-agent");
    let assistant = events.iter().find(|e| e["type"] == "assistant").unwrap();
    assert_eq!(assistant["message"]["content"][0]["text"], "echo: hello");
    assert!(events.iter().any(|e| e["type"] == "stream_event"));

    // The agent got what a harness needs: the session, the prompt, the working directory.
    let record = agent_record(&project);
    assert_eq!(record[0]["event"], "start");
    assert_eq!(record[0]["argv"], json!(["acp"]));
    assert_eq!(requests_of(&record, "session/new").len(), 1);
    let prompts = requests_of(&record, "session/prompt");
    assert_eq!(
        prompts[0]["prompt"],
        json!([{ "type": "text", "text": "hello" }])
    );
    // OpenCode is made to ask before it acts.
    let config: Value = serde_json::from_str(
        record[0]["env"]["OPENCODE_CONFIG_CONTENT"]
            .as_str()
            .expect("the permission config"),
    )
    .unwrap();
    assert_eq!(config["permission"]["*"], "ask");

    // The conversation is recorded where the session list reads harness conversations from.
    let transcript = harness_transcript(&rig, &project, "sess-chat");
    let lines: Vec<Value> = std::fs::read_to_string(&transcript)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["type"], "harness-session");
    assert_eq!(lines[0]["agentSessionId"], "fake-1");
    assert!(lines.iter().any(|l| l["type"] == "assistant"));
    let listed = rig
        .request(
            "w1",
            MessageType::GET_SESSIONS,
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["sessionId"], "sess-chat");
    assert_eq!(sessions[0]["harness"], "opencode");

    // A second message goes to the same bridge and the same agent session.
    rig.send_message(&project, "sess-chat", "again").await;
    rig.recorder
        .wait_for_cli_event("w1", "the second result", |e| {
            e["type"] == "result" && e["result"] == "echo: again"
        })
        .await;
    rig.wait_for_idle_queue().await;
    assert_eq!(rig.services.chat.processes_started(), 1);
    let record = agent_record(&project);
    assert_eq!(requests_of(&record, "session/new").len(), 1);
    assert_eq!(requests_of(&record, "session/prompt").len(), 2);
}

#[tokio::test]
async fn a_codex_chat_starts_codex_acp_in_its_read_only_mode_so_it_asks_before_it_acts() {
    let rig = Rig::on("codex", "");
    let project = rig.project("codex");

    rig.send_message(&project, "sess-codex", "hello").await;
    let result = rig
        .recorder
        .wait_for_cli_event("w1", "the result", |e| e["type"] == "result")
        .await;
    rig.wait_for_idle_queue().await;
    assert_eq!(result["result"], "echo: hello");
    assert_eq!(result["harness"], "codex");

    // `codex-acp` takes no arguments; its documented variable starts Codex asking before it acts,
    // and OpenCode's config is not handed to it.
    let record = agent_record(&project);
    assert_eq!(record[0]["argv"], json!([]));
    assert_eq!(record[0]["env"]["INITIAL_AGENT_MODE"], "read-only");
    assert!(record[0]["env"].get("OPENCODE_CONFIG_CONTENT").is_none());

    let listed = rig
        .request(
            "w1",
            MessageType::GET_SESSIONS,
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;
    assert_eq!(listed["sessions"][0]["sessionId"], "sess-codex");
    assert_eq!(listed["sessions"][0]["harness"], "codex");
}

#[tokio::test]
async fn a_permission_prompt_of_the_harness_is_answered_by_the_chats_own_approval() {
    let rig = Rig::new("");
    let project = rig.project("permission");
    rig.send_message(&project, "sess-perm", "tool:echo hi")
        .await;

    let request = rig
        .recorder
        .wait_for_cli_event("w1", "the permission request", |e| {
            e["type"] == "control_request"
        })
        .await;
    assert_eq!(request["request"]["subtype"], "can_use_tool");
    assert_eq!(request["request"]["tool_name"], "Bash");
    assert_eq!(request["request"]["input"], json!({ "command": "echo hi" }));
    let tool_use_id = request["request"]["tool_use_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let ack = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            json!({ "toolUseId": tool_use_id, "controlRequestId": request["request_id"],
                "approved": true, "updatedInput": { "command": "echo hi" } }),
        )
        .await;
    assert_eq!(ack["status"], "resolved");
    rig.recorder
        .wait_for_cli_event("w1", "the result", |e| e["type"] == "result")
        .await;
    rig.wait_for_idle_queue().await;

    let record = agent_record(&project);
    let answer = record
        .iter()
        .find(|e| e["event"] == "permission")
        .expect("the agent was answered");
    assert_eq!(
        answer["answer"],
        json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
    );
    let events = rig.recorder.cli_events("w1");
    let tool_result = events
        .iter()
        .find(|e| e["type"] == "user" && e["message"]["content"][0]["type"] == "tool_result")
        .expect("a tool result");
    assert_eq!(
        tool_result["message"]["content"][0]["content"],
        "ran: echo hi"
    );
}

#[tokio::test]
async fn the_agent_tools_the_text_only_models_and_the_model_travel_to_the_harness() {
    // `*` lists every model: before the first turn the app does not know which one the harness runs
    // (it is `default` to it), and the bridge is told the list for when it does.
    let rig = Rig::new(", computerUse: true, webTools: true, textOnlyModels: [\"*\"]");
    let project = rig.project("env");
    rig.send_message(&project, "sess-env", "hi").await;
    rig.recorder
        .wait_for_cli_event("w1", "the result", |e| e["type"] == "result")
        .await;
    rig.wait_for_idle_queue().await;

    let record = agent_record(&project);
    // The MCP servers the harness session is given: the app's own, from the helper next to it.
    let mcp = &requests_of(&record, "session/new")[0]["mcpServers"];
    let names: Vec<&str> = mcp
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["ai-bridge-computer-use", "ai-bridge-web"]);
    assert_eq!(mcp[0]["command"], AGENT_TOOLS);
    // The model is listed as text-only: both servers answer in text.
    assert_eq!(
        mcp[0]["args"],
        json!(["computer-use-mcp", "--text-screenshots"])
    );
    assert_eq!(mcp[1]["args"], json!(["web-mcp", "--text-screenshots"]));
    assert_eq!(mcp[0]["env"], json!([]));
    assert_eq!(record[0]["env"]["AI_BRIDGE_TEXT_ONLY_MODELS"], "[\"*\"]");
    assert!(record[0]["env"]["AI_BRIDGE_MCP_SERVERS"]
        .as_str()
        .unwrap()
        .contains("ai-bridge-web"));
    // The agent was started the way the app found it.
    let command = ai_bridge_core::harness::locator::parse_command_override(
        record[0]["env"]["AI_BRIDGE_HARNESS_COMMAND"]
            .as_str()
            .expect("the located command"),
    )
    .expect("a command");
    assert_eq!(command.len(), 2);
    assert_eq!(command[1], "acp");
    assert_eq!(
        Path::new(&command[0]).file_name(),
        Path::new(FAKE_ACP).file_name()
    );
    assert_eq!(
        record[0]["env"]["CLAUDE_CONFIG_DIR"],
        rig.dir
            .path()
            .join("claude-config")
            .to_string_lossy()
            .as_ref()
    );
}

#[tokio::test]
async fn the_catalogue_of_a_harness_is_answered_by_its_bridge_in_the_clis_shape() {
    let rig = Rig::new("");
    let project = rig.project("catalogue");

    let ack = rig
        .request(
            "w1",
            MessageType::GET_CLI_CONFIG,
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;

    assert_eq!(ack["status"], "ok");
    let response = &ack["controlResponse"]["response"];
    assert_eq!(response["subtype"], "success");
    assert_eq!(response["request_id"], "config_init");
    let catalog = &response["response"];
    let models: Vec<&str> = catalog["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["value"].as_str().unwrap())
        .collect();
    assert_eq!(models, ["default", "fake/model-a", "fake/model-b"]);
    assert_eq!(catalog["models"][0]["displayName"], "Default (Model A)");
    assert_eq!(catalog["harness"], "opencode");
    assert!(catalog["pid"].is_number());
    // The probe leaves no conversation behind, in the harness or in the app's record.
    let record = agent_record(&project);
    assert_eq!(requests_of(&record, "session/delete").len(), 1);
    assert!(!ai_bridge_core::harness::sessions::harness_sessions_path(
        &rig.paths,
        &project.to_string_lossy()
    )
    .exists());
}

#[tokio::test]
async fn the_status_of_a_harness_names_where_it_runs_from_and_its_version() {
    let rig = Rig::new("");
    let project = rig.project("status");

    let ack = rig
        .request(
            "w1",
            MessageType::GET_HARNESS_STATUS,
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;

    assert_eq!(ack["status"], "ok");
    let rows = ack["harnesses"].as_array().unwrap();
    let opencode = rows.iter().find(|r| r["harness"] == "opencode").unwrap();
    assert_eq!(opencode["installed"], true);
    assert_eq!(opencode["source"], "setting");
    assert_eq!(opencode["location"], FAKE_ACP);
    assert_eq!(opencode["version"], "9.9.9 (fake ACP agent)");
    assert_eq!(opencode["installable"], true);
    // `codex-acp --version` takes no ACP arguments to strip.
    let codex = rows.iter().find(|r| r["harness"] == "codex").unwrap();
    assert_eq!(codex["installed"], true);
    assert_eq!(codex["version"], "9.9.9 (fake ACP agent)");
    // Claude Code is listed too; here it is not installed (the rig's cliPath is nothing).
    let claude = rows.iter().find(|r| r["harness"] == "claude").unwrap();
    assert_eq!(claude["installed"], false);
    assert_eq!(claude["installable"], false);
}
