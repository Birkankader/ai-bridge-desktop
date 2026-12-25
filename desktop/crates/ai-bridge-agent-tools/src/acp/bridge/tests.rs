//! Ports `acp-bridge.test.ts`: an in-process ACP agent answers with the handlers a test gives it and
//! records every call; the bridge reads and writes through in-memory pipes. No real harness is
//! started.

use super::*;
use ai_bridge_core::chat::context_budget::ContextBudget;
use ai_bridge_core::chat::tool_decision::USER_DECLINED_PREFIX;
use ai_bridge_core::cli::Env;
use ai_bridge_core::harness::sessions::harness_sessions_path;
use ai_bridge_core::recovery::api_failure::{read_api_failure, ApiFailureKind};
use ai_bridge_core::recovery::api_recovery::{ApiRecovery, Effect, RecoveryPhase, RecoveryPrompt};
use futures_util::FutureExt;
use std::sync::atomic::AtomicU64;
use tokio::io::DuplexStream;
use tokio::sync::Mutex as AsyncMutex;

type Handler =
    Arc<dyn Fn(Value, Arc<FakeAgent>) -> BoxFuture<'static, Result<Value, RpcError>> + Send + Sync>;

/// A handler that answers with `value` at once.
fn answer(value: Value) -> Handler {
    Arc::new(move |_, _| {
        let value = value.clone();
        async move { Ok(value) }.boxed()
    })
}

/// A handler written as an async closure over the call's params and the agent.
fn handler<F, Fut>(f: F) -> Handler
where
    F: Fn(Value, Arc<FakeAgent>) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, RpcError>> + Send + 'static,
{
    Arc::new(move |params, agent| f(params, agent).boxed())
}

fn rpc_error(code: i64, message: &str) -> RpcError {
    RpcError {
        code,
        message: message.to_owned(),
        data: None,
    }
}

/// An in-process ACP agent: answers requests with the given handlers and records every call.
struct FakeAgent {
    handlers: HashMap<String, Handler>,
    calls: Mutex<Vec<(String, Value)>>,
    to_bridge: Mutex<Option<mpsc::Sender<Value>>>,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next_id: AtomicU64,
    stderr: Arc<Mutex<String>>,
    exit: watch::Sender<Option<AgentExit>>,
    kills: Arc<std::sync::atomic::AtomicUsize>,
}

struct FakeHandle {
    stderr: Arc<Mutex<String>>,
    exit: watch::Receiver<Option<AgentExit>>,
    /// How many times the bridge ended the agent's process group.
    kills: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl AgentHandle for FakeHandle {
    fn stderr_tail(&self) -> String {
        lock(&self.stderr).clone()
    }

    fn exited(&self) -> bool {
        self.exit.borrow().is_some()
    }

    async fn wait_exit(&self) -> AgentExit {
        let mut exit = self.exit.clone();
        loop {
            if let Some(info) = *exit.borrow_and_update() {
                return info;
            }
            if exit.changed().await.is_err() {
                return AgentExit {
                    code: None,
                    signal: None,
                };
            }
        }
    }

    fn kill(&self) {
        self.kills.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl FakeAgent {
    fn connect(handlers: HashMap<String, Handler>) -> (Arc<FakeAgent>, AgentConnection) {
        let (to_bridge, messages) = mpsc::channel(256);
        let (lines, mut from_bridge) = mpsc::unbounded_channel::<String>();
        let (exit, exit_rx) = watch::channel(None);
        let stderr: Arc<Mutex<String>> = Arc::default();
        let kills: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
        let agent = Arc::new(FakeAgent {
            handlers,
            calls: Mutex::new(Vec::new()),
            to_bridge: Mutex::new(Some(to_bridge)),
            waiting: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1000),
            stderr: Arc::clone(&stderr),
            exit,
            kills: Arc::clone(&kills),
        });
        let reading = Arc::clone(&agent);
        tokio::spawn(async move {
            while let Some(line) = from_bridge.recv().await {
                let message: Value = serde_json::from_str(&line).expect("the bridge writes JSON");
                let agent = Arc::clone(&reading);
                tokio::spawn(async move { agent.on_message(message).await });
            }
        });
        let handle: Arc<dyn AgentHandle> = Arc::new(FakeHandle {
            stderr,
            exit: exit_rx,
            kills,
        });
        (
            agent,
            AgentConnection {
                messages,
                lines,
                handle,
            },
        )
    }

    async fn on_message(self: Arc<Self>, message: Value) {
        let Some(method) = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            let id = message.get("id").and_then(Value::as_u64).unwrap_or(0);
            if let Some(waiter) = lock(&self.waiting).remove(&id) {
                let _ = waiter.send(
                    message
                        .get("result")
                        .or_else(|| message.get("error"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
            }
            return;
        };
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        lock(&self.calls).push((method.clone(), params.clone()));
        let handler = self.handlers.get(&method).cloned();
        let Some(id) = message.get("id").cloned() else {
            if let Some(handler) = handler {
                let _ = handler(params, Arc::clone(&self)).await;
            }
            return;
        };
        let outcome = match handler {
            Some(handler) => handler(params, Arc::clone(&self)).await,
            None => Ok(json!({})),
        };
        self.send(match outcome {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error.to_json() }),
        })
        .await;
    }

    async fn send(&self, message: Value) {
        let sender = lock(&self.to_bridge).clone();
        if let Some(sender) = sender {
            let _ = sender.send(message).await;
        }
    }

    async fn update(&self, session_id: &str, update: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": "session/update",
            "params": { "sessionId": session_id, "update": update } }))
            .await;
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (waiter, waiting) = oneshot::channel();
        lock(&self.waiting).insert(id, waiter);
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        waiting.await.expect("the bridge answers")
    }

    fn calls(&self) -> Vec<(String, Value)> {
        lock(&self.calls).clone()
    }

    fn called(&self, method: &str) -> Vec<Value> {
        self.calls()
            .into_iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params)
            .collect()
    }

    /// The agent's output ends, as a dying agent's does before it exits.
    fn end_output(&self) {
        lock(&self.to_bridge).take();
    }

    fn exit_with(&self, code: i32) {
        let _ = self.exit.send(Some(AgentExit {
            code: Some(code),
            signal: None,
        }));
    }
}

/// Config option values named like their ids.
fn values(list: &[&str]) -> Value {
    Value::Array(
        list.iter()
            .map(|v| json!({ "value": v, "name": v }))
            .collect(),
    )
}

fn opencode_config() -> Vec<Value> {
    vec![
        json!({ "id": "model", "category": "model", "type": "select", "currentValue": "opencode/free-a",
            "options": [{ "value": "opencode/free-a", "name": "Free A" }, { "value": "opencode/free-b", "name": "Free B" }] }),
        json!({ "id": "effort", "category": "thought_level", "type": "select", "currentValue": "default",
            "options": values(&["none", "minimal", "low", "medium", "high", "xhigh", "default"]) }),
        json!({ "id": "mode", "category": "mode", "type": "select", "currentValue": "build",
            "options": [{ "value": "build", "name": "Build" }, { "value": "plan", "name": "Plan" }] }),
    ]
}

fn base_handlers() -> HashMap<String, Handler> {
    let mut handlers: HashMap<String, Handler> = HashMap::new();
    handlers.insert(
        "initialize".into(),
        answer(json!({
            "protocolVersion": 1,
            "agentInfo": { "name": "Fake", "version": "0.0.1" },
            "agentCapabilities": {
                "loadSession": true,
                "promptCapabilities": { "image": true },
                "sessionCapabilities": { "resume": {}, "delete": {}, "close": {} }
            }
        })),
    );
    handlers.insert(
        "session/new".into(),
        answer(json!({ "sessionId": "ses_1", "configOptions": opencode_config() })),
    );
    handlers.insert(
        "session/resume".into(),
        answer(json!({ "configOptions": opencode_config() })),
    );
    handlers.insert(
        "session/set_config_option".into(),
        handler(|params, _| async move {
            let mut options = opencode_config();
            for option in &mut options {
                if option["id"] == params["configId"] {
                    option["currentValue"] = params["value"].clone();
                }
            }
            Ok(json!({ "configOptions": options }))
        }),
    );
    handlers.insert("session/delete".into(), answer(json!({})));
    handlers
}

fn argv(list: &[&str]) -> BridgeArgs {
    let argv: Vec<String> = list.iter().map(|s| (*s).to_owned()).collect();
    super::super::translate::parse_bridge_args(&argv, None)
}

struct Rig {
    bridge: AcpBridge,
    home: tempfile::TempDir,
    agent: Arc<FakeAgent>,
    events: Arc<Mutex<Vec<Value>>>,
    input: Arc<AsyncMutex<DuplexStream>>,
    exits: Arc<Mutex<Vec<i32>>>,
    cwd: String,
    paths: Paths,
}

struct Extra {
    harness: &'static str,
    text_only: Value,
    describe: Option<DescribeImages>,
}

impl Default for Extra {
    fn default() -> Self {
        Extra {
            harness: "opencode",
            text_only: Value::Null,
            describe: None,
        }
    }
}

fn start_bridge(handlers: Vec<(&str, Handler)>, flags: &[&str]) -> Rig {
    start_bridge_with(handlers, flags, None, Extra::default())
}

fn start_bridge_with(
    handlers: Vec<(&str, Handler)>,
    flags: &[&str],
    cwd: Option<String>,
    extra: Extra,
) -> Rig {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path());
    let cwd = cwd.unwrap_or_else(|| home.path().join("project").to_string_lossy().into_owned());
    let mut all = base_handlers();
    all.extend(handlers.into_iter().map(|(name, h)| (name.to_owned(), h)));
    let (agent, connection) = FakeAgent::connect(all);
    let (input_writer, input_reader) = tokio::io::duplex(1 << 20);
    let (output_writer, output_reader) = tokio::io::duplex(1 << 20);
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let events = Arc::clone(&events);
        tokio::spawn(async move {
            let mut lines = BufReader::new(output_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if !line.trim().is_empty() {
                    lock(&events)
                        .push(serde_json::from_str(&line).expect("the bridge writes JSON"));
                }
            }
        });
    }
    let exits: Arc<Mutex<Vec<i32>>> = Arc::default();
    let mut options = BridgeOptions::new(
        extra.harness,
        vec!["fake-agent".to_owned(), "acp".to_owned()],
        &cwd,
        paths.clone(),
    );
    options.args = argv(flags);
    options.text_only_models = extra.text_only;
    options.describe_images = extra.describe;
    options.spawn_agent = Some(Box::new(move |_, _| Ok(connection)));
    {
        let exits = Arc::clone(&exits);
        options.exit = Some(Arc::new(move |code| lock(&exits).push(code)));
    }
    let bridge = AcpBridge::start(options, Box::new(input_reader), Box::new(output_writer));
    Rig {
        bridge,
        home,
        agent,
        events,
        input: Arc::new(AsyncMutex::new(input_writer)),
        exits,
        cwd,
        paths,
    }
}

impl Rig {
    async fn send(&self, message: Value) {
        let mut input = self.input.lock().await;
        input
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
    }

    fn events(&self) -> Vec<Value> {
        lock(&self.events).clone()
    }

    async fn wait_for(&self, what: &str, predicate: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(found) = self.events().into_iter().find(|e| predicate(e)) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}; events: {:?}",
                self.events()
                    .iter()
                    .map(|e| format!(
                        "{}/{}",
                        e["type"].as_str().unwrap_or(""),
                        e["event"]["type"]
                            .as_str()
                            .or(e["subtype"].as_str())
                            .unwrap_or("")
                    ))
                    .collect::<Vec<_>>()
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn wait_for_result(&self) -> Value {
        self.wait_for("a result", |e| e["type"] == "result").await
    }

    fn transcript(&self, session: &str) -> Vec<Value> {
        let file = harness_sessions_path(&self.paths, &self.cwd).join(format!("{session}.jsonl"));
        std::fs::read_to_string(file)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn of_type(&self, kind: &str) -> Vec<Value> {
        self.events()
            .into_iter()
            .filter(|e| e["type"] == kind)
            .collect()
    }
}

fn user_message(text: &str) -> Value {
    json!({ "type": "user", "message": { "role": "user", "content": text } })
}

fn user_message_with_uuid(text: &str, uuid: &str) -> Value {
    json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": text } })
}

fn text_update(text: &str) -> Value {
    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } })
}

fn end_turn() -> Result<Value, RpcError> {
    Ok(json!({ "stopReason": "end_turn" }))
}

fn pause() -> impl std::future::Future<Output = ()> {
    tokio::time::sleep(Duration::from_millis(30))
}

fn assistant_text(events: &[Value]) -> String {
    events
        .iter()
        .filter(|e| e["type"] == "assistant")
        .map(|e| {
            e["message"]["content"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["text"].as_str().unwrap_or(""))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// A prompt that arrives as the last turn ends must be run by the runner that is leaving or by a
// runner of its own. The old code looked at the queue, let go of the lock, and only then said the
// runner was over: a prompt queued in between found a runner that was going and started none.
// The two steps are one each now, so only two orders exist, and each runs the prompt.
mod end_of_turn {
    use super::*;

    fn prompt(text: &str) -> QueuedPrompt {
        QueuedPrompt {
            content: json!(text),
            uuid: None,
        }
    }

    #[tokio::test]
    async fn a_prompt_queued_before_the_runner_looks_is_run_by_it() {
        let rig = start_bridge(vec![], &[]);
        let mut state = rig.bridge.inner.state();
        assert!(
            state.enqueue_prompt(prompt("first")),
            "no runner yet: start one"
        );
        // The runner takes the first prompt for its turn ...
        assert!(state.next_turn_or_finish());
        state.queue.clear();
        // ... and a second one arrives while that turn runs: the runner is there.
        assert!(
            !state.enqueue_prompt(prompt("steering")),
            "a runner is going"
        );
        assert!(state.turn_running);
        // The turn ends. The runner finds the prompt.
        assert!(state.next_turn_or_finish(), "the prompt was stranded");
        assert!(state.turn_running);
    }

    #[tokio::test]
    async fn a_prompt_queued_after_the_runner_finished_starts_a_new_one() {
        let rig = start_bridge(vec![], &[]);
        let mut state = rig.bridge.inner.state();
        assert!(state.enqueue_prompt(prompt("first")));
        assert!(state.next_turn_or_finish());
        state.queue.clear();
        // Nothing is waiting when the turn ends: the runner is over, in the same step.
        assert!(!state.next_turn_or_finish());
        assert!(!state.turn_running);
        // The prompt that comes next starts a runner of its own.
        assert!(
            state.enqueue_prompt(prompt("later")),
            "nobody would have run it"
        );
        assert!(state.turn_running);
    }

    #[tokio::test]
    async fn a_runner_that_is_shutting_down_runs_nothing_more_and_is_over() {
        let rig = start_bridge(vec![], &[]);
        let mut state = rig.bridge.inner.state();
        assert!(state.enqueue_prompt(prompt("first")));
        state.shutting_down = true;
        assert!(!state.next_turn_or_finish());
        assert!(!state.turn_running);
        assert_eq!(state.stopped_while_opening, 0);
    }
}

impl Rig {
    fn agent_kills(&self) -> usize {
        self.agent.kills.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// The agent runs in a process group of its own, so the signal that stops the bridge does not reach
// it: the bridge ends it itself. (`stop` is what the bridge's process runs on `SIGTERM`, `SIGINT`
// and `SIGHUP`; the end of the backend's input does the same.)
#[tokio::test]
async fn a_stop_ends_the_agents_process_group_and_the_bridge() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            answer(json!({ "stopReason": "end_turn" })),
        )],
        &["--session-id", "sess-stop"],
    );
    rig.send(user_message("hi")).await;
    rig.wait_for_result().await;
    assert_eq!(rig.agent_kills(), 0);

    rig.bridge.stop().await;

    assert_eq!(rig.agent_kills(), 1);
    assert_eq!(*lock(&rig.exits), [0]);
    // However the bridge ended, one more end of the group harms nothing.
    rig.bridge.kill_agent();
    assert_eq!(rig.agent_kills(), 2);
}

#[tokio::test]
async fn the_end_of_the_backends_input_ends_the_agents_process_group() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            answer(json!({ "stopReason": "end_turn" })),
        )],
        &["--session-id", "sess-eof"],
    );
    rig.send(user_message("hi")).await;
    rig.wait_for_result().await;

    rig.input.lock().await.shutdown().await.unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while rig.agent_kills() == 0 {
        assert!(Instant::now() < deadline, "the agent was never ended");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(*lock(&rig.exits), [0]);
}

#[tokio::test]
async fn turns_a_streamed_answer_into_claude_stream_json_and_records_it() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(|params, agent| async move {
                agent.update("ses_1", json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "Thinking " } })).await;
                agent.update("ses_1", json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hard." } })).await;
                agent.update("ses_1", text_update("Hello ")).await;
                agent.update("ses_1", text_update("world")).await;
                agent.update("ses_1", json!({ "sessionUpdate": "usage_update", "used": 1200, "size": 200000, "cost": { "amount": 0, "currency": "USD" } })).await;
                assert_eq!(params["prompt"], json!([{ "type": "text", "text": "hi" }]));
                Ok(
                    json!({ "stopReason": "end_turn", "usage": { "inputTokens": 10, "outputTokens": 5 } }),
                )
            }),
        )],
        &["--session-id", "sess-a"],
    );

    rig.send(user_message("hi")).await;
    let result = rig.wait_for_result().await;

    assert_eq!(result["subtype"], "success");
    assert_eq!(result["is_error"], false);
    assert_eq!(result["result"], "Hello world");
    assert_eq!(result["session_id"], "sess-a");
    assert_eq!(
        result["modelUsage"]["opencode/free-a"]["contextWindow"],
        200000
    );
    assert_eq!(result["usage"]["input_tokens"], 10);
    assert_eq!(result["usage"]["output_tokens"], 5);
    assert_eq!(result["total_cost_usd"], 0);
    assert_eq!(result["num_turns"], 1);
    assert_eq!(result["harness"], "opencode");

    let init = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "system" && e["subtype"] == "init")
        .unwrap();
    assert_eq!(init["model"], "opencode/free-a");
    assert_eq!(init["permissionMode"], "default");
    assert_eq!(init["harness"], "opencode");
    assert_eq!(
        init["harness_agent"],
        json!({ "name": "Fake", "version": "0.0.1" })
    );

    let assistants = rig.of_type("assistant");
    let kinds: Vec<&str> = assistants
        .iter()
        .map(|a| a["message"]["content"][0]["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["thinking", "text"]);
    // Both blocks belong to one message, as in Claude.
    let ids: std::collections::HashSet<&str> = assistants
        .iter()
        .map(|a| a["message"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 1);
    let stream: Vec<String> = rig
        .of_type("stream_event")
        .iter()
        .map(|e| e["event"]["type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(stream[0], "message_start");
    assert!(stream.contains(&"content_block_delta".to_owned()));
    assert_eq!(stream.last().unwrap(), "message_stop");

    let lines = rig.transcript("sess-a");
    assert_eq!(lines[0]["type"], "harness-session");
    assert_eq!(lines[0]["harness"], "opencode");
    assert_eq!(lines[0]["agentSessionId"], "ses_1");
    assert_eq!(lines[0]["sessionId"], "sess-a");
    let types: Vec<&str> = lines[1..]
        .iter()
        .map(|l| l["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["user", "assistant", "assistant"]);
    // Entries chain like Claude's transcript, and the live events carry the same uuids.
    assert_eq!(lines[2]["parentUuid"], lines[1]["uuid"]);
    assert_eq!(lines[3]["uuid"], assistants[1]["uuid"]);
}

#[tokio::test]
async fn describes_the_images_for_a_text_only_model_instead_of_passing_them_on() {
    let prompt: Arc<Mutex<Value>> = Arc::default();
    let described: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = Arc::clone(&prompt);
    let described_in = Arc::clone(&described);
    let rig = start_bridge_with(
        vec![(
            "session/prompt",
            handler(move |params, _| {
                *lock(&seen) = params["prompt"].clone();
                async move { end_turn() }
            }),
        )],
        &["--session-id", "sess-img"],
        None,
        Extra {
            text_only: json!(["free-*"]),
            describe: Some(Arc::new(move |images| {
                let described = Arc::clone(&described_in);
                async move {
                    Ok(images
                        .iter()
                        .map(|image| {
                            lock(&described).push(image.base64.clone());
                            "<image-summary>described</image-summary>".to_owned()
                        })
                        .collect())
                }
                .boxed()
            })),
            ..Extra::default()
        },
    );

    rig.send(json!({ "type": "user", "message": { "role": "user", "content": [
        { "type": "text", "text": "look" },
        { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "ZmFrZQ==" } }
    ] } }))
    .await;
    rig.wait_for_result().await;

    assert_eq!(*lock(&described), ["ZmFrZQ=="]);
    assert_eq!(
        *lock(&prompt),
        json!([{ "type": "text", "text": "look" }, { "type": "text", "text": "<image-summary>described</image-summary>" }])
    );
}

#[tokio::test]
async fn passes_images_on_to_a_model_that_is_not_listed_as_text_only() {
    let prompt: Arc<Mutex<Value>> = Arc::default();
    let seen = Arc::clone(&prompt);
    let rig = start_bridge_with(
        vec![(
            "session/prompt",
            handler(move |params, _| {
                *lock(&seen) = params["prompt"].clone();
                async move { end_turn() }
            }),
        )],
        &["--session-id", "sess-img2"],
        None,
        Extra {
            text_only: json!(["glm-*"]),
            describe: Some(Arc::new(|_| async { Err("not called".to_owned()) }.boxed())),
            ..Extra::default()
        },
    );

    rig.send(json!({ "type": "user", "message": { "role": "user", "content": [
        { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "ZmFrZQ==" } }
    ] } }))
    .await;
    rig.wait_for_result().await;

    assert_eq!(
        *lock(&prompt),
        json!([{ "type": "image", "mimeType": "image/png", "data": "ZmFrZQ==" }])
    );
}

fn permission_options() -> Value {
    json!([
        { "optionId": "once", "name": "Allow", "kind": "allow_once" },
        { "optionId": "always", "name": "Always", "kind": "allow_always" },
        { "optionId": "no", "name": "Reject", "kind": "reject_once" }
    ])
}

#[tokio::test]
async fn asks_permission_through_can_use_tool_and_answers_the_agent_with_the_chosen_option() {
    let permission: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&permission);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let answered = Arc::clone(&answered);
                async move {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "call-1", "title": "write", "kind": "edit", "status": "pending", "rawInput": {} })).await;
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "pending", "rawInput": { "path": "out.txt", "content": "HELLO" } })).await;
                    let outcome = agent
                        .request("session/request_permission", json!({
                            "sessionId": "ses_1",
                            "toolCall": { "toolCallId": "call-1", "kind": "edit", "title": "write" },
                            "options": permission_options()
                        }))
                        .await;
                    *lock(&answered) = outcome;
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-1", "status": "completed",
                        "content": [{ "type": "content", "content": { "type": "text", "text": "Created file successfully: out.txt" } }] })).await;
                    agent.update("ses_1", text_update("done")).await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-b"],
    );

    rig.send(user_message("write it")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    let inner = &request["request"];
    assert_eq!(inner["subtype"], "can_use_tool");
    assert_eq!(inner["tool_name"], "Write");
    assert_eq!(inner["tool_use_id"], "call-1");
    assert_eq!(inner["title"], "write");
    let expected_path = std::path::PathBuf::from(&rig.cwd).join("out.txt");
    assert_eq!(
        inner["input"],
        json!({ "file_path": expected_path.to_string_lossy(), "content": "HELLO" })
    );

    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "allow", "updatedInput": inner["input"] } } }))
        .await;
    rig.wait_for_result().await;
    assert_eq!(
        *lock(&permission),
        json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
    );

    let tool_result = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["message"]["content"].is_array())
        .unwrap();
    let block = &tool_result["message"]["content"][0];
    assert_eq!(block["type"], "tool_result");
    assert_eq!(block["tool_use_id"], "call-1");
    assert_eq!(block["content"], "Created file successfully: out.txt");
    assert_eq!(block["is_error"], false);
    // The harness's own description of the call travels with it, unedited.
    assert_eq!(tool_result["acp_tool_call"]["toolCallId"], "call-1");
    assert_eq!(
        tool_result["acp_tool_call"]["sessionUpdate"],
        "tool_call_update"
    );
    assert_eq!(
        tool_result["tool_use_result"],
        "Created file successfully: out.txt"
    );
    let tool_use = rig
        .of_type("assistant")
        .into_iter()
        .find(|e| e["message"]["content"][0]["type"] == "tool_use")
        .unwrap();
    assert_eq!(tool_use["acp_tool_call"]["kind"], "edit");
    // The text after the tool runs is the model's next message.
    let ids: std::collections::HashSet<String> = rig
        .of_type("assistant")
        .iter()
        .map(|a| a["message"]["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 2);
}

#[tokio::test]
async fn answers_allow_always_when_the_chat_asks_to_remember_the_rule() {
    let permission: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&permission);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let answered = Arc::clone(&answered);
                async move {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": "execute", "title": "bash", "status": "pending", "rawInput": { "command": "ls" } })).await;
                    *lock(&answered) = agent
                        .request("session/request_permission", json!({
                            "sessionId": "ses_1", "toolCall": { "toolCallId": "c" }, "options": permission_options() }))
                        .await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-always"],
    );
    rig.send(user_message("run")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "allow", "updatedPermissions": [{ "type": "addRules" }] } } }))
        .await;
    rig.wait_for_result().await;
    assert_eq!(
        *lock(&permission),
        json!({ "outcome": { "outcome": "selected", "optionId": "always" } })
    );
}

#[tokio::test]
async fn a_denied_request_is_rejected_with_the_users_note_as_the_tool_result() {
    let permission: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&permission);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let answered = Arc::clone(&answered);
                async move {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": "execute", "title": "bash", "status": "pending", "rawInput": { "command": "rm -rf x" } })).await;
                    *lock(&answered) = agent
                        .request("session/request_permission", json!({
                            "sessionId": "ses_1", "toolCall": { "toolCallId": "c" }, "options": permission_options() }))
                        .await;
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "failed" })).await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-deny"],
    );
    rig.send(user_message("run")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "deny", "message": "use echo instead" } } }))
        .await;
    rig.wait_for_result().await;
    assert_eq!(
        *lock(&permission),
        json!({ "outcome": { "outcome": "selected", "optionId": "no" } })
    );
    let result = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["message"]["content"].is_array())
        .unwrap();
    let block = &result["message"]["content"][0];
    assert_eq!(block["content"], "use echo instead");
    assert_eq!(block["is_error"], true);
}

/// The `tool_result` blocks the bridge wrote, by the `tool_use_id` they answer.
fn tool_results(rig: &Rig) -> HashMap<String, Value> {
    rig.events()
        .into_iter()
        .filter(|e| e["type"] == "user" && e["message"]["content"].is_array())
        .flat_map(|e| {
            e["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|block| Some((block["tool_use_id"].as_str()?.to_owned(), block)))
        .collect()
}

// Two tools ask at the same time and the user answers the second first: each refusal, with its own
// note, goes to the tool it was asked for.
#[tokio::test]
async fn permission_answers_attach_to_the_tool_they_were_asked_for_whatever_the_order() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| async move {
                for id in ["first", "second"] {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": id, "kind": "execute", "title": id, "status": "pending", "rawInput": { "command": id } })).await;
                }
                let ask = |id: &'static str| {
                    let agent = Arc::clone(&agent);
                    async move {
                        agent
                            .request("session/request_permission", json!({
                                "sessionId": "ses_1", "toolCall": { "toolCallId": id }, "options": permission_options() }))
                            .await
                    }
                };
                tokio::join!(ask("first"), ask("second"));
                for id in ["first", "second"] {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "failed" })).await;
                }
                end_turn()
            }),
        )],
        &["--session-id", "sess-two"],
    );
    rig.send(user_message("run both")).await;
    let asked = loop {
        let requests: Vec<Value> = rig
            .events()
            .into_iter()
            .filter(|e| e["type"] == "control_request")
            .collect();
        if requests.len() == 2 {
            break requests;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let by_tool = |tool: &str| {
        asked
            .iter()
            .find(|r| r["request"]["tool_use_id"] == tool)
            .unwrap_or_else(|| panic!("no request for {tool}: {asked:?}"))["request_id"]
            .clone()
    };
    // The second is answered first.
    for (tool, note) in [("second", "no for second"), ("first", "no for first")] {
        rig.send(json!({ "type": "control_response", "response": {
            "subtype": "success", "request_id": by_tool(tool),
            "response": { "behavior": "deny", "message": note } } }))
            .await;
    }
    rig.wait_for_result().await;
    let results = tool_results(&rig);
    assert_eq!(results["first"]["content"], "no for first", "{results:?}");
    assert_eq!(results["second"]["content"], "no for second", "{results:?}");
}

// The turn ends with a question still open (the harness answered its own prompt), and the next turn
// has a tool of its own - the first one, with the same call id. The late answer to the old question
// is not a refusal of the new tool.
#[tokio::test]
async fn a_late_answer_does_not_attach_to_the_next_turns_tool() {
    let turns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let turns = Arc::clone(&turns);
                async move {
                    let turn = turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": "execute", "title": "bash", "status": "pending", "rawInput": { "command": "ls" } })).await;
                    if turn == 0 {
                        // Asks, and does not wait for the answer: the turn ends first.
                        let asking = Arc::clone(&agent);
                        tokio::spawn(async move {
                            asking
                                .request("session/request_permission", json!({
                                    "sessionId": "ses_1", "toolCall": { "toolCallId": "c" }, "options": permission_options() }))
                                .await
                        });
                        // Long enough for the bridge to have put the question to the chat.
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    } else {
                        // The new turn's tool fails by itself, and its result is read below.
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "failed" })).await;
                    }
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-late"],
    );
    rig.send(user_message("first")).await;
    let request = rig
        .wait_for("the question", |e| e["type"] == "control_request")
        .await;
    rig.wait_for_result().await;
    rig.send(user_message("second")).await;
    // The answer to the first turn's question arrives while the second turn runs.
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "deny", "message": "meant for the first turn" } } }))
        .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while rig.of_type("result").len() < 2 {
        assert!(Instant::now() < deadline, "the second turn never ended");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let results = tool_results(&rig);
    let text = results["c"]["content"].to_string();
    assert!(!text.contains("meant for the first turn"), "{results:?}");
}

#[tokio::test]
async fn bypass_permissions_allows_without_asking_and_accept_edits_allows_only_edits() {
    for (mode, kind, asks) in [
        ("bypassPermissions", "execute", false),
        ("acceptEdits", "edit", false),
        ("acceptEdits", "execute", true),
    ] {
        let permission: Arc<Mutex<Value>> = Arc::default();
        let answered = Arc::clone(&permission);
        let rig = start_bridge(
            vec![(
                "session/prompt",
                handler(move |_, agent| {
                    let answered = Arc::clone(&answered);
                    async move {
                        agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": kind, "title": "t", "status": "pending", "rawInput": { "command": "ls", "path": "a", "content": "x" } })).await;
                        *lock(&answered) = agent
                            .request("session/request_permission", json!({
                                "sessionId": "ses_1", "toolCall": { "toolCallId": "c" }, "options": permission_options() }))
                            .await;
                        end_turn()
                    }
                }),
            )],
            &["--session-id", "sess-mode", "--permission-mode", mode],
        );
        rig.send(user_message("go")).await;
        if asks {
            let request = rig
                .wait_for("a control request", |e| e["type"] == "control_request")
                .await;
            rig.send(json!({ "type": "control_response", "response": {
                "subtype": "success", "request_id": request["request_id"], "response": { "behavior": "allow" } } }))
            .await;
        }
        rig.wait_for_result().await;
        assert_eq!(
            *lock(&permission),
            json!({ "outcome": { "outcome": "selected", "optionId": "once" } }),
            "{mode} {kind}"
        );
        assert_eq!(
            rig.of_type("control_request").len(),
            usize::from(asks),
            "{mode} {kind}"
        );
    }
}

#[tokio::test]
async fn declines_a_partly_accepted_change_instead_of_writing_the_whole_proposal() {
    let permission: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&permission);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let answered = Arc::clone(&answered);
                async move {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "call-2", "title": "edit", "kind": "edit", "status": "pending",
                        "rawInput": { "filePath": "a.ts", "oldString": "a\nb", "newString": "A\nB" } })).await;
                    *lock(&answered) = agent
                        .request("session/request_permission", json!({
                            "sessionId": "ses_1", "toolCall": { "toolCallId": "call-2" },
                            "options": [{ "optionId": "once", "kind": "allow_once" }, { "optionId": "no", "kind": "reject_once" }] }))
                        .await;
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-2", "status": "failed" })).await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-c"],
    );

    rig.send(user_message("edit")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    assert_eq!(request["request"]["tool_name"], "Edit");
    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "allow", "updatedInput": { "file_path": "x", "old_string": "a", "new_string": "A" } } } }))
    .await;
    rig.wait_for_result().await;

    assert_eq!(
        *lock(&permission),
        json!({ "outcome": { "outcome": "selected", "optionId": "no" } })
    );
    let tool_result = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e.get("isReplay").is_none())
        .unwrap();
    let block = &tool_result["message"]["content"][0];
    assert_eq!(block["is_error"], true);
    assert!(block["content"]
        .as_str()
        .unwrap()
        .starts_with(USER_DECLINED_PREFIX));
}

#[tokio::test]
async fn an_unchanged_input_is_not_a_partial_acceptance() {
    let permission: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&permission);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let answered = Arc::clone(&answered);
                async move {
                    agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "kind": "execute", "title": "bash", "status": "pending", "rawInput": { "command": "ls" } })).await;
                    *lock(&answered) = agent
                        .request("session/request_permission", json!({
                            "sessionId": "ses_1", "toolCall": { "toolCallId": "c" }, "options": permission_options() }))
                        .await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-same"],
    );
    rig.send(user_message("run")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    // The same input, the keys in another order.
    rig.send(json!({ "type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"],
        "response": { "behavior": "allow", "updatedInput": { "command": "ls" } } } }))
        .await;
    rig.wait_for_result().await;
    assert_eq!(
        *lock(&permission),
        json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
    );
}

#[tokio::test]
async fn cancels_the_turn_on_interrupt_and_settles_a_pending_permission() {
    let answer_seen: Arc<Mutex<Value>> = Arc::default();
    let answered = Arc::clone(&answer_seen);
    let rig = start_bridge(
        vec![
            (
                "session/prompt",
                handler(move |_, agent| {
                    let answered = Arc::clone(&answered);
                    async move {
                        agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "call-3", "kind": "execute", "title": "bash", "status": "pending", "rawInput": { "command": "ls" } })).await;
                        *lock(&answered) = agent
                            .request(
                                "session/request_permission",
                                json!({
                                "sessionId": "ses_1", "toolCall": { "toolCallId": "call-3" },
                                "options": [{ "optionId": "once", "kind": "allow_once" }] }),
                            )
                            .await;
                        Ok(json!({ "stopReason": "cancelled" }))
                    }
                }),
            ),
            ("session/cancel", answer(json!({}))),
        ],
        &["--session-id", "sess-d"],
    );

    rig.send(user_message("run")).await;
    let request = rig
        .wait_for("a control request", |e| e["type"] == "control_request")
        .await;
    assert_eq!(request["request"]["tool_name"], "Bash");
    assert_eq!(request["request"]["input"], json!({ "command": "ls" }));
    rig.send(json!({ "type": "control_request", "request_id": "int-1", "request": { "subtype": "interrupt" } })).await;
    rig.wait_for_result().await;

    assert!(
        rig.events()
            .iter()
            .any(|e| e["type"] == "control_cancel_request"
                && e["request_id"] == request["request_id"])
    );
    assert!(!rig.agent.called("session/cancel").is_empty());
    assert_eq!(
        *lock(&answer_seen),
        json!({ "outcome": { "outcome": "cancelled" } })
    );
    assert!(rig.events().iter().any(|e| e["type"] == "user"
        && e["message"]
            .to_string()
            .contains("[Request interrupted by user]")));
    // The tool card that never got a result does not stay spinning.
    let settled = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["message"]["content"][0]["type"] == "tool_result")
        .unwrap();
    assert_eq!(settled["message"]["content"][0]["content"], "Interrupted.");
    assert_eq!(settled["message"]["content"][0]["is_error"], true);
    assert_eq!(rig.wait_for_result().await["stop_reason"], "cancelled");
}

fn slow_session_new() -> (Handler, Arc<tokio::sync::Notify>) {
    let opening = Arc::new(tokio::sync::Notify::new());
    let gate = Arc::clone(&opening);
    (
        handler(move |_, _| {
            let gate = Arc::clone(&gate);
            async move {
                gate.notified().await;
                Ok(json!({ "sessionId": "ses_1", "configOptions": opencode_config() }))
            }
        }),
        opening,
    )
}

#[tokio::test]
async fn keeps_a_stop_pressed_while_the_session_is_still_opening_and_never_sends_that_prompt() {
    let (session_new, opening) = slow_session_new();
    let rig = start_bridge(
        vec![("session/new", session_new)],
        &["--session-id", "sess-o"],
    );

    rig.send(user_message("long task")).await;
    pause().await;
    rig.send(json!({ "type": "control_request", "request_id": "int-o", "request": { "subtype": "interrupt" } })).await;
    rig.wait_for("an answer", |e| e["type"] == "control_response")
        .await;
    opening.notify_one();
    let result = rig.wait_for_result().await;

    assert_eq!(result["stop_reason"], "cancelled");
    assert!(rig.agent.called("session/prompt").is_empty());
    assert!(rig.events().iter().any(|e| e["type"] == "user"
        && e["message"]
            .to_string()
            .contains("[Request interrupted by user]")));
}

#[tokio::test]
async fn starts_a_prompt_sent_after_that_stop_as_the_next_turn_as_the_cli_does() {
    let (session_new, opening) = slow_session_new();
    let rig = start_bridge(
        vec![
            ("session/new", session_new),
            (
                "session/prompt",
                handler(|_, agent| async move {
                    agent.update("ses_1", text_update("second")).await;
                    end_turn()
                }),
            ),
        ],
        &["--session-id", "sess-p"],
    );

    rig.send(user_message("one")).await;
    pause().await;
    rig.send(json!({ "type": "control_request", "request_id": "int-p", "request": { "subtype": "interrupt" } })).await;
    rig.send(user_message_with_uuid("two", "steer-uuid")).await;
    rig.wait_for("an answer", |e| e["type"] == "control_response")
        .await;
    opening.notify_one();
    rig.wait_for("the second result", |e| {
        e["type"] == "result" && e["result"] == "second"
    })
    .await;

    let reasons: Vec<Value> = rig
        .of_type("result")
        .iter()
        .map(|r| r["stop_reason"].clone())
        .collect();
    assert_eq!(reasons, [json!("cancelled"), json!("end_turn")]);
    let prompts = rig.agent.called("session/prompt");
    assert_eq!(prompts.len(), 1);
    let text = prompts[0]["prompt"].to_string();
    assert!(text.contains("two") && !text.contains("one"), "{text}");
}

#[tokio::test]
async fn folds_a_steering_message_into_the_running_turn_with_one_result() {
    let prompts = Arc::new(AtomicU64::new(0));
    let release = Arc::new(tokio::sync::Notify::new());
    let (counter, gate) = (Arc::clone(&prompts), Arc::clone(&release));
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let (counter, gate) = (Arc::clone(&counter), Arc::clone(&gate));
                async move {
                    if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                        agent.update("ses_1", text_update("first")).await;
                        gate.notified().await;
                    } else {
                        agent.update("ses_1", text_update("second")).await;
                    }
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-e"],
    );

    rig.send(user_message("one")).await;
    rig.wait_for("the first text", |e| {
        e["type"] == "stream_event" && e["event"]["type"] == "content_block_delta"
    })
    .await;
    rig.send(user_message_with_uuid("two", "steer-uuid")).await;
    pause().await;
    release.notify_one();
    rig.wait_for_result().await;

    assert_eq!(rig.of_type("result").len(), 1);
    let replay = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["isReplay"] == true)
        .unwrap();
    assert_eq!(replay["uuid"], "steer-uuid");
    assert_eq!(rig.agent.called("session/prompt").len(), 2);
    assert_eq!(rig.of_type("result")[0]["result"], "second");
}

#[tokio::test]
async fn delivers_a_steering_message_as_soon_as_the_running_tool_returns_not_after_the_whole_answer(
) {
    let prompts = Arc::new(AtomicU64::new(0));
    let finish_tool = Arc::new(tokio::sync::Notify::new());
    let (counter, gate) = (Arc::clone(&prompts), Arc::clone(&finish_tool));
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let (counter, gate) = (Arc::clone(&counter), Arc::clone(&gate));
                async move {
                    if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                        agent.update("ses_1", json!({ "sessionUpdate": "tool_call", "toolCallId": "call-9", "kind": "execute", "title": "bash", "status": "in_progress", "rawInput": { "command": "make" } })).await;
                        gate.notified().await;
                        agent.update("ses_1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call-9", "status": "completed", "rawOutput": "built" })).await;
                        // The harness would go on answering; it stops once the bridge cancels.
                        for _ in 0..200 {
                            if !agent.called("session/cancel").is_empty() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        return Ok(json!({ "stopReason": "cancelled" }));
                    }
                    agent.update("ses_1", text_update("steered")).await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-s"],
    );

    rig.send(user_message("build it")).await;
    rig.wait_for("the tool use", |e| {
        e["type"] == "assistant" && e["message"].to_string().contains("\"tool_use\"")
    })
    .await;
    rig.send(user_message_with_uuid("also run the tests", "steer-uuid"))
        .await;
    pause().await;
    assert!(rig.agent.called("session/cancel").is_empty());

    finish_tool.notify_one();
    rig.wait_for("the steered result", |e| {
        e["type"] == "result" && e["result"] == "steered"
    })
    .await;
    assert!(!rig.agent.called("session/cancel").is_empty());
    let replay = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["isReplay"] == true)
        .unwrap();
    assert_eq!(replay["uuid"], "steer-uuid");
    assert_eq!(rig.agent.called("session/prompt").len(), 2);
    // A call with no content reports its raw output.
    let tool_result = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["message"]["content"][0]["type"] == "tool_result")
        .unwrap();
    assert_eq!(tool_result["message"]["content"][0]["content"], "built");
    assert_eq!(tool_result["tool_use_result"], "built");
}

#[tokio::test]
async fn answers_initialize_with_the_model_catalogue_and_drops_the_probe_session() {
    let rig = start_bridge(vec![], &["--no-session-persistence"]);

    rig.send(json!({ "type": "control_request", "request_id": "config_init", "request": { "subtype": "initialize" } })).await;
    let response = rig
        .wait_for("the answer", |e| e["type"] == "control_response")
        .await;

    assert_eq!(response["response"]["subtype"], "success");
    assert_eq!(response["response"]["request_id"], "config_init");
    let catalog = &response["response"]["response"];
    let models = catalog["models"].as_array().unwrap();
    let values: Vec<&str> = models
        .iter()
        .map(|m| m["value"].as_str().unwrap())
        .collect();
    assert_eq!(values, ["default", "opencode/free-a", "opencode/free-b"]);
    assert_eq!(models[0]["displayName"], "Default (Free A)");
    assert_eq!(models[1]["supportsEffort"], true);
    assert_eq!(
        models[1]["supportedEffortLevels"],
        json!(["low", "medium", "high", "xhigh"])
    );
    assert_eq!(catalog["harness"], "opencode");
    assert_eq!(
        catalog["harness_agent"],
        json!({ "name": "Fake", "version": "0.0.1" })
    );
    assert_eq!(catalog["commands"], json!([]));
    assert_eq!(catalog["output_style"], "default");
    assert_eq!(catalog["available_output_styles"], json!(["default"]));
    assert!(catalog["pid"].is_number());
    assert!(!rig.agent.called("session/delete").is_empty());
    // A probe leaves nothing behind in the app's own record either.
    assert!(!harness_sessions_path(&rig.paths, &rig.cwd).exists());
}

#[tokio::test]
async fn the_catalogue_lists_the_commands_the_harness_offers() {
    let rig = start_bridge(
        vec![(
            "session/new",
            handler(|_, agent| {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    agent.update("ses_1", json!({ "sessionUpdate": "available_commands_update",
                        "availableCommands": [{ "name": "compact", "description": "Compact the session", "input": { "hint": "focus" } }, { "name": "init" }] })).await;
                });
                async { Ok(json!({ "sessionId": "ses_1", "configOptions": opencode_config() })) }
            }),
        )],
        &["--no-session-persistence"],
    );
    rig.send(json!({ "type": "control_request", "request_id": "c1", "request": { "subtype": "initialize" } })).await;
    let response = rig
        .wait_for("the answer", |e| e["type"] == "control_response")
        .await;
    assert_eq!(
        response["response"]["response"]["commands"],
        json!([
            { "name": "compact", "description": "Compact the session", "argumentHint": "focus" },
            { "name": "init", "description": "", "argumentHint": "" }
        ])
    );
}

#[tokio::test]
async fn answers_a_control_request_it_does_not_know_with_an_error() {
    let rig = start_bridge(vec![], &["--no-session-persistence"]);
    rig.send(json!({ "type": "control_request", "request_id": "x1", "request": { "subtype": "reload_plugins" } })).await;
    let response = rig
        .wait_for("the answer", |e| e["type"] == "control_response")
        .await;
    assert_eq!(
        response["response"],
        json!({ "subtype": "error", "request_id": "x1", "error": "OpenCode does not support \"reload_plugins\"." })
    );
}

#[tokio::test]
async fn set_model_and_permission_mode_reach_the_harness_session_once_it_exists() {
    let rig = start_bridge(
        vec![("session/prompt", handler(|_, _| async { end_turn() }))],
        &["--session-id", "sess-m"],
    );
    rig.send(user_message("go")).await;
    rig.wait_for_result().await;

    rig.send(json!({ "type": "control_request", "request_id": "m1", "request": { "subtype": "set_model", "model": "opencode/free-b" } })).await;
    rig.wait_for("the set_model answer", |e| {
        e["type"] == "control_response" && e["response"]["request_id"] == "m1"
    })
    .await;
    let sets = rig.agent.called("session/set_config_option");
    assert!(
        sets.iter()
            .any(|p| p["configId"] == "model" && p["value"] == "opencode/free-b"),
        "{sets:?}"
    );

    rig.send(json!({ "type": "control_request", "request_id": "m2", "request": { "subtype": "set_permission_mode", "mode": "plan" } })).await;
    rig.wait_for("the mode answer", |e| {
        e["type"] == "control_response" && e["response"]["request_id"] == "m2"
    })
    .await;
    let status = rig
        .wait_for("the status", |e| {
            e["type"] == "system" && e["subtype"] == "status"
        })
        .await;
    assert_eq!(status["permissionMode"], "plan");
    assert!(rig
        .agent
        .called("session/set_config_option")
        .iter()
        .any(|p| p["configId"] == "mode" && p["value"] == "plan"));
}

#[tokio::test]
async fn maps_effort_to_the_nearest_level_the_harness_offers_and_applies_plan_mode() {
    let dsh_config = json!([
        { "id": "model", "category": "model", "currentValue": "m1",
            "options": [{ "group": "g", "name": "G", "options": [{ "value": "m1", "name": "M1" }] }] },
        { "id": "reasoning_effort", "category": "thought_level", "currentValue": "high",
            "options": values(&["off", "low", "high", "max"]) }
    ]);
    let rig = start_bridge(
        vec![
            (
                "session/new",
                answer(json!({ "sessionId": "ses_1", "configOptions": dsh_config })),
            ),
            ("session/set_config_option", answer(json!({}))),
            ("session/prompt", handler(|_, _| async { end_turn() })),
        ],
        &[
            "--session-id",
            "sess-f",
            "--effort",
            "medium",
            "--permission-mode",
            "plan",
        ],
    );
    rig.send(user_message("go")).await;
    let init = rig
        .wait_for("init", |e| e["type"] == "system" && e["subtype"] == "init")
        .await;
    // This harness has no plan mode, so the bridge reports what is really in effect.
    assert_eq!(init["permissionMode"], "default");
    rig.wait_for_result().await;
    // Already "high": nearest to "medium" with a tie broken upward, so nothing to change.
    assert!(rig.agent.called("session/set_config_option").is_empty());
}

#[tokio::test]
async fn resumes_the_harness_session_recorded_in_the_transcript() {
    let home = tempfile::tempdir().unwrap();
    let cwd = home.path().join("project").to_string_lossy().into_owned();
    // The record of an earlier conversation, where the bridge keeps it.
    let paths = Paths::new(home.path());
    let dir = harness_sessions_path(&paths, &cwd);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sess-g.jsonl"),
        format!(
            "{}\n{}\n",
            json!({ "type": "harness-session", "harness": "opencode", "agentSessionId": "ses_old", "sessionId": "sess-g", "cwd": cwd, "timestamp": "t" }),
            json!({ "type": "user", "uuid": "u-1", "message": { "role": "user", "content": "before" } })
        ),
    )
    .unwrap();
    let prompted: Arc<Mutex<Value>> = Arc::default();
    let seen = Arc::clone(&prompted);
    // The rig makes its own home; point it at this one by building it by hand.
    let (agent, connection) = FakeAgent::connect({
        let mut all = base_handlers();
        all.insert(
            "session/prompt".into(),
            handler(move |params, _| {
                *lock(&seen) = params["sessionId"].clone();
                async { end_turn() }
            }),
        );
        all
    });
    let (input_writer, input_reader) = tokio::io::duplex(1 << 20);
    let (output_writer, output_reader) = tokio::io::duplex(1 << 20);
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let events = Arc::clone(&events);
        tokio::spawn(async move {
            let mut lines = BufReader::new(output_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                lock(&events).push(serde_json::from_str(&line).unwrap());
            }
        });
    }
    let mut options = BridgeOptions::new(
        "opencode",
        vec!["fake-agent".into(), "acp".into()],
        &cwd,
        paths.clone(),
    );
    options.args = argv(&["--resume", "sess-g", "--model", "opencode/free-b"]);
    options.spawn_agent = Some(Box::new(move |_, _| Ok(connection)));
    options.exit = Some(Arc::new(|_| {}));
    AcpBridge::start(options, Box::new(input_reader), Box::new(output_writer));
    let mut input = input_writer;
    input
        .write_all(format!("{}\n", user_message("again")).as_bytes())
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !lock(&events).iter().any(|e| e["type"] == "result") {
        assert!(Instant::now() < deadline, "no result");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    assert_eq!(*lock(&prompted), json!("ses_old"));
    assert_eq!(agent.called("session/resume")[0]["sessionId"], "ses_old");
    assert!(agent.called("session/new").is_empty());
    assert!(agent
        .called("session/set_config_option")
        .iter()
        .any(|p| p["configId"] == "model" && p["value"] == "opencode/free-b"));
    let text = std::fs::read_to_string(dir.join("sess-g.jsonl")).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "user");
    assert_eq!(last["parentUuid"], "u-1");
}

#[tokio::test]
async fn starts_a_new_harness_session_when_resuming_the_old_one_fails() {
    let home = tempfile::tempdir().unwrap();
    let cwd = home.path().join("project").to_string_lossy().into_owned();
    let paths = Paths::new(home.path());
    let dir = harness_sessions_path(&paths, &cwd);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sess-h.jsonl"),
        format!("{}\n", json!({ "type": "harness-session", "harness": "opencode", "agentSessionId": "ses_gone", "sessionId": "sess-h", "cwd": cwd, "timestamp": "t" })),
    )
    .unwrap();
    let (agent, connection) = FakeAgent::connect({
        let mut all = base_handlers();
        all.insert(
            "session/resume".into(),
            handler(|_, _| async { Err(rpc_error(-32000, "no such session")) }),
        );
        all.insert(
            "session/prompt".into(),
            handler(|_, _| async { end_turn() }),
        );
        all
    });
    let (input_writer, input_reader) = tokio::io::duplex(1 << 20);
    let (output_writer, output_reader) = tokio::io::duplex(1 << 20);
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let events = Arc::clone(&events);
        tokio::spawn(async move {
            let mut lines = BufReader::new(output_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                lock(&events).push(serde_json::from_str(&line).unwrap());
            }
        });
    }
    let mut options = BridgeOptions::new(
        "opencode",
        vec!["fake-agent".into(), "acp".into()],
        &cwd,
        paths.clone(),
    );
    options.args = argv(&["--resume", "sess-h"]);
    options.spawn_agent = Some(Box::new(move |_, _| Ok(connection)));
    options.exit = Some(Arc::new(|_| {}));
    AcpBridge::start(options, Box::new(input_reader), Box::new(output_writer));
    let mut input = input_writer;
    input
        .write_all(format!("{}\n", user_message("again")).as_bytes())
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !lock(&events).iter().any(|e| e["type"] == "result") {
        assert!(Instant::now() < deadline, "no result");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(agent.called("session/new").len(), 1);
    // The new agent session is the one the record names from now on.
    let text = std::fs::read_to_string(dir.join("sess-h.jsonl")).unwrap();
    assert!(text.contains("\"agentSessionId\":\"ses_1\""), "{text}");
}

#[tokio::test]
async fn loading_an_old_session_replays_its_history_to_nobody() {
    // An agent that can load a session but not resume it replays the whole conversation as updates;
    // the chat has it already, so none of it may reach the chat again.
    let home = tempfile::tempdir().unwrap();
    let cwd = home.path().join("project").to_string_lossy().into_owned();
    let paths = Paths::new(home.path());
    let dir = harness_sessions_path(&paths, &cwd);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sess-l.jsonl"),
        format!(
            "{}\n",
            json!({ "type": "harness-session", "harness": "opencode", "agentSessionId": "ses_old", "sessionId": "sess-l", "cwd": cwd, "timestamp": "t" })
        ),
    )
    .unwrap();
    let (agent, connection) = FakeAgent::connect({
        let mut all = base_handlers();
        all.insert(
            "initialize".into(),
            answer(
                json!({ "protocolVersion": 1, "agentInfo": { "name": "Fake" },
                "agentCapabilities": { "loadSession": true } }),
            ),
        );
        all.insert(
            "session/load".into(),
            handler(|_, agent| async move {
                agent.update("ses_old", text_update("old history")).await;
                agent
                    .update("ses_old", json!({ "sessionUpdate": "available_commands_update", "availableCommands": [{ "name": "init" }] }))
                    .await;
                Ok(json!({ "configOptions": opencode_config() }))
            }),
        );
        all.insert(
            "session/prompt".into(),
            handler(|_, _| async { end_turn() }),
        );
        all
    });
    let (input_writer, input_reader) = tokio::io::duplex(1 << 20);
    let (output_writer, output_reader) = tokio::io::duplex(1 << 20);
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let events = Arc::clone(&events);
        tokio::spawn(async move {
            let mut lines = BufReader::new(output_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                lock(&events).push(serde_json::from_str(&line).unwrap());
            }
        });
    }
    let mut options = BridgeOptions::new(
        "opencode",
        vec!["fake-agent".into(), "acp".into()],
        &cwd,
        paths,
    );
    options.args = argv(&["--resume", "sess-l"]);
    options.spawn_agent = Some(Box::new(move |_, _| Ok(connection)));
    options.exit = Some(Arc::new(|_| {}));
    AcpBridge::start(options, Box::new(input_reader), Box::new(output_writer));
    let mut input = input_writer;
    input
        .write_all(format!("{}\n", user_message("go")).as_bytes())
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !lock(&events).iter().any(|e| e["type"] == "result") {
        assert!(Instant::now() < deadline, "no result");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let seen = lock(&events).clone();
    assert!(
        !seen.iter().any(|e| e.to_string().contains("old history")),
        "{seen:?}"
    );
    assert_eq!(agent.called("session/load")[0]["sessionId"], "ses_old");
    // What is not history still counts: the commands the harness offers.
    let init = seen
        .iter()
        .find(|e| e["type"] == "system" && e["subtype"] == "init")
        .unwrap();
    assert_eq!(init["slash_commands"], json!(["init"]));
}

/// An agent that writes `stderr`, closes its output and exits with `code` instead of answering
/// initialize.
fn dying_agent(code: i32, stderr: &'static str) -> Handler {
    handler(move |_, agent| async move {
        if !stderr.is_empty() {
            lock(&agent.stderr).push_str(stderr);
        }
        agent.end_output();
        let dying = Arc::clone(&agent);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            dying.exit_with(code);
        });
        std::future::pending::<Result<Value, RpcError>>().await
    })
}

#[tokio::test]
async fn reports_the_exit_code_and_stderr_of_an_agent_that_dies_while_starting() {
    let rig = start_bridge(
        vec![(
            "initialize",
            dying_agent(1, "Error: Cannot find module tsx/esm\n"),
        )],
        &["--session-id", "sess-d"],
    );
    rig.send(user_message("selam")).await;
    rig.wait_for_result().await;
    let text = assistant_text(&rig.events());
    assert!(text.contains("could not open a session"), "{text}");
    assert!(text.contains("stopped with exit code 1"), "{text}");
    assert!(text.contains("Cannot find module tsx/esm"), "{text}");
    assert!(!text.contains("closed its output"), "{text}");
    // The agent is gone and nothing can continue: the bridge leaves with a failure.
    let deadline = Instant::now() + Duration::from_secs(5);
    while lock(&rig.exits).is_empty() {
        assert!(Instant::now() < deadline, "the bridge never left");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(lock(&rig.exits)[0], 1);
}

#[tokio::test]
async fn points_to_installing_the_harness_when_the_shell_cannot_find_it() {
    // cmd.exe's own "is not recognized" text is localized; the exit code is what counts.
    let rig = start_bridge(
        vec![(
            "initialize",
            dying_agent(
                9009,
                "'fake-agent' i\u{e7} ya da d\u{131}\u{15f} komut olarak tan\u{131}nm\u{131}yor.\n",
            ),
        )],
        &["--session-id", "sess-n"],
    );
    rig.send(user_message("selam")).await;
    rig.wait_for_result().await;
    let text = assistant_text(&rig.events());
    assert!(
        text.contains("could not be started (`fake-agent acp`): command not found"),
        "{text}"
    );
    assert!(text.contains("Settings \u{203a} Agents & models"), "{text}");
    assert!(text.contains("npm install -g @opencode/cli"), "{text}");
}

#[tokio::test]
async fn reports_a_program_that_cannot_be_started_with_the_install_hint() {
    let home = tempfile::tempdir().unwrap();
    let (input_writer, input_reader) = tokio::io::duplex(1 << 20);
    let (output_writer, output_reader) = tokio::io::duplex(1 << 20);
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let events = Arc::clone(&events);
        tokio::spawn(async move {
            let mut lines = BufReader::new(output_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                lock(&events).push(serde_json::from_str(&line).unwrap());
            }
        });
    }
    let mut options = BridgeOptions::new(
        "deepseek",
        vec!["dsh".into(), "--profile".into(), "acp".into()],
        &home.path().to_string_lossy(),
        Paths::new(home.path()),
    );
    options.args = argv(&["--session-id", "sess-x"]);
    options.spawn_agent = Some(Box::new(|_, _| Err("spawn dsh ENOENT".to_owned())));
    options.exit = Some(Arc::new(|_| {}));
    AcpBridge::start(options, Box::new(input_reader), Box::new(output_writer));
    let mut input = input_writer;
    input
        .write_all(format!("{}\n", user_message("hi")).as_bytes())
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !lock(&events).iter().any(|e| e["type"] == "result") {
        assert!(Instant::now() < deadline, "no result");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let text = assistant_text(&lock(&events));
    assert!(
        text.contains(
            "DeepSeek Harness could not be started (`dsh --profile acp`): spawn dsh ENOENT."
        ),
        "{text}"
    );
    assert!(text.contains("npm install -g @deepseek-ai/dsh"), "{text}");
}

#[tokio::test]
async fn reports_a_provider_failure_as_the_cli_reports_its_api_errors_so_recovery_retries_it() {
    let message = "Internal error: turn failed: Rate limit reached for requests";
    let rig = start_bridge_with(
        vec![(
            "session/prompt",
            handler(move |_, agent| async move {
                agent.update("ses_1", text_update("Working on it")).await;
                Err(rpc_error(-32603, message))
            }),
        )],
        &["--session-id", "sess-r"],
        None,
        Extra {
            harness: "deepseek",
            ..Extra::default()
        },
    );
    rig.send(user_message("fix the bug")).await;
    let result = rig.wait_for_result().await;
    let text = format!("API Error: DeepSeek Harness: {message}");
    assert_eq!(result["is_error"], true);
    assert_eq!(result["result"], text.as_str());

    let events = rig.events();
    let failure = events
        .iter()
        .find(|e| e["type"] == "assistant" && e["is_api_error_message"] == true)
        .unwrap();
    assert_eq!(failure["error"], "rate_limit_error");
    assert_eq!(failure["message"]["model"], "<synthetic>");
    assert_eq!(
        failure["message"]["content"],
        json!([{ "type": "text", "text": text }])
    );
    // The reply streamed before the failure stays as it was.
    let others: Vec<Value> = events.iter().filter(|e| *e != failure).cloned().collect();
    assert_eq!(assistant_text(&others), "Working on it");
    assert_eq!(
        read_api_failure(failure).map(|f| f.kind),
        Some(ApiFailureKind::Rate)
    );

    // Automatic recovery reads the turn as the CLI's own rate limit and schedules a retry.
    let tempdir = tempfile::tempdir().unwrap();
    let mut budget = ContextBudget::new(&Map::new(), &Env::new(), Some("custom"), tempdir.path());
    let mut recovery = ApiRecovery::new();
    recovery
        .begin(&budget, RecoveryPrompt::text("fix the bug"))
        .unwrap();
    for event in &events {
        recovery.observe(&mut budget, event);
    }
    assert!(recovery.result(&budget, &result, true));
    let statuses: Vec<_> = recovery
        .take_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Status(status) => Some(status),
            _ => None,
        })
        .collect();
    let last = statuses.last().unwrap();
    assert_eq!(
        (last.phase, last.kind, last.attempt),
        (RecoveryPhase::Waiting, Some(ApiFailureKind::Rate), 1)
    );
    recovery.cancel();

    let lines = rig.transcript("sess-r");
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "assistant");
    assert_eq!(last["isApiErrorMessage"], true);
    assert_eq!(last["error"], "rate_limit_error");
    assert_eq!(last["uuid"], failure["uuid"]);
}

#[tokio::test]
async fn keeps_the_plain_wording_of_a_failure_that_waiting_does_not_heal() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(|_, _| async {
                Err(rpc_error(-32603, "Internal error: Insufficient Balance"))
            }),
        )],
        &["--session-id", "sess-q"],
    );
    rig.send(user_message("hi")).await;
    let result = rig.wait_for_result().await;
    assert!(!rig
        .events()
        .iter()
        .any(|e| e["is_api_error_message"] == true));
    assert_eq!(
        assistant_text(&rig.events()),
        "OpenCode: Internal error: Insufficient Balance"
    );
    assert!(read_api_failure(&result).is_none());
    assert_eq!(result["subtype"], "error_during_execution");
    assert_eq!(result["stop_reason"], "error");
}

#[tokio::test]
async fn confirms_a_compact_the_harness_offers_with_a_compact_boundary_and_only_that() {
    let commands = json!([{ "name": "compact", "description": "Compact the session" }]);
    for (offered, prompt, boundary) in [
        (true, "/compact", true),
        (false, "/compact", false),
        (true, "compact this", false),
    ] {
        let commands = commands.clone();
        let rig = start_bridge(
            vec![
                (
                    "session/new",
                    handler(move |_, agent| {
                        if offered {
                            let (agent, commands) = (Arc::clone(&agent), commands.clone());
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(1)).await;
                                agent.update("ses_1", json!({ "sessionUpdate": "available_commands_update", "availableCommands": commands })).await;
                            });
                        }
                        async {
                            Ok(json!({ "sessionId": "ses_1", "configOptions": opencode_config() }))
                        }
                    }),
                ),
                ("session/prompt", handler(|_, _| async { end_turn() })),
            ],
            &["--session-id", &format!("sess-c-{offered}-{boundary}")],
        );
        rig.send(user_message("first")).await;
        rig.wait_for_result().await;
        rig.send(user_message(prompt)).await;
        let deadline = Instant::now() + Duration::from_secs(5);
        while rig.of_type("result").len() < 2 {
            assert!(Instant::now() < deadline, "no second result");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let has_boundary = rig
            .events()
            .iter()
            .any(|e| e["type"] == "system" && e["subtype"] == "compact_boundary");
        assert_eq!(has_boundary, boundary, "{offered} {prompt}");
        let init = rig
            .events()
            .into_iter()
            .filter(|e| e["type"] == "system" && e["subtype"] == "init")
            .next_back()
            .unwrap();
        assert_eq!(
            init["slash_commands"],
            if offered {
                json!(["compact"])
            } else {
                json!([])
            }
        );
    }
}

#[tokio::test]
async fn turns_a_plan_into_a_todowrite_the_chat_renders() {
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(|_, agent| async move {
                agent
                    .update(
                        "ses_1",
                        json!({ "sessionUpdate": "plan", "entries": [
                    { "content": "read", "status": "completed", "priority": "high" },
                    { "content": "write", "status": "in_progress", "priority": "medium" }] }),
                    )
                    .await;
                end_turn()
            }),
        )],
        &["--session-id", "sess-plan"],
    );
    rig.send(user_message("plan it")).await;
    rig.wait_for_result().await;
    let tool_use = rig
        .of_type("assistant")
        .into_iter()
        .find(|e| e["message"]["content"][0]["name"] == "TodoWrite")
        .unwrap();
    assert_eq!(
        tool_use["message"]["content"][0]["input"],
        json!({ "todos": [
            { "content": "read", "status": "completed", "activeForm": "read" },
            { "content": "write", "status": "in_progress", "activeForm": "write" }] })
    );
    assert_eq!(tool_use["acp_plan"][0]["priority"], "high");
    let result = rig
        .events()
        .into_iter()
        .find(|e| e["type"] == "user" && e["message"]["content"][0]["type"] == "tool_result")
        .unwrap();
    assert_eq!(
        result["message"]["content"][0]["content"],
        "Todos have been modified successfully."
    );
}

#[tokio::test]
async fn the_agent_closing_its_input_ends_the_bridge_cleanly() {
    let rig = start_bridge(vec![], &["--no-session-persistence"]);
    rig.input.lock().await.shutdown().await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while lock(&rig.exits).is_empty() {
        assert!(Instant::now() < deadline, "the bridge never left");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*lock(&rig.exits), [0]);
    let _ = &rig.home;
}

#[tokio::test]
async fn ignores_input_that_is_not_json_and_tool_results_of_the_legacy_permission_path() {
    let rig = start_bridge(
        vec![("session/prompt", handler(|_, _| async { end_turn() }))],
        &["--session-id", "sess-junk"],
    );
    rig.input
        .lock()
        .await
        .write_all(b"this is not json\n\n")
        .await
        .unwrap();
    rig.send(json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "x" }] } })).await;
    rig.send(user_message("real")).await;
    rig.wait_for_result().await;
    assert_eq!(rig.agent.called("session/prompt").len(), 1);
    assert_eq!(rig.of_type("result").len(), 1);
}

#[tokio::test]
async fn an_agent_request_the_bridge_does_not_support_is_answered_method_not_found() {
    let outcome: Arc<Mutex<Value>> = Arc::default();
    let seen = Arc::clone(&outcome);
    let rig = start_bridge(
        vec![(
            "session/prompt",
            handler(move |_, agent| {
                let seen = Arc::clone(&seen);
                async move {
                    *lock(&seen) = agent
                        .request("fs/read_text_file", json!({ "path": "a" }))
                        .await;
                    end_turn()
                }
            }),
        )],
        &["--session-id", "sess-fs"],
    );
    rig.send(user_message("go")).await;
    rig.wait_for_result().await;
    assert_eq!(lock(&outcome)["code"], METHOD_NOT_FOUND);
    assert_eq!(
        lock(&outcome)["message"],
        "fs/read_text_file is not supported by this client"
    );
}

// --- the messages about a dying agent ----------------------------------------------------------

#[test]
fn keeps_the_error_node_printed_not_the_stack_frames_and_version_after_it() {
    let stderr = [
        "node:internal/modules/run_main:123",
        "    triggerUncaughtException(",
        "    ^",
        "Error [ERR_MODULE_NOT_FOUND]: Cannot find module 'C:\\dsh\\packages\\boot\\app-boot\\lib\\index.js' imported from C:\\dsh\\apps\\cli\\src\\profile-boot.ts",
        "    at finalizeResolution (node:internal/modules/esm/resolve:274:11)",
        "    at async node:internal/modules/esm/loader:647:26",
        "    at async runCli (file:///C:/dsh/apps/cli/src/bin.ts:33:30)",
        "    at async file:///C:/dsh/apps/cli/src/bin.ts:77:3 {",
        "  code: 'ERR_MODULE_NOT_FOUND',",
        "}",
        "",
        "Node.js v24.22.0",
    ]
    .join("\r\n");

    assert_eq!(
        stderr_summary(&stderr, 6),
        [
            "Error [ERR_MODULE_NOT_FOUND]: Cannot find module 'C:\\dsh\\packages\\boot\\app-boot\\lib\\index.js' imported from C:\\dsh\\apps\\cli\\src\\profile-boot.ts",
            "  code: 'ERR_MODULE_NOT_FOUND',",
            "}",
        ]
        .join("\n")
    );
}

#[test]
fn keeps_the_last_lines_when_there_is_no_error_line() {
    assert_eq!(
        stderr_summary("starting\nlistening\nbye\n", 6),
        "starting\nlistening\nbye"
    );
    assert_eq!(stderr_summary("a\nb\nc\nd", 2), "c\nd");
    assert_eq!(stderr_summary("", 6), "");
}

#[test]
fn a_missing_command_is_told_by_exit_code_or_by_its_text() {
    assert!(is_command_not_found(Some(9009), ""));
    assert!(is_command_not_found(Some(127), ""));
    assert!(is_command_not_found(
        Some(1),
        "'x' is not recognized as an internal or external command"
    ));
    assert!(is_command_not_found(
        None,
        "sh: opencode: command not found"
    ));
    assert!(is_command_not_found(Some(1), "spawn opencode ENOENT"));
    assert!(!is_command_not_found(Some(1), "boom"));
}

#[test]
fn chooses_the_option_of_the_kind_asked_for_else_of_its_family() {
    let options: Vec<Value> = serde_json::from_value(permission_options()).unwrap();
    assert_eq!(
        choose(&options, "allow_once")["outcome"]["optionId"],
        "once"
    );
    assert_eq!(
        choose(&options, "allow_always")["outcome"]["optionId"],
        "always"
    );
    assert_eq!(choose(&options, "reject_once")["outcome"]["optionId"], "no");
    let only_reject = vec![json!({ "optionId": "no", "kind": "reject_always" })];
    assert_eq!(
        choose(&only_reject, "reject_once")["outcome"]["optionId"],
        "no"
    );
    assert_eq!(
        choose(&only_reject, "allow_once")["outcome"]["outcome"],
        "cancelled"
    );
    assert_eq!(
        choose(&[], "reject_once")["outcome"]["outcome"],
        "cancelled"
    );
}
