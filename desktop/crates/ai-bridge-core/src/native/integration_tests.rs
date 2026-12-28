//! Real loopback HTTP/SSE, temporary home/workspace, real native tools, no external agent/API.
#[path = "agent_file_tests.rs"]
mod agent_file_tests;
#[path = "anthropic_tests.rs"]
mod anthropic_tests;
#[path = "atlassian_tests.rs"]
mod atlassian_tests;
#[path = "cache_tests.rs"]
mod cache_tests;
#[path = "mcp/code_mode_tests.rs"]
mod code_mode_tests;
#[path = "code_search_tests.rs"]
mod code_search_tests;
#[path = "computer_use_tests.rs"]
mod computer_use_tests;
#[path = "delegation_tests.rs"]
mod delegation_tests;
#[path = "early_steps_tests.rs"]
mod early_steps_tests;
#[path = "early_stop_tests.rs"]
mod early_stop_tests;
#[path = "goal_tests.rs"]
mod goal_tests;
#[path = "hooks_tests.rs"]
mod hooks_tests;
#[path = "idle_compaction_tests.rs"]
mod idle_compaction_tests;
#[path = "memory_tests.rs"]
mod memory_tests;
#[path = "merge_tests.rs"]
mod merge_tests;
#[path = "new_chat_tests.rs"]
mod new_chat_tests;
#[path = "mcp/pool_tests.rs"]
mod pool_tests;
#[path = "prompt_suggestion_tests.rs"]
mod prompt_suggestion_tests;
#[path = "provider_oauth_tests.rs"]
mod provider_oauth_tests;
#[path = "provider_profiles_tests.rs"]
mod provider_profiles_tests;
#[path = "question_tests.rs"]
mod question_tests;
#[path = "queue_send_tests.rs"]
mod queue_send_tests;
#[path = "read_first_tests.rs"]
mod read_first_tests;
#[path = "recovery_tests.rs"]
mod recovery_tests;
#[path = "repeat_guard_tests.rs"]
mod repeat_guard_tests;
#[path = "replay_tests.rs"]
mod replay_tests;
#[path = "mcp/resilience_tests.rs"]
mod resilience_tests;
#[path = "secrets_tests.rs"]
mod secrets_tests;
#[path = "simulate_tests.rs"]
mod simulate_tests;
#[path = "stale_output_tests.rs"]
mod stale_output_tests;
#[path = "stop_tests.rs"]
mod stop_tests;
#[path = "syntax_check_tests.rs"]
mod syntax_check_tests;
#[path = "task_plan_tests.rs"]
mod task_plan_tests;
#[path = "team_stage0_tests.rs"]
mod team_stage0_tests;
#[path = "title_patch_tests.rs"]
mod title_patch_tests;
#[path = "tool_groups_tests.rs"]
mod tool_groups_tests;
#[path = "turn_failures_tests.rs"]
mod turn_failures_tests;
#[path = "withdraw_tests.rs"]
mod withdraw_tests;
use super::{NativeRuntime, PermissionAnswer, Turn};
use crate::host::Host as _;
use crate::protocol::MessageType;
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A request's messages without the notices behind the conversation, which move on with each request.
fn conversation(messages: &[Value]) -> &[Value] {
    let end = messages
        .iter()
        .rposition(|message| message["role"] != "system")
        .map_or(0, |last| last + 1);
    &messages[..end]
}
struct Reply {
    body: String,
    hold: bool,
    status: u16,
    content_type: &'static str,
}
impl Reply {
    fn frames(frames: Vec<Value>) -> Self {
        Self {
            body: frames
                .into_iter()
                .map(|v| format!("event: gateway-extension\r\ndata: {v}\r\n\r\n"))
                .collect::<String>()
                + "data: [DONE]\r\n\r\n",
            hold: false,
            status: 200,
            content_type: "text/event-stream",
        }
    }
    fn error(status: u16, body: &str) -> Self {
        Self {
            body: body.into(),
            hold: false,
            status,
            content_type: "application/json",
        }
    }
    fn final_text(text: &str) -> Self {
        Self::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":"stop"}],"gateway_unknown":{"nested":[7,"kept"]}}),
            json!({"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":5,"unknown_counter":99}}),
        ])
    }
    fn tools(calls: Vec<(&str, &str, Value)>) -> Self {
        let calls=calls.into_iter().enumerate().map(|(index,(id,name,args))|json!({"index":index,"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}})).collect::<Vec<_>>();
        Self::frames(vec![
            json!({"choices":[{"index":0,"delta":{"tool_calls":calls},"finish_reason":"tool_calls"}],"unknown_top_level":"preserve"}),
        ])
    }
}

struct Gateway {
    endpoint: String,
    requests: Arc<Mutex<Vec<Value>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Gateway {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Gateway {
    async fn new(replies: Vec<Reply>) -> Self {
        Self::new_with_delay(replies, None).await
    }
    async fn new_with_delay(replies: Vec<Reply>, delay: Option<(usize, Duration)>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = format!(
            "http://{}/exact/chat/completions",
            listener.local_addr().unwrap()
        );
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let task = tokio::spawn(async move {
            for (index, reply) in replies.into_iter().enumerate() {
                let (mut socket, _) = listener.accept().await.unwrap();
                let (headers, body) = request(&mut socket).await;
                assert!(headers.starts_with("POST /exact/chat/completions HTTP/1.1"));
                assert!(headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer mock-native-secret"));
                seen.lock().unwrap().push(body);
                if let Some((delayed, duration)) = delay {
                    if index == delayed {
                        tokio::time::sleep(duration).await;
                    }
                }
                let length = reply.body.len() + if reply.hold { 100000 } else { 0 };
                socket.write_all(format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nX-Request-Id: mock-request\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n",reply.status,if reply.status==200{"OK"}else{"Bad Request"},reply.content_type).as_bytes()).await.unwrap();
                // Deliberately fragment UTF-8 and SSE delimiters at arbitrary byte boundaries.
                // Tiny fragments exercise UTF-8/SSE boundaries; large bound tests use larger
                // fragments so Windows delayed ACKs do not turn them into transport timing tests.
                let fragment = if reply.body.len() > 32 * 1024 {
                    4093
                } else {
                    7
                };
                for chunk in reply.body.as_bytes().chunks(fragment) {
                    if socket.write_all(chunk).await.is_err() {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
                if reply.hold {
                    // Held until the client gives up (or 30 seconds), so the next request is
                    // answered at once after an interrupt.
                    let mut buffer = [0; 64];
                    let _ = tokio::time::timeout(Duration::from_secs(30), async {
                        while matches!(socket.read(&mut buffer).await, Ok(n) if n > 0) {}
                    })
                    .await;
                }
            }
        });
        Self {
            endpoint,
            requests,
            task,
        }
    }
}

async fn request(socket: &mut TcpStream) -> (String, Value) {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let end = loop {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
        if let Some(i) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
            break i + 4;
        }
        assert!(bytes.len() < 4 * 1024 * 1024);
    };
    let headers = String::from_utf8(bytes[..end].to_vec()).unwrap();
    let length = headers
        .lines()
        .find_map(|line| {
            line.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .map(|(_, v)| v.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    while bytes.len() < end + length {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
    }
    (
        headers,
        serde_json::from_slice(&bytes[end..end + length]).unwrap(),
    )
}

fn configure(rig: &TestRig, gateway: &Gateway, session: &str, cwd: &str) {
    // A deliberately absent external agent proves this route has no CLI dependency.
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services.native.config.update(&json!({"endpoint":gateway.endpoint,"model":"company/arbitrary-model","apiKey":"mock-native-secret","embeddingModel":null})).unwrap();
    rig.services.connections.add("native-window");
    rig.services
        .sessions
        .subscribe("native-window", session, Some(cwd));
}

/// A second runtime on the same paths, the way a restart builds one. It shares the rig's credential
/// store, because a real restart keeps the provider key where the host put it.
fn reload(rig: &TestRig) -> Arc<NativeRuntime> {
    let runtime = NativeRuntime::new(
        &rig.paths,
        rig.services.sessions.clone(),
        rig.services.tasks.clone(),
    );
    runtime
        .config
        .set_credential_store(rig.host.credential_store());
    runtime
}

fn turn(session: &str, cwd: &str, text: &str) -> Turn {
    Turn {
        operation: None,
        session_id: session.into(),
        working_dir: cwd.into(),
        content: text.into(),
        attachments: vec![],
        message_id: uuid::Uuid::new_v4().to_string(),
        mode: None,
        roots: vec![cwd.into()],
        goal: None,
        origin: None,
    }
}

fn events(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|e| e.kind == MessageType::ENGINE_EVENT.as_str())
        .filter_map(|e| e.payload)
        .collect()
}

async fn wait_event(rig: &TestRig, kind: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(e) = events(rig).into_iter().find(|e| e["event"]["type"] == kind) {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No {kind} event: {:?}", events(rig)))
}

fn answer(runtime: &NativeRuntime, record: &Value, approved: bool) -> Result<(), String> {
    runtime.answer(
        record["sessionId"].as_str().unwrap(),
        record["runId"].as_str().unwrap(),
        record["event"]["requestId"].as_str().unwrap(),
        record["event"]["toolCallId"].as_str().unwrap(),
        approved,
    )
}

#[tokio::test]
async fn native_mcp_provider_permission_exactly_once_round_trip_and_raw_reload() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    for mode in ["normal", "isError", "rpcError"] {
        let rig = TestRig::new();
        let cwd = rig.project_dir(&format!("native-mcp-{mode}"));
        let session = format!("native-mcp-{mode}");
        let mcp = Mock::new(mode).await;
        let s = create(&rig.services.native.mcp, &mcp.url);
        enable(&rig.services.native.mcp, &s);
        let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
        let gateway = Gateway::new(vec![
            Reply::tools(vec![("external-call", &name, json!({"value":3}))]),
            Reply::final_text("Observed the actual result"),
        ])
        .await;
        configure(&rig, &gateway, &session, &cwd);
        let native = rig.services.native.clone();
        let request = turn(&session, &cwd, "Run the discovered tool");
        let running = tokio::spawn(async move { native.execute(request, "mcp-task").await });
        let permission = wait_event(&rig, "permission_requested").await;
        assert_eq!(mcp.calls(), 0);
        assert_eq!(permission["event"]["preview"]["tool"], "mcp");
        assert_eq!(
            permission["event"]["preview"]["originalToolName"],
            "external/mutate"
        );
        assert_eq!(
            permission["event"]["preview"]["arguments"],
            json!({"value":3})
        );
        assert!(rig
            .services
            .native
            .answer(
                &session,
                "wrong-run",
                permission["event"]["requestId"].as_str().unwrap(),
                "external-call",
                true
            )
            .is_err());
        assert_eq!(mcp.calls(), 0);
        answer(&rig.services.native, &permission, true).unwrap();
        running.await.unwrap().unwrap();
        assert_eq!(mcp.calls(), 1);
        let requests = gateway.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        let records = rig.services.native.store.read(&cwd, &session).unwrap();
        assert_eq!(records, events(&rig));
        let snapshot = records
            .iter()
            .find(|r| r["event"]["type"] == "toolset_snapshot")
            .unwrap();
        assert_eq!(requests[0]["tools"], snapshot["event"]["definitions"]);
        assert_eq!(requests[1]["tools"], requests[0]["tools"]);
        let result = records
            .iter()
            .find(|r| r["event"]["type"] == "tool_result")
            .unwrap();
        assert_eq!(
            result["event"]["outcome"],
            if mode == "rpcError" {
                "error"
            } else {
                "completed"
            }
        );
        assert_eq!(result["event"]["isError"], mode != "normal");
        let raw = records
            .iter()
            .find(|r| r["event"]["method"] == "tools/call")
            .unwrap();
        assert!(raw["event"]["raw"].get("extension").is_some());
        let state = rig
            .services
            .native
            .compaction
            .state(
                &rig.services.native,
                &cwd,
                &session,
                &super::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap(),
            )
            .unwrap();
        assert_eq!(state["accounting"]["toolsetSource"], "last_request");
        assert_eq!(state["accounting"]["toolsetStale"], false);
        assert_eq!(
            state["accounting"]["contextJsonBytes"],
            super::provider::context_bytes(
                &super::store::messages(&records).unwrap(),
                snapshot["event"]["definitions"].as_array().unwrap()
            )
        );
        let before_requests = mcp.requests.lock().unwrap().len();
        rig.services.native.mcp.mutate("update",&json!({"serverId":s["id"],"revision":s["revision"],"name":"Renamed fixture","config":s["config"]})).unwrap();
        let stale = rig
            .services
            .native
            .compaction
            .state(
                &rig.services.native,
                &cwd,
                &session,
                &super::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap(),
            )
            .unwrap();
        assert_eq!(stale["accounting"]["toolsetStale"], true);
        assert_eq!(mcp.requests.lock().unwrap().len(), before_requests);
        assert_eq!(
            rig.services.native.store.read(&cwd, &session).unwrap(),
            records
        );
        let next = requests[1].to_string();
        if mode != "rpcError" {
            assert!(
                next.contains("first")
                    && next.contains("second")
                    && next.contains("structuredContent")
                    && next.contains("42")
            );
            assert!(!next.contains("BASE64_MUST_NOT_REACH_MODEL"));
        }
        let intent = records
            .iter()
            .position(|r| r["event"]["type"] == "tool_intent")
            .unwrap();
        let started = records
            .iter()
            .position(|r| r["event"]["type"] == "tool_started")
            .unwrap();
        let response = records
            .iter()
            .position(|r| r["event"]["method"] == "tools/call")
            .unwrap();
        assert!(intent < started && started < response);
        // The session waits for the chat's next turn, and ends with the chat.
        assert!(!mcp
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|(h, _)| h.starts_with("DELETE ")));
        rig.services.native.mcp.close_chat(&session);
        tokio::time::timeout(Duration::from_secs(30), async {
            while !mcp
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|(h, _)| h.starts_with("DELETE "))
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn native_mcp_unknown_call_is_never_sent_again_and_the_model_goes_on_told_of_it() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    for mode in [
        "disconnect",
        "hold",
        "nullCall",
        "badContent",
        "badIsError",
        "badRpcError",
    ] {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-mcp-unknown");
        let session = "native-mcp-unknown";
        let mcp = Mock::new(mode).await;
        let s = create(&rig.services.native.mcp, &mcp.url);
        enable(&rig.services.native.mcp, &s);
        let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
        let gateway = Gateway::new(vec![
            Reply::tools(vec![
                ("uncertain-call", &name, json!({"value":1})),
                ("sibling-call", &name, json!({"value":2})),
            ]),
            Reply::final_text("I will inspect it first."),
        ])
        .await;
        configure(&rig, &gateway, session, &cwd);
        let native = rig.services.native.clone();
        let request = turn(session, &cwd, "Call external tool");
        let running = tokio::spawn(async move { native.execute(request, "mcp-unknown").await });
        let permission = wait_event(&rig, "permission_requested").await;
        answer(&rig.services.native, &permission, true).unwrap();
        if mode == "hold" {
            tokio::time::timeout(Duration::from_secs(5), async {
                while mcp.calls() == 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            rig.services.native.stop(session);
        }
        // The user's Stop still ends the turn. Otherwise it goes on, and this reply's other call,
        // decided before the outcome was unknown, does not run.
        let result = running.await.unwrap();
        assert_eq!(result.is_err(), mode == "hold", "{mode}: {result:?}");
        assert_eq!(mcp.calls(), 1, "{mode}");
        let requests = gateway.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), if mode == "hold" { 1 } else { 2 }, "{mode}");
        if mode != "hold" {
            // An unanswered call would get the next request refused, so the reply is not in the view.
            let sent = requests[1].to_string();
            assert!(!sent.contains("uncertain-call\",\"type") && !sent.contains("sibling-call"));
            assert!(sent.contains("unknown outcome"), "{mode}");
        }
        let records = rig.services.native.store.read(&cwd, session).unwrap();
        assert!(records
            .iter()
            .any(|r| r["event"]["type"] == "mcp_uncertain"));
        assert!(records.iter().any(|r| r["event"]["outcome"] == "unknown"));
        let messages = super::store::messages(&records).unwrap();
        assert!(messages.iter().any(|m| m["role"] == "system"
            && m["content"]
                .as_str()
                .is_some_and(|s| s.contains("unknown outcome") && s.contains("not be replayed"))));
        assert!(super::compaction::context::plan(&records).is_err());
    }
}

#[tokio::test]
async fn native_mcp_denial_config_change_and_plan_mode_do_not_dispatch() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    for behavior in ["deny", "disable", "plan"] {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-mcp-refusal");
        let session = "native-mcp-refusal";
        let mcp = Mock::new("normal").await;
        let s = create(&rig.services.native.mcp, &mcp.url);
        enable(&rig.services.native.mcp, &s);
        let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
        let replies = if behavior == "plan" {
            vec![Reply::final_text("Plan only")]
        } else {
            vec![
                Reply::tools(vec![("refused-call", &name, json!({"value":1}))]),
                Reply::final_text("Call refused"),
            ]
        };
        let gateway = Gateway::new(replies).await;
        configure(&rig, &gateway, session, &cwd);
        let native = rig.services.native.clone();
        let mut request = turn(session, &cwd, "External tool");
        if behavior == "plan" {
            request.mode = Some("plan".into());
        }
        let running = tokio::spawn(async move { native.execute(request, "mcp-refusal").await });
        if behavior != "plan" {
            let permission = wait_event(&rig, "permission_requested").await;
            if behavior == "deny" {
                answer(&rig.services.native, &permission, false).unwrap();
            } else {
                rig.services
                    .native
                    .mcp
                    .mutate(
                        "enable",
                        &json!({"serverId":s["id"],"revision":s["revision"],"enabled":false}),
                    )
                    .unwrap();
            }
        }
        let _ = running.await.unwrap();
        assert_eq!(mcp.calls(), 0);
        if behavior == "plan" {
            assert!(mcp.requests.lock().unwrap().is_empty());
            // Plan mode keeps the read-only file tools (the symbol tools among them) and the two
            // web readers: web_fetch and web_search change nothing on the machine and each still
            // asks for its own approval. It can also ask the user a question, offer a new chat, or
            // search the project's earlier chats.
            assert_eq!(
                gateway.requests.lock().unwrap()[0]["tools"]
                    .as_array()
                    .unwrap()
                    .len(),
                // Memory is on unless the user turned it off, and plan mode may save to it (a
                // save touches nothing in the project and always shows its card): its two tools.
                // The canvas and the notes are the chat's and the user's, never the project's.
                15 + super::delegation::definitions().len()
                    + super::memory::definitions().len()
                    + super::canvas::definitions().len()
                    + crate::notes::tools::definitions().len()
            );
        }
    }
}

#[tokio::test]
async fn native_mcp_legacy_sse_approval_idle_does_not_expire_the_session() {
    use super::mcp::{model_name, tests::Mock};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-legacy");
    let session = "native-mcp-legacy";
    let mcp = Mock::new("legacy").await;
    let s = rig
        .services
        .native
        .mcp
        .mutate(
            "create",
            &json!({"name":"Legacy fixture","config":{"type":"sse","url":mcp.url,"headers":{}}}),
        )
        .unwrap()["server"]
        .clone();
    super::mcp::tests::enable(&rig.services.native.mcp, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("legacy-call", &name, json!({"value":1}))]),
        Reply::final_text("Observed legacy result"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use legacy SSE tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-legacy").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert_eq!(mcp.calls(), 0);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.calls(), 1);
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(!rig
        .services
        .native
        .store
        .read(&cwd, session)
        .unwrap()
        .iter()
        .any(|r| r["event"]["type"] == "mcp_uncertain"));
}

#[tokio::test]
async fn native_mcp_stdio_approved_call_and_unknown_cancellation_reap_process_tree() {
    use super::mcp::{
        model_name,
        tests::{enable, stdio_config},
    };
    for hold in [false, true] {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-mcp-stdio-call");
        let session = "native-mcp-stdio-call";
        let installed = tempfile::tempdir().unwrap();
        let s = rig
            .services
            .native
            .mcp
            .mutate(
                "create",
                &json!({"name":"Stdio fixture","config":stdio_config(installed.path(),hold)}),
            )
            .unwrap()["server"]
            .clone();
        enable(&rig.services.native.mcp, &s);
        let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
        let mut replies = vec![Reply::tools(vec![(
            "stdio-call",
            &name,
            json!({"value":1}),
        )])];
        if !hold {
            replies.push(Reply::final_text("Observed stdio result"));
        }
        let gateway = Gateway::new(replies).await;
        configure(&rig, &gateway, session, &cwd);
        let native = rig.services.native.clone();
        let request = turn(session, &cwd, "Use stdio tool");
        let running = tokio::spawn(async move { native.execute(request, "mcp-stdio").await });
        let permission = wait_event(&rig, "permission_requested").await;
        let called = installed.path().join("called");
        assert!(!called.exists());
        answer(&rig.services.native, &permission, true).unwrap();
        if hold {
            tokio::time::timeout(Duration::from_secs(5), async {
                while !called.exists() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            rig.services.native.stop(session);
        }
        let result = running.await.unwrap();
        assert_eq!(result.is_err(), hold);
        assert_eq!(std::fs::read_to_string(called).unwrap(), "1");
        // A call with no answer ends the connection; a settled one waits for the chat's next turn.
        if hold {
            assert!(rig.services.cli.live().is_empty());
        } else {
            assert_eq!(rig.services.cli.live().len(), 1);
            rig.services.native.mcp.close_chat(session);
            tokio::time::timeout(Duration::from_secs(30), async {
                while !rig.services.cli.live().is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
        }
        assert_eq!(
            gateway.requests.lock().unwrap().len(),
            if hold { 1 } else { 2 }
        );
        let records = rig.services.native.store.read(&cwd, session).unwrap();
        assert_eq!(
            records
                .iter()
                .any(|r| r["event"]["type"] == "mcp_uncertain"),
            hold
        );
        if !hold {
            assert!(records
                .iter()
                .any(|r| r["event"]["raw"]["unknown"] == "stdio-kept"));
        }
    }
}

#[tokio::test]
async fn native_requests_use_the_edited_system_prompt_until_it_is_deleted() {
    let gateway = Gateway::new(vec![
        Reply::final_text("default"),
        Reply::final_text("edited"),
        Reply::final_text("restored"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("system-prompt");
    let session = "system-prompt";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    native
        .execute(turn(session, &cwd, "one"), "default")
        .await
        .unwrap();
    native.system_prompt.update("Only GIS work.").unwrap();
    native
        .execute(turn(session, &cwd, "two"), "edited")
        .await
        .unwrap();
    native.system_prompt.delete().unwrap();
    native
        .execute(turn(session, &cwd, "three"), "restored")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let first = |index: usize| requests[index]["messages"][0].clone();
    assert_eq!(
        first(0),
        json!({"role":"system","content":super::prompt::BASE})
    );
    assert_eq!(
        first(1),
        json!({"role":"system","content":"Only GIS work."})
    );
    assert_eq!(first(2), first(0));
    // The rest of the prompt stays: only the policy message is replaced.
    assert!(requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["content"]
            .as_str()
            .is_some_and(|s| s.contains("Workspace roots"))));
    assert!(!requests[1].to_string().contains("You are AI Bridge"));
}

#[tokio::test]
async fn native_checkpoint_post_install_failure_aborts_remaining_tools_and_provider_requests() {
    let gateway = Gateway::new(vec![Reply::tools(vec![
        (
            "first",
            "edit_file",
            json!({"path":"file","old_string":"dirty","new_string":"native"}),
        ),
        (
            "must-not-run",
            "write_file",
            json!({"path":"other","content":"forbidden"}),
        ),
    ])])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("checkpoint-fatal");
    let session = "checkpoint-fatal";
    configure(&rig, &gateway, session, &cwd);
    let path = std::path::Path::new(&cwd).join("file");
    std::fs::write(&path, "dirty").unwrap();
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    std::fs::create_dir_all(dir.join("checkpoints")).unwrap();
    std::fs::write(dir.join("checkpoints/.fail-after-install"), "").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "edit files");
    let running = tokio::spawn(async move { native.execute(request, "fatal-checkpoint").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    assert!(running
        .await
        .unwrap()
        .unwrap_err()
        .starts_with("CHECKPOINT_FATAL:"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "native");
    assert!(!std::path::Path::new(&cwd).join("other").exists());
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.iter().any(|r| r["event"]["type"] == "tool_result"
        && r["event"]["outcome"] == "unknown"
        && r["event"]["isError"] == true));
    assert_eq!(records.last().unwrap()["event"]["status"], "failed");
}

#[tokio::test]
async fn native_workflow_reads_searches_approves_edits_commands_and_reloads_raw_records() {
    let command = if cfg!(windows) {
        "[IO.File]::WriteAllText('command.txt','command ran');[Console]::Write('tested')"
    } else {
        "printf 'command ran' > command.txt; printf tested"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            ("list", "list_files", json!({})),
            ("read", "read_file", json!({"path":"code.txt"})),
            ("search", "search_files", json!({"query":"old"})),
            (
                "edit",
                "edit_file",
                json!({"path":"code.txt","old_string":"old","new_string":"new"}),
            ),
            ("command", "run_command", json!({"command":command})),
        ]),
        Reply::final_text("Tamam ✓"),
        Reply::final_text("Inspected restored workspace"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-workflow");
    let session = "native-workflow";
    configure(&rig, &gateway, session, &cwd);
    let code = std::path::Path::new(&cwd).join("code.txt");
    std::fs::write(&code, "old\r\n").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Read, fix and test this code");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    let mut approved = HashSet::new();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            for record in events(&rig) {
                if record["event"]["type"] == "permission_requested" {
                    let id = record["event"]["requestId"].as_str().unwrap().to_owned();
                    if approved.insert(id) {
                        assert!(record["event"]["preview"]["proposalId"].is_string());
                        answer(&rig.services.native, &record, true).unwrap();
                    }
                }
            }
            if running.is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(approved.len(), 2);
    assert_eq!(std::fs::read_to_string(&code).unwrap(), "new\r\n");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("command.txt")).unwrap(),
        "command ran"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records, events(&rig));
    assert!(records
        .windows(2)
        .all(|w| w[1]["seq"].as_u64().unwrap() == w[0]["seq"].as_u64().unwrap() + 1));
    assert!(records
        .iter()
        .any(|r| r["provider"]["raw"]["gateway_unknown"]["nested"] == json!([7, "kept"])));
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "usage" && r["event"]["usage"]["unknown_counter"] == 99));
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "assistant_message" && r["event"]["text"] == "Tamam ✓"));
    for call in ["edit", "command"] {
        let intent = records
            .iter()
            .position(|r| r["event"]["type"] == "tool_intent" && r["event"]["toolCallId"] == call)
            .unwrap();
        let result = records
            .iter()
            .position(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == call)
            .unwrap();
        assert!(intent < result);
    }
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1]["model"], "company/arbitrary-model");
        assert_eq!(
            requests[1]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["role"] == "tool")
                .count(),
            5
        );
        assert!(!records
            .iter()
            .map(Value::to_string)
            .collect::<String>()
            .contains("mock-native-secret"));
        assert!(rig.services.cli.live().pids().is_empty());
    }
    let reloaded = reload(&rig);
    assert_eq!(reloaded.store.read(&cwd, session).unwrap(), records);
    let checkpoint = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_started")
        .unwrap()["runId"]
        .as_str()
        .unwrap();
    let roots = super::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap();
    let preview = reloaded
        .checkpoints
        .preview(&reloaded, &cwd, session, checkpoint, &roots)
        .unwrap();
    assert_eq!(preview["canRestore"], true, "{preview}");
    let restored = reloaded
        .checkpoints
        .restore(
            &reloaded,
            &cwd,
            session,
            preview["previewId"].as_str().unwrap(),
            &roots,
        )
        .await
        .unwrap();
    assert_eq!(restored["status"], "completed");
    assert_eq!(std::fs::read_to_string(&code).unwrap(), "old\r\n");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("command.txt")).unwrap(),
        "command ran"
    );
    let after_restore = reloaded.store.read(&cwd, session).unwrap();
    assert_eq!(&after_restore[..records.len()], records.as_slice());
    reloaded
        .execute(
            turn(session, &cwd, "Inspect the restored workspace"),
            "after-restore",
        )
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[2]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["role"] == "system"
            && m["content"]
                .as_str()
                .is_some_and(|s| s.contains("Workspace file restore"))));
    assert_eq!(
        reloaded
            .store
            .read(&cwd, session)
            .unwrap()
            .iter()
            .filter(|r| r["event"]["type"] == "checkpoint_restore_finished")
            .count(),
        1
    );
}

#[tokio::test]
async fn native_denial_stale_cross_run_and_changed_file_never_mutate() {
    for mode in ["deny", "changed"] {
        let gateway = Gateway::new(vec![
            Reply::tools(vec![(
                "edit",
                "edit_file",
                json!({"path":"code","old_string":"old","new_string":"new"}),
            )]),
            Reply::final_text("Handled"),
        ])
        .await;
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-deny");
        let session = "native-deny";
        configure(&rig, &gateway, session, &cwd);
        let path = std::path::Path::new(&cwd).join("code");
        std::fs::write(&path, "old").unwrap();
        let native = rig.services.native.clone();
        let request = turn(session, &cwd, "edit");
        let running = tokio::spawn(async move { native.execute(request, "test-task").await });
        let permission = wait_event(&rig, "permission_requested").await;
        assert!(rig
            .services
            .native
            .answer(
                session,
                "wrong-run",
                permission["event"]["requestId"].as_str().unwrap(),
                "edit",
                true
            )
            .is_err());
        assert!(rig
            .services
            .native
            .answer(
                session,
                permission["runId"].as_str().unwrap(),
                permission["event"]["requestId"].as_str().unwrap(),
                "wrong-tool",
                true
            )
            .is_err());
        if mode == "changed" {
            std::fs::write(&path, "user change").unwrap();
        }
        answer(&rig.services.native, &permission, mode == "changed").unwrap();
        assert!(answer(&rig.services.native, &permission, true).is_err());
        tokio::time::timeout(Duration::from_secs(10), running)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            if mode == "changed" {
                "user change"
            } else {
                "old"
            }
        );
        let records = rig.services.native.store.read(&cwd, session).unwrap();
        assert!(records
            .iter()
            .any(|r| r["event"]["type"] == "tool_result" && r["event"]["isError"] == true));
        if mode == "deny" {
            assert!(!records.iter().any(|r| r["event"]["type"] == "tool_intent"));
        }
    }
}

#[tokio::test]
async fn native_stop_during_permission_resumes_without_replaying_uncertain_mutations() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "edit",
            "edit_file",
            json!({"path":"code","old_string":"old","new_string":"new"}),
        )]),
        Reply::final_text("Resumed safely"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-resume");
    let session = "native-resume";
    configure(&rig, &gateway, session, &cwd);
    let path = std::path::Path::new(&cwd).join("code");
    std::fs::write(&path, "old").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "edit");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert!(rig.services.native.stop(session));
    assert!(tokio::time::timeout(Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(answer(&rig.services.native, &permission, true).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    let reloaded = reload(&rig);
    reloaded
        .execute(
            turn(session, &cwd, "Continue after inspecting current files"),
            "resumed-task",
        )
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let messages = requests[1]["messages"].as_array().unwrap();
    assert!(messages
        .iter()
        .any(|m| m["role"] == "system" && m["content"].as_str().unwrap().contains("interrupted")));
    assert!(!messages.iter().any(|m| m.get("tool_calls").is_some()));
    assert!(!messages.iter().any(|m| m["role"] == "tool"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    let records = reloaded.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended")
            .count(),
        2
    );
}

#[tokio::test]
async fn native_stop_cancels_a_real_open_http_stream() {
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![Reply {
        body: format!("data: {partial}\n\n"),
        hold: true,
        status: 200,
        content_type: "text/event-stream",
    }])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-http-stop");
    let session = "native-http-stop";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "stream");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    wait_event(&rig, "text_delta").await;
    assert!(rig.services.native.stop(session));
    assert!(tokio::time::timeout(Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(!rig.services.native.active(session));
    assert!(events(&rig)
        .iter()
        .any(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "cancelled"));
}

#[tokio::test]
async fn native_steer_ends_the_open_stream_and_the_next_turn_reads_both_messages() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        let partial =
            json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
        let (mut first, _) = listener.accept().await.unwrap();
        let (_, body) = request(&mut first).await;
        seen.lock().unwrap().push(body);
        first.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 100000\r\nConnection: close\r\n\r\ndata: {partial}\n\n").as_bytes()).await.unwrap();
        let (mut second, _) = listener.accept().await.unwrap();
        let (_, body) = request(&mut second).await;
        seen.lock().unwrap().push(body);
        let reply = Reply::final_text("Read both").body;
        second.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",reply.len()).as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let gateway = Gateway {
        endpoint,
        requests,
        task,
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-steer");
    let session = "native-steer";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "first message");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    wait_event(&rig, "text_delta").await;
    rig.services.native.steer(session);
    tokio::time::timeout(Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!rig.services.native.active(session));
    assert!(events(&rig)
        .iter()
        .any(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "completed"));

    rig.services
        .native
        .execute(turn(session, &cwd, "steered message"), "next-task")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let conversation = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] != "system")
        .map(|m| m.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let (first, steered) = (
        conversation.find("first message").unwrap(),
        conversation.find("steered message").unwrap(),
    );
    assert!(first < steered);
    // Like Stop, a reply that was given up is not part of what the model reads.
    assert!(!conversation.contains("partial"));
}

#[tokio::test]
async fn native_steer_waits_for_the_tool_batch_and_makes_no_further_request() {
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "edit",
        "edit_file",
        json!({"path":"code","old_string":"old","new_string":"new"}),
    )])])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-steer-tool");
    let session = "native-steer-tool";
    configure(&rig, &gateway, session, &cwd);
    let path = std::path::Path::new(&cwd).join("code");
    std::fs::write(&path, "old").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "edit");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    rig.services.native.steer(session);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(rig.services.native.active(session));
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    assert!(events(&rig)
        .iter()
        .any(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == "edit"));
}

#[tokio::test]
async fn native_steer_leaves_the_goal_working_and_unjudged() {
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![Reply {
        body: format!("data: {partial}\n\n"),
        hold: true,
        status: 200,
        content_type: "text/event-stream",
    }])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-steer-goal");
    let session = "native-steer-goal";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut request = turn(session, &cwd, "work on it");
    request.goal = Some("the build passes".into());
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    wait_event(&rig, "text_delta").await;
    rig.services.native.steer(session);
    tokio::time::timeout(Duration::from_secs(3), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // A check of the goal would have been a second request.
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let goal = crate::native::goal::current(&records).unwrap();
    assert!(goal.working());
}

#[tokio::test]
async fn native_failed_queued_turn_never_ends_the_next_permission_wait() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let (first_seen, seen) = tokio::sync::oneshot::channel();
    let (fail_first, fail) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut first, _) = listener.accept().await.unwrap();
        request(&mut first).await;
        let _ = first_seen.send(());
        let _ = fail.await;
        first
            .write_all(b"HTTP/1.1 401 Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        drop(first);
        let (mut second, _) = listener.accept().await.unwrap();
        request(&mut second).await;
        let reply = Reply::tools(vec![(
            "second-edit",
            "edit_file",
            json!({"path":"code","old_string":"old","new_string":"new"}),
        )]);
        second.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.body.len(),reply.body).as_bytes()).await.unwrap();
    });
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-failed-queue");
    std::fs::write(std::path::Path::new(&cwd).join("code"), "old").unwrap();
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    rig.services
        .native
        .config
        .update(&json!({"endpoint":endpoint,"model":"fixture","apiKey":"mock-only","embeddingModel":null}))
        .unwrap();
    rig.services.connections.add("native-window");
    for (index, text) in [(1, "fail first"), (2, "edit second")] {
        rig.router().handle("native-window",crate::testing::envelope("SEND_MESSAGE",Some(&format!("send-{index}")),json!({"workingDir":cwd,"sessionId":"same-session","content":text,"userMessageId":format!("user-{index}")}))).await;
        if index == 1 {
            tokio::time::timeout(Duration::from_secs(5), async {
                while !rig.services.native.active("same-session") {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
        }
    }
    seen.await.unwrap();
    let _ = fail_first.send(());
    let permission = wait_event(&rig, "permission_requested").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let sent = rig.sink.sent_to("native-window");
    let second_start = sent
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == "STREAM_START")
        .nth(1)
        .unwrap()
        .0;
    assert!(sent[second_start + 1..]
        .iter()
        .all(|e| e.kind != "STREAM_END" && e.kind != "SERVICE_ERROR"));
    assert!(rig.services.native.active("same-session"));
    rig.services.engine.stop_session("same-session").await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while rig.services.native.active("same-session") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(answer(&rig.services.native, &permission, true).is_err());
    server.await.unwrap();
}

#[tokio::test]
async fn a_text_attachment_sent_through_the_real_send_path_reaches_the_model() {
    let gateway = Gateway::new(vec![Reply::final_text("noted")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-text-attachment");
    let file = std::path::Path::new(&cwd).join("notes.txt");
    let text = "the notes a user attached";
    std::fs::write(&file, text).unwrap();
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    rig.services
        .native
        .config
        .update(
            &json!({"endpoint":gateway.endpoint,"model":"fixture","apiKey":"mock-native-secret","embeddingModel":null}),
        )
        .unwrap();
    rig.services.connections.add("native-window");

    // Exactly what the composer sends: `SEND_MESSAGE` with the picked file's payload.
    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope(
                "SEND_MESSAGE",
                Some("send-text"),
                json!({
                    "workingDir":cwd,
                    "sessionId":"text-attachment",
                    "content":"look at this",
                    "userMessageId":"user-text",
                    "attachments":[{
                        "type":"file",
                        "fileName":"notes.txt",
                        "absolutePath":file.display().to_string(),
                    }],
                }),
            ),
        )
        .await;
    // The send is acknowledged as accepted, not refused.
    let sent = rig.sink.sent_to("native-window");
    let ack = sent
        .iter()
        .find(|e| {
            e.kind == "ACK"
                && e.payload
                    .as_ref()
                    .is_some_and(|payload| payload["requestId"] == json!("send-text"))
        })
        .expect("the send is acknowledged");
    assert!(
        ack.payload.as_ref().unwrap()["status"] != json!("error"),
        "{:?}",
        ack.payload
    );
    wait_event(&rig, "turn_ended").await;

    // The model receives the file's text in a clear delimiter.
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let body = requests[0].to_string();
    assert!(body.contains(text), "{body}");
    assert!(body.contains("<file path="), "{body}");
    assert!(body.contains("notes.txt"), "{body}");

    // The journal keeps the stored copy's path and hash, never the content twice: that is what the
    // transcript chip and a reloaded conversation read.
    let records = rig
        .services
        .native
        .store
        .read(&cwd, "text-attachment")
        .unwrap();
    let started = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap();
    let saved = &started["event"]["attachments"][0];
    assert_eq!(saved["type"], json!("file"));
    assert_eq!(saved["fileName"], json!("notes.txt"));
    assert_eq!(saved["sourcePath"], json!(file.display().to_string()));
    assert_eq!(saved["encoding"], json!("utf-8"));
    assert_eq!(saved["bytes"], json!(text.len()));
    let path = saved["path"].as_str().unwrap();
    assert!(path.starts_with("files/"), "{path}");
    assert_eq!(saved["sha256"].as_str().unwrap().len(), 64);
    let stored = rig
        .services
        .native
        .store
        .directory(&cwd, "text-attachment")
        .unwrap()
        .join(path);
    assert_eq!(std::fs::read_to_string(stored).unwrap(), text);
    assert!(!records
        .iter()
        .map(Value::to_string)
        .collect::<String>()
        .contains(text));
}

#[tokio::test]
async fn a_binary_attachment_is_refused_on_the_send_request() {
    // The gateway would answer if anything reached it; nothing may.
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-binary-attachment");
    let file = std::path::Path::new(&cwd).join("blob.bin");
    std::fs::write(&file, b"\x00\x01\x02not text\x00").unwrap();
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    rig.services
        .native
        .config
        .update(
            &json!({"endpoint":gateway.endpoint,"model":"fixture","apiKey":"mock-native-secret","embeddingModel":null}),
        )
        .unwrap();
    rig.services.connections.add("native-window");

    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope(
                "SEND_MESSAGE",
                Some("send-binary"),
                json!({
                    "workingDir":cwd,
                    "sessionId":"binary-attachment",
                    "content":"look at this",
                    "userMessageId":"user-binary",
                    "attachments":[{
                        "type":"file",
                        "fileName":"blob.bin",
                        "absolutePath":file.display().to_string(),
                    }],
                }),
            ),
        )
        .await;

    // The refusal comes back on that same request, before anything was acknowledged as sent.
    let sent = rig.sink.sent_to("native-window");
    let ack = sent
        .iter()
        .find(|e| {
            e.kind == "ACK"
                && e.payload
                    .as_ref()
                    .is_some_and(|payload| payload["requestId"] == json!("send-binary"))
        })
        .expect("the refusal is answered on the request");
    let payload = ack.payload.as_ref().unwrap();
    assert_eq!(payload["status"], json!("error"), "{payload}");
    assert!(
        payload["error"]
            .as_str()
            .unwrap()
            .contains("is not a text file; binary files are refused."),
        "{payload}"
    );
    // Nothing reached the model, no turn started, and the session was not even created.
    assert!(gateway.requests.lock().unwrap().is_empty());
    assert!(events(&rig).is_empty(), "{:?}", events(&rig));
    assert!(!rig.services.native.active("binary-attachment"));
    assert!(!rig
        .services
        .native
        .store
        .directory(&cwd, "binary-attachment")
        .unwrap()
        .exists());
}

#[tokio::test]
async fn native_malformed_tool_arguments_are_never_executed_and_mixed_sse_is_preserved() {
    let raw = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"bad","function":{"name":"write_file","arguments":"{broken"}}]},"finish_reason":"tool_calls"}],"unknown":"kept"});
    let gateway = Gateway::new(vec![Reply {
        body: format!(
            "data: {}\r\n\r\ndata: {raw}\n\ndata: [DONE]\n\n",
            json!({"choices":[],"usage":{"unknown":1,"prompt_tokens":-1,"completion_tokens":"five"}})
        ),
        hold: false,
        status: 200,
        content_type: "text/event-stream",
    },Reply::final_text("resumed safely"),Reply::final_text("after reload")])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-malformed");
    configure(&rig, &gateway, "malformed", &cwd);
    rig.services
        .native
        .execute(turn("malformed", &cwd, "write"), "test")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, "malformed").unwrap();
    assert!(records
        .iter()
        .any(|r| r["provider"]["raw"]["unknown"] == "kept"));
    assert!(!records.iter().any(
        |r| r["event"]["type"] == "tool_intent" || r["event"]["type"] == "permission_requested"
    ));
    let provider_message = records
        .iter()
        .find(|r| r["event"]["type"] == "provider_message")
        .unwrap();
    assert_eq!(
        provider_message["event"]["message"]["tool_calls"][0]["function"]["arguments"], "{broken",
        "the journal keeps the original provider call"
    );
    let result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("not valid JSON"));
    let roots = crate::native::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap();
    let accounting = rig
        .services
        .native
        .compaction
        .state(&rig.services.native, &cwd, "malformed", &roots)
        .unwrap()["accounting"]
        .clone();
    assert_eq!(accounting["lastProviderUsage"]["purpose"], "chat");
    assert_eq!(
        accounting["lastProviderUsage"]["model"],
        "company/arbitrary-model"
    );
    assert_eq!(accounting["lastProviderUsage"]["promptTokens"], 12);
    assert_eq!(accounting["lastProviderUsage"]["completionTokens"], 5);
    assert!(accounting["contextLimitTokens"].is_null());
    let reloaded = reload(&rig);
    reloaded
        .execute(
            turn("malformed", &cwd, "inspect and continue"),
            "resume-test",
        )
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let messages = requests[2]["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| message.get("tool_calls").is_some())
        .unwrap();
    assert_eq!(assistant["tool_calls"][0]["function"]["arguments"], "{}");
    assert!(messages.iter().any(|message| message["role"] == "tool"));
    assert!(messages
        .iter()
        .any(|message| message["content"] == "inspect and continue"));
}

#[tokio::test]
async fn native_redirect_never_forwards_credentials_to_another_listener() {
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let destination = format!("http://{}/leak", target.local_addr().unwrap());
    let endpoint = format!("http://{}/start", source.local_addr().unwrap());
    let redirect = tokio::spawn(async move {
        let (mut socket, _) = source.accept().await.unwrap();
        request(&mut socket).await;
        socket.write_all(format!("HTTP/1.1 307 Redirect\r\nLocation: {destination}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    });
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-redirect");
    rig.services
        .native
        .config
        .update(&json!({"endpoint":endpoint,"model":"fixture","apiKey":"mock-only","embeddingModel":null}))
        .unwrap();
    assert!(rig
        .services
        .native
        .execute(turn("redirect", &cwd, "hello"), "test")
        .await
        .is_err());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), target.accept())
            .await
            .is_err()
    );
    redirect.await.unwrap();
}

#[path = "compaction_tests.rs"]
mod compaction_tests;

fn earlier_turns(rig: &TestRig, cwd: &str, session: &str, count: usize) {
    let mut journal = rig.services.native.store.open(cwd, session).unwrap();
    for index in 0..count {
        let run = format!("earlier-{index}");
        journal
            .append(
                &run,
                json!({"type":"turn_started","messageId":format!("user-{index}"),"content":format!("historical turn {index} {}", "context detail ".repeat(200))}),
                None,
            )
            .unwrap();
        journal
            .append(
                &run,
                json!({"type":"assistant_message","messageId":format!("answer-{index}"),"text":format!("historical answer {index}")}),
                None,
            )
            .unwrap();
        journal
            .append(
                &run,
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
    }
}

const OVERFLOW_BODY: &str = r#"{"error":{"message":"This model's maximum context length is 4096 tokens","code":"context_length_exceeded"}}"#;

#[tokio::test]
async fn native_context_overflow_compacts_automatically_once_and_retries() {
    let gateway = Gateway::new(vec![
        Reply::error(400, OVERFLOW_BODY),
        Reply::final_text("Goal: SUMMARY TEXT"),
        Reply::final_text("ANSWER AFTER COMPACTION"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-auto-compaction");
    let session = "auto-compaction";
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    let native = rig.services.native.clone();
    let result = native
        .execute(
            turn(session, &cwd, "continue after compaction"),
            "auto-task",
        )
        .await;
    assert!(result.is_ok(), "{result:?}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let started = records
        .iter()
        .find(|r| r["event"]["type"] == "compaction_started")
        .expect("automatic compaction started");
    assert_eq!(started["event"]["trigger"], "automatic");
    let committed = records
        .iter()
        .find(|r| r["event"]["type"] == "compaction_committed")
        .expect("automatic compaction committed");
    assert_eq!(committed["event"]["trigger"], "automatic");
    assert_eq!(committed["event"]["summary"], "Goal: SUMMARY TEXT");
    assert_eq!(committed["event"]["compactedTurnCount"], 1);
    assert!(records.iter().any(|r| {
        r["event"]["type"] == "assistant_message" && r["event"]["text"] == "ANSWER AFTER COMPACTION"
    }));
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended")
            .count(),
        4
    );
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3, "{requests:?}");
    // The chat's own request up to the cut, then one instruction: the provider has it cached.
    assert_eq!(requests[1]["tools"], requests[0]["tools"]);
    assert!(
        requests[1]["messages"].as_array().unwrap().last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("historical record")
    );
    assert!(requests[2]["messages"].to_string().contains("SUMMARY TEXT"));
}

#[tokio::test]
async fn failed_automatic_compaction_keeps_the_conversation_usable() {
    let gateway = Gateway::new(vec![
        Reply::error(400, OVERFLOW_BODY),
        // The summary in place, the same with its notice as a user message, then the serialized form.
        Reply::error(400, r#"{"error":{"message":"summary endpoint failed"}}"#),
        Reply::error(400, r#"{"error":{"message":"summary endpoint failed"}}"#),
        Reply::error(400, r#"{"error":{"message":"summary endpoint failed"}}"#),
        Reply::final_text("RECOVERED TURN"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-auto-compaction-failure");
    let session = "auto-failure";
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    let native = rig.services.native.clone();
    let error = native
        .execute(turn(session, &cwd, "too long"), "auto-failure")
        .await
        .unwrap_err();
    assert!(
        error.contains("Automatic context compaction did not complete"),
        "{error}"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.iter().any(
        |r| r["event"]["type"] == "compaction_started" && r["event"]["trigger"] == "automatic"
    ));
    let finished = records
        .iter()
        .find(|r| r["event"]["type"] == "compaction_finished")
        .expect("automatic compaction finished");
    assert_eq!(finished["event"]["status"], "failed");
    assert_eq!(finished["event"]["trigger"], "automatic");
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "compaction_committed"));
    assert!(!native.active(session));
    let recovered = native
        .execute(turn(session, &cwd, "try again"), "auto-failure-2")
        .await;
    assert!(recovered.is_ok(), "{recovered:?}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.iter().any(
        |r| r["event"]["type"] == "assistant_message" && r["event"]["text"] == "RECOVERED TURN"
    ));
}

#[tokio::test]
async fn a_summary_source_too_big_even_cut_short_is_narrowed_to_its_newest_part() {
    // A refusal that says how big the request was, as vLLM's does.
    const SAID: &str = r#"{"error":{"message":"This model's maximum context length is 60000 tokens. However, you requested 0 output tokens and your prompt contains at least 100000 input tokens, for a total of at least 100000 tokens.","code":"context_length_exceeded"}}"#;
    let mut replies = vec![
        // The turn, then the summary in place.
        Reply::error(400, SAID),
        Reply::error(400, SAID),
    ];
    // The serialized source whole, then with its strings cut to 8 KiB, 2 KiB and 512 bytes.
    replies.extend((0..4).map(|_| Reply::error(400, SAID)));
    replies.push(Reply::final_text("Goal: NARROWED SUMMARY"));
    replies.push(Reply::final_text("ANSWER AFTER NARROWING"));
    let gateway = Gateway::new(replies).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-narrowed-summary");
    let session = "narrowed-summary";
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 120);
    let result = rig
        .services
        .native
        .execute(turn(session, &cwd, "go on"), "narrowed")
        .await;
    assert!(result.is_ok(), "{result:?}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let committed = records
        .iter()
        .find(|r| r["event"]["type"] == "compaction_committed")
        .expect("the narrowed summary committed");
    assert_eq!(committed["event"]["summary"], "Goal: NARROWED SUMMARY");
    assert!(records.iter().any(|r| {
        r["event"]["type"] == "assistant_message" && r["event"]["text"] == "ANSWER AFTER NARROWING"
    }));
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 8, "{requests:?}");
    let source = |index: usize| {
        requests[index]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (cut_short, narrowed) = (source(5), source(6));
    assert!(!cut_short.contains("left out to fit the context window; this summary"));
    assert!(
        narrowed.len() < cut_short.len() / 2,
        "{} {}",
        narrowed.len(),
        cut_short.len()
    );
    assert!(narrowed.contains("earlier entries left out to fit the context window"));
    // Where the history began, and its newest part.
    assert!(narrowed.contains("historical turn 0 "));
    assert!(narrowed.contains("historical turn 117 "));
    assert!(!narrowed.contains("historical turn 60 "));
}

#[tokio::test]
async fn one_long_turn_runs_past_any_number_of_full_contexts() {
    let mut replies = vec![];
    for round in 0..3 {
        for step in 0..4 {
            replies.push(Reply::tools(vec![(
                ["a", "b", "c", "d"][step],
                "list_files",
                json!({}),
            )]));
        }
        replies.push(Reply::error(400, OVERFLOW_BODY));
        replies.push(Reply::final_text(
            ["Goal: SUMMARY 0", "Goal: SUMMARY 1", "Goal: SUMMARY 2"][round],
        ));
    }
    replies.push(Reply::final_text("DONE"));
    let gateway = Gateway::new(replies).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-long-turn");
    let session = "long-turn";
    configure(&rig, &gateway, session, &cwd);
    for name in ["one.txt", "two.txt", "three.txt"] {
        std::fs::write(std::path::Path::new(&cwd).join(name), "text").unwrap();
    }
    rig.services
        .native
        .execute(turn(session, &cwd, "the one request"), "long")
        .await
        .unwrap();
    // Read back through the validation every later request and restart goes through.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let commits: Vec<_> = records
        .iter()
        .filter(|r| r["event"]["type"] == "compaction_committed")
        .collect();
    assert_eq!(commits.len(), 3);
    assert!(commits.iter().all(|c| c["event"]["withinTurn"] == true));
    assert!(commits.windows(2).all(|pair| {
        pair[0]["event"]["coveredThroughSeq"].as_u64()
            < pair[1]["event"]["coveredThroughSeq"].as_u64()
    }));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");

    let requests = gateway.requests.lock().unwrap();
    let last = requests.last().unwrap()["messages"].as_array().unwrap();
    let text = serde_json::to_string(last).unwrap();
    assert!(text.contains("SUMMARY 2"));
    assert!(!text.contains("SUMMARY 1"));
    let users: Vec<_> = last.iter().filter(|m| m["role"] == "user").collect();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["content"], "the one request");
    // Every tool result the model sees answers the call right before it.
    for (index, message) in last.iter().enumerate() {
        if message["role"] == "tool" {
            let call = &last[index - 1]["tool_calls"][0]["id"];
            assert_eq!(*call, message["tool_call_id"]);
        }
    }
}

#[tokio::test]
async fn an_overflow_with_nothing_left_to_summarize_ends_the_turn_and_says_so() {
    let gateway = Gateway::new(vec![Reply::error(400, OVERFLOW_BODY)]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-nothing-to-summarize");
    let session = "nothing-to-summarize";
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "far too long"), "nothing")
        .await
        .unwrap_err();
    assert!(
        error.contains("Automatic context compaction did not complete"),
        "{error}"
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn generic_provider_errors_never_start_an_automatic_compaction() {
    // Two replies: a refused request is sent once more with its late system messages as user
    // messages, which is the only second try a generic 400 gets.
    let refused = || Reply::error(400, r#"{"error":{"message":"invalid api key"}}"#);
    let gateway = Gateway::new(vec![refused(), refused()]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-auto-compaction-generic");
    let session = "generic-error";
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "fails"), "generic-task")
        .await
        .unwrap_err();
    assert!(error.starts_with("Provider returned HTTP 400."), "{error}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!records.iter().any(|r| r["event"]["type"]
        .as_str()
        .is_some_and(|t| t.starts_with("compaction_"))));
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn native_mcp_resource_read_requires_exact_approval_and_preserves_originals() {
    use super::mcp::tests::{create, enable, Mock};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-resources");
    let session = "native-mcp-resources".to_string();
    let mcp = Mock::new("resources").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let server_id = s["id"].as_str().unwrap().to_owned();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("list-resources", "list_mcp_resources", json!({}))]),
        Reply::tools(vec![(
            "read-resource",
            "read_mcp_resource",
            json!({"serverId": server_id, "uri": "fixture://a"}),
        )]),
        Reply::final_text("Read the resource"),
    ])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(&session, &cwd, "Inspect the MCP resources");
    let running = tokio::spawn(async move { native.execute(request, "resource-task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert_eq!(permission["event"]["preview"]["tool"], "mcp_resource");
    assert_eq!(permission["event"]["preview"]["uri"], "fixture://a");
    assert_eq!(permission["event"]["preview"]["resourceName"], "Alpha");
    assert_eq!(mcp.resource_calls(), 0);
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.resource_calls(), 1);
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let list = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["name"] == "list_mcp_resources")
        .unwrap();
    let listed = list["event"]["content"]["content"].as_str().unwrap();
    assert!(
        listed.contains("fixture://a") && listed.contains("fixture://c"),
        "{listed}"
    );
    let read = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["name"] == "read_mcp_resource")
        .unwrap();
    assert_eq!(read["event"]["outcome"], "completed");
    let content = read["event"]["content"]["content"].as_str().unwrap();
    assert!(content.contains("resource text"), "{content}");
    assert!(!content.contains("BASE64_SECRET"), "{content}");
    assert!(content.contains("image/png"), "{content}");
    let raw = records
        .iter()
        .find(|r| r["event"]["method"] == "resources/read")
        .unwrap();
    assert_eq!(
        raw["event"]["raw"]["result"]["contents"][1]["blob"],
        "BASE64_SECRET"
    );
    let snapshot = records
        .iter()
        .find(|r| r["event"]["type"] == "toolset_snapshot")
        .unwrap();
    let definitions = snapshot["event"]["definitions"].to_string();
    assert!(definitions.contains("list_mcp_resources"));
    assert!(definitions.contains("read_mcp_resource"));
    assert_eq!(snapshot["event"]["resources"].as_array().unwrap().len(), 3);
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0]["tools"]
        .to_string()
        .contains("read_mcp_resource"));
}

#[tokio::test]
async fn a_denied_mcp_resource_read_never_reaches_the_server() {
    use super::mcp::tests::{create, enable, Mock};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-resource-denied");
    let session = "native-mcp-resource-denied".to_string();
    let mcp = Mock::new("resources").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let server_id = s["id"].as_str().unwrap().to_owned();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "read-resource",
            "read_mcp_resource",
            json!({"serverId": server_id, "uri": "fixture://a"}),
        )]),
        Reply::final_text("The read was refused"),
    ])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(&session, &cwd, "Read the resource");
    let running = tokio::spawn(async move { native.execute(request, "resource-denied").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.resource_calls(), 0);
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let read = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["name"] == "read_mcp_resource")
        .unwrap();
    assert_eq!(read["event"]["outcome"], "not_started");
    assert!(records
        .iter()
        .all(|r| r["event"]["type"] != "mcp_uncertain"));
}

fn refuse_the_journal(rig: &TestRig, cwd: &str, session: &str) -> std::path::PathBuf {
    let marker = rig
        .services
        .native
        .store
        .directory(cwd, session)
        .unwrap()
        .join(".fail-journal-write");
    std::fs::write(&marker, "").unwrap();
    marker
}

#[tokio::test]
async fn an_mcp_resource_read_waits_for_the_disk_and_is_sent_once_when_it_works() {
    use super::mcp::tests::{create, enable, Mock};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-resource-disk");
    let session = "native-mcp-resource-disk".to_string();
    let mcp = Mock::new("resources").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let server_id = s["id"].as_str().unwrap().to_owned();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "read-resource",
            "read_mcp_resource",
            json!({"serverId": server_id, "uri": "fixture://a"}),
        )]),
        Reply::final_text("Read it"),
    ])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(&session, &cwd, "Read the resource");
    let running = tokio::spawn(async move { native.execute(request, "resource-disk").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let marker = refuse_the_journal(&rig, &cwd, &session);
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        mcp.resource_calls(),
        0,
        "the server hears of the read only once its intent is on disk"
    );
    assert!(rig.services.native.active(&session));
    std::fs::remove_file(&marker).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(mcp.resource_calls(), 1);
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let reads: Vec<_> = records
        .iter()
        .filter(|r| {
            r["event"]["type"] == "tool_result" && r["event"]["name"] == "read_mcp_resource"
        })
        .collect();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0]["event"]["outcome"], "completed");
}

#[tokio::test]
async fn an_mcp_resource_read_stopped_while_the_disk_refuses_never_reaches_the_server() {
    use super::mcp::tests::{create, enable, Mock};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-resource-disk-stop");
    let session = "native-mcp-resource-disk-stop".to_string();
    let mcp = Mock::new("resources").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let server_id = s["id"].as_str().unwrap().to_owned();
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "read-resource",
        "read_mcp_resource",
        json!({"serverId": server_id, "uri": "fixture://a"}),
    )])])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(&session, &cwd, "Read the resource");
    let running = tokio::spawn(async move { native.execute(request, "resource-disk-stop").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let marker = refuse_the_journal(&rig, &cwd, &session);
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(rig.services.native.stop(&session));
    assert!(tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert_eq!(mcp.resource_calls(), 0);
    let dir = rig.services.native.store.directory(&cwd, &session).unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !dir.join("journal.held.jsonl").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("what was held went to its own file");
    std::fs::remove_file(&marker).unwrap();
    drop(rig.services.native.store.open(&cwd, &session).unwrap());
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let read = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["name"] == "read_mcp_resource")
        .unwrap();
    assert_eq!(read["event"]["outcome"], "not_started");
    assert_eq!(mcp.resource_calls(), 0);
}

#[tokio::test]
async fn mcp_sampling_waits_for_the_disk_before_the_provider_and_answers_the_server_once() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-sampling-disk");
    let session = "native-mcp-sampling-disk";
    let (installed, _, name) = install_sampling_server(&rig, "normal").await;
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("sample-1", &name, json!({}))]),
        Reply::final_text("sampled-ok"),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use the sampling tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-sampling-disk").await });
    let tool = wait_named_permission(&rig, &name).await;
    answer(&rig.services.native, &tool, true).unwrap();
    let sampling = wait_named_permission(&rig, "mcp_sampling").await;
    let marker = refuse_the_journal(&rig, &cwd, session);
    answer(&rig.services.native, &sampling, true).unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        gateway.requests.lock().unwrap().len(),
        1,
        "no sampling request while its approval is only in memory"
    );
    assert!(!installed.path().join("sampling-result").exists());
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(
        wait_text(&installed.path().join("sampling-result")).await,
        "sampled-ok"
    );
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let sampled: Vec<_> = records
        .iter()
        .filter(|record| record["event"]["type"] == "mcp_sampling")
        .collect();
    assert_eq!(sampled.len(), 1);
    assert_eq!(sampled[0]["event"]["outcome"], "completed");
}
async fn wait_named_permission(rig: &TestRig, name: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(event) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested" && event["event"]["name"] == name
            }) {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No permission for {name}: {:?}", events(rig)))
}

async fn wait_text(path: &std::path::Path) -> String {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(path) {
                if !text.is_empty() {
                    return text;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No server answer at {}", path.display()))
}

async fn install_sampling_server(rig: &TestRig, mode: &str) -> (tempfile::TempDir, Value, String) {
    use super::mcp::{
        model_name,
        tests::{enable, sampling_stdio_config},
    };
    let installed = tempfile::tempdir().unwrap();
    let server = rig
        .services
        .native
        .mcp
        .mutate(
            "create",
            &json!({"name":"Sampling fixture","config":sampling_stdio_config(installed.path(),mode)}),
        )
        .unwrap()["server"]
        .clone();
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/sample");
    (installed, server, name)
}

#[tokio::test]
async fn native_mcp_stdio_sampling_approval_provider_evidence_and_no_transcript_insertion() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-sampling-approve");
    let session = "native-mcp-sampling-approve";
    let (installed, server, name) = install_sampling_server(&rig, "normal").await;
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("sample-1", &name, json!({}))]),
        Reply::final_text("sampled-ok"),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use the sampling tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-sampling").await });
    let tool = wait_named_permission(&rig, &name).await;
    answer(&rig.services.native, &tool, true).unwrap();
    let sampling = wait_named_permission(&rig, "mcp_sampling").await;
    let preview = &sampling["event"]["preview"];
    assert_eq!(preview["tool"], "mcp_sampling");
    assert_eq!(preview["serverId"], server["id"]);
    assert_eq!(preview["serverRequestId"], 777);
    assert_eq!(preview["configRevision"], server["revision"]);
    assert_eq!(preview["transport"], "stdio");
    assert_eq!(preview["provider"]["model"], "company/arbitrary-model");
    assert_eq!(preview["provider"]["endpoint"], gateway.endpoint);
    assert_eq!(preview["includeContext"], "none");
    assert_eq!(preview["maxTokens"], 4096);
    assert_eq!(preview["systemPrompt"], "Be terse.");
    assert_eq!(
        preview["messages"],
        json!([{"role":"user","content":{"type":"text","text":"Pick a word"}}])
    );
    assert!(preview["warning"].as_str().unwrap().contains("bills"));
    answer(&rig.services.native, &sampling, true).unwrap();
    assert_eq!(
        wait_text(&installed.path().join("sampling-result")).await,
        "sampled-ok"
    );
    running.await.unwrap().unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1]["max_tokens"], 4096);
    assert!(requests[1].get("tools").is_none());
    assert_eq!(
        requests[1]["messages"],
        json!([
            {"role":"system","content":"Be terse."},
            {"role":"user","content":"Pick a word"}
        ])
    );
    assert!(
        !requests[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["role"] == "assistant" && message["content"] == "sampled-ok"),
        "sampling text must not become an assistant message"
    );
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let event = records
        .iter()
        .find(|record| record["event"]["type"] == "mcp_sampling")
        .unwrap();
    assert_eq!(event["event"]["outcome"], "completed");
    assert_eq!(
        event["event"]["serverRequest"]["params"]["maxTokens"],
        99999
    );
    assert_eq!(event["event"]["responseBytes"], 10);
    assert_eq!(
        event["event"]["responseSha256"],
        super::mcp::digest(b"sampled-ok")
    );
    assert_eq!(event["event"]["usage"]["completion_tokens"], 5);
    let provider = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "provider_request"
                && record["event"]["purpose"] == "sampling"
        })
        .unwrap();
    assert_eq!(
        event["event"]["providerRequestId"],
        provider["event"]["requestId"]
    );
}

#[tokio::test]
async fn native_mcp_stdio_sampling_deny_refuses_without_a_provider_request() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-sampling-deny");
    let session = "native-mcp-sampling-deny";
    let (installed, _, name) = install_sampling_server(&rig, "normal").await;
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("sample-1", &name, json!({}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use the sampling tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-sampling").await });
    let tool = wait_named_permission(&rig, &name).await;
    answer(&rig.services.native, &tool, true).unwrap();
    let sampling = wait_named_permission(&rig, "mcp_sampling").await;
    answer(&rig.services.native, &sampling, false).unwrap();
    assert_eq!(
        wait_text(&installed.path().join("sampling-result")).await,
        "error:-32000"
    );
    running.await.unwrap().unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let event = records
        .iter()
        .find(|record| record["event"]["type"] == "mcp_sampling")
        .unwrap();
    assert_eq!(event["event"]["outcome"], "denied");
    assert_eq!(event["event"]["providerRequestId"], "");
}

#[tokio::test]
async fn native_mcp_stdio_sampling_refuses_exported_context_and_nontext_without_approval() {
    for mode in ["include-context", "nontext"] {
        let rig = TestRig::new();
        let cwd = rig.project_dir(&format!("native-mcp-sampling-{mode}"));
        let session = format!("native-mcp-sampling-{mode}");
        let (installed, _, name) = install_sampling_server(&rig, mode).await;
        let gateway = Gateway::new(vec![
            Reply::tools(vec![("sample-1", &name, json!({}))]),
            Reply::final_text("done"),
        ])
        .await;
        configure(&rig, &gateway, &session, &cwd);
        let native = rig.services.native.clone();
        let request = turn(&session, &cwd, "Use the sampling tool");
        let running = tokio::spawn(async move { native.execute(request, "mcp-sampling").await });
        let tool = wait_named_permission(&rig, &name).await;
        answer(&rig.services.native, &tool, true).unwrap();
        assert_eq!(
            wait_text(&installed.path().join("sampling-result")).await,
            "error:-32602"
        );
        running.await.unwrap().unwrap();
        assert_eq!(gateway.requests.lock().unwrap().len(), 2);
        assert!(!events(&rig)
            .iter()
            .any(|event| event["event"]["name"] == "mcp_sampling"));
        let records = rig.services.native.store.read(&cwd, &session).unwrap();
        let event = records
            .iter()
            .find(|record| record["event"]["type"] == "mcp_sampling")
            .unwrap();
        assert_eq!(event["event"]["outcome"], "refused");
        assert_eq!(event["event"]["providerRequestId"], "");
    }
}

#[tokio::test]
async fn native_mcp_stdio_sampling_provider_failure_answers_the_server_and_never_retries() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-sampling-failure");
    let session = "native-mcp-sampling-failure";
    let (installed, _, name) = install_sampling_server(&rig, "normal").await;
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("sample-1", &name, json!({}))]),
        Reply::error(400, "boom"),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use the sampling tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-sampling").await });
    let tool = wait_named_permission(&rig, &name).await;
    answer(&rig.services.native, &tool, true).unwrap();
    let sampling = wait_named_permission(&rig, "mcp_sampling").await;
    answer(&rig.services.native, &sampling, true).unwrap();
    assert_eq!(
        wait_text(&installed.path().join("sampling-result")).await,
        "error:-32000"
    );
    running.await.unwrap().unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let events: Vec<_> = records
        .iter()
        .filter(|record| record["event"]["type"] == "mcp_sampling")
        .collect();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["event"]["outcome"], "failed");
    assert!(events[0]["event"]["error"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("provider"));
}

#[tokio::test]
async fn native_mcp_stdio_sampling_is_cancelled_with_the_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-sampling-cancel");
    let session = "native-mcp-sampling-cancel";
    let (_installed, _, name) = install_sampling_server(&rig, "normal").await;
    let gateway = Gateway::new(vec![Reply::tools(vec![("sample-1", &name, json!({}))])]).await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use the sampling tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-sampling").await });
    let tool = wait_named_permission(&rig, &name).await;
    answer(&rig.services.native, &tool, true).unwrap();
    let _sampling = wait_named_permission(&rig, "mcp_sampling").await;
    rig.services.native.stop(session);
    assert!(running.await.unwrap().is_err());
    assert!(!rig.services.native.active(session));
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let event = records
        .iter()
        .find(|record| record["event"]["type"] == "mcp_sampling")
        .unwrap();
    assert_eq!(event["event"]["outcome"], "cancelled");
}
#[tokio::test]
async fn native_retries_before_the_stream_and_records_the_wait() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-retry");
    let session = "native-retry";
    let gateway = Gateway::new(vec![
        Reply::error(429, "rate limited; retry after 0 seconds"),
        Reply::final_text("retried"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "retry")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let retry = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_retry")
        .unwrap();
    assert_eq!(retry["event"]["attempt"], 1);
    assert_eq!(retry["event"]["status"], 429);
    assert_eq!(retry["event"]["reason"], "http");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn native_returns_invalid_and_unknown_calls_to_the_model_and_sanitizes_history() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-invalid-calls");
    let session = "native-invalid-calls";
    let bad = Reply::frames(vec![json!({"choices":[{"index":0,"delta":{"tool_calls":[
        {"index":0,"id":"bad-json","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"x"}},
        {"index":1,"id":"bad-name","type":"function","function":{"name":"unknown_tool","arguments":"{}"}}
    ]},"finish_reason":"tool_calls"}]})]);
    let gateway = Gateway::new(vec![bad, Reply::final_text("recovered")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "try"), "invalid")
        .await
        .unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let assistant = requests[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["tool_calls"].is_array())
            .unwrap();
        assert_eq!(
            assistant["tool_calls"][0]["function"]["arguments"], "{}",
            "provider history must contain valid JSON even when the journal keeps the raw call"
        );
        assert!(requests[1]["messages"]
            .to_string()
            .contains("not valid JSON"));
        assert!(requests[1]["messages"]
            .to_string()
            .contains("not available in this request snapshot"));
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let results = records
        .iter()
        .filter(|record| record["event"]["type"] == "tool_result")
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 2);
    assert!(results
        .iter()
        .all(|record| record["event"]["isError"] == true
            && record["event"]["outcome"] == "not_started"));
    let original = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_message")
        .unwrap();
    assert_eq!(
        original["event"]["message"]["tool_calls"][0]["function"]["arguments"],
        "{\"path\":\"x"
    );
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_profiles_old_request_budget_no_longer_ends_a_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-budget");
    let session = "native-budget";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("first", "list_files", json!({}))]),
        Reply::tools(vec![("second", "list_files", json!({}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .config
        .update(&json!({"requestBudget":1}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "list"), "budget")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "turn_budget_exhausted"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_model_that_numbers_its_calls_from_the_start_of_every_reply_goes_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-repeated-call-id");
    let session = "native-repeated-call-id";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("call_0", "list_files", json!({}))]),
        Reply::tools(vec![("call_0", "list_files", json!({}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "list"), "repeated")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    let ids: std::collections::HashSet<_> = records
        .iter()
        .filter(|record| record["event"]["type"] == "tool_result")
        .map(|record| record["event"]["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    // The next request names each call once, and `provider.raw` still holds what the model sent.
    let requests = gateway.requests.lock().unwrap();
    let last = requests.last().unwrap()["messages"].as_array().unwrap();
    let sent: Vec<_> = last
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| message["tool_call_id"].as_str().unwrap())
        .collect();
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0], sent[1]);
}

#[tokio::test]
async fn a_reply_without_calls_is_journaled_without_a_tool_calls_field() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-no-calls-field");
    let session = "native-no-calls-field";
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "no-calls")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let message = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_message")
        .unwrap();
    assert!(message["event"]["message"].get("tool_calls").is_none());
}

#[tokio::test]
async fn invalid_tool_calls_go_back_to_the_model_however_many_there_are() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-invalid-calls");
    let session = "native-invalid-calls";
    let mut replies: Vec<Reply> = (0..6)
        .map(|index| {
            Reply::tools(vec![(
                ["a", "b", "c", "d", "e", "f"][index],
                "no_such_tool",
                json!({}),
            )])
        })
        .collect();
    replies.push(Reply::final_text("done"));
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "go"), "invalid")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 7);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn native_command_timeout_is_returned_to_the_model_and_the_turn_continues() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-command-timeout");
    let session = "native-command-timeout";
    let command = if cfg!(windows) {
        "Start-Sleep -Milliseconds 500"
    } else {
        "sleep 0.5"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "slow",
            "run_command",
            json!({"command":command,"timeout_ms":1}),
        )]),
        Reply::final_text("inspected"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "run");
    let running = tokio::spawn(async move { native.execute(request, "timeout").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "terminated");
    assert_eq!(result["event"]["content"]["termination"], "timed_out");
    assert_eq!(result["event"]["content"]["inspectionRequired"], true);
    assert!(result["event"]["content"]["notice"]
        .as_str()
        .unwrap()
        .contains("inspect"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    let plan = crate::native::compaction::context::plan(&records).unwrap();
    let timeout_start = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "turn_started" && record["event"]["content"] == "run"
        })
        .and_then(|record| record["seq"].as_u64())
        .unwrap();
    assert!(
        plan.cut < timeout_start,
        "a terminated command must not pin compaction"
    );
}
/// Stop pressed while a command runs ends the command and the turn; the card says the command was
/// ended, and no "unknown effects" warning is raised for what the user did themselves.
#[tokio::test]
async fn native_stop_during_a_command_ends_it_without_an_uncertain_warning() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-command-stop");
    let session = "native-command-stop";
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    };
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "slow",
        "run_command",
        json!({"command":command,"timeout_ms":60000}),
    )])])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "run");
    let running = tokio::spawn(async move { native.execute(request, "stop").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    wait_event(&rig, "tool_started").await;
    // Let the command start, so Stop ends a running process rather than one not yet spawned.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(rig.services.native.stop(session));
    assert!(tokio::time::timeout(Duration::from_secs(20), running)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "delegation_effect_uncertain"));
    let result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(
        result["event"]["content"]["termination"], "cancelled",
        "{result}"
    );
    assert_eq!(result["event"]["content"]["inspectionRequired"], true);
    assert!(result["event"]["content"]["notice"]
        .as_str()
        .unwrap()
        .contains("user stopped"));
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "cancelled"));
}

#[tokio::test]
async fn native_length_with_a_tool_call_never_executes_the_cut_call() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-length-call");
    let session = "native-length-call";
    let cut = Reply::frames(vec![json!({"choices":[{"index":0,"delta":{"tool_calls":[
        {"index":0,"id":"cut-call","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"cut\",\"content\":\"partial"}}
    ]},"finish_reason":"length"}]})]);
    let gateway = Gateway::new(vec![cut, Reply::final_text("split it")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write a large file"), "length-call")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("cut off"));
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "tool_intent"
            || record["event"]["type"] == "permission_requested"));
    assert!(!std::path::Path::new(&cwd).join("cut").exists());
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}
async fn wait_new_permission(rig: &TestRig, previous: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(event) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["requestId"] != previous
            }) {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No new permission: {:?}", events(rig)))
}

#[tokio::test]
async fn a_plan_sent_as_a_json_string_is_read_as_the_plan() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-plan-as-string");
    let session = "native-plan-as-string";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "plan-1",
            "update_plan",
            json!({"steps": r#"[{"step":"Apply the fix","status":"in_progress"}]"#}),
        )]),
        Reply::final_text("plan recorded"),
        // The open step is shown to the model once, and it answers again.
        Reply::final_text("plan recorded"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "make a plan"), "plan")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "plan_updated"
            && record["event"]["steps"][0]["status"] == "in_progress"));
}

#[tokio::test]
async fn native_update_plan_records_steps_without_approval() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-plan-tool");
    let session = "native-plan-tool";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "plan-1",
            "update_plan",
            json!({"steps":[
                {"step":"Inspect the parser","status":"done"},
                {"step":"Apply the fix","status":"in_progress"}
            ]}),
        )]),
        Reply::final_text("plan recorded"),
        // The open step is shown to the model once, and it answers again.
        Reply::final_text("plan recorded"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "make a plan"), "plan")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let plan = records
        .iter()
        .find(|record| record["event"]["type"] == "plan_updated")
        .unwrap();
    assert_eq!(plan["event"]["steps"].as_array().unwrap().len(), 2);
    assert_eq!(plan["event"]["steps"][1]["status"], "in_progress");
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], false);
    assert_eq!(result["event"]["content"]["status"], "ok");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}
fn answer_session(runtime: &NativeRuntime, record: &Value, approved: bool) -> Result<(), String> {
    runtime.answer_scoped(
        record["sessionId"].as_str().unwrap(),
        record["runId"].as_str().unwrap(),
        record["event"]["requestId"].as_str().unwrap(),
        record["event"]["toolCallId"].as_str().unwrap(),
        approved,
        true,
    )
}

/// Answer a command approval with a prefix rule. The core validates the prefix against the exact
/// pending command before anything is remembered.
fn answer_rule(
    runtime: &NativeRuntime,
    record: &Value,
    prefix: &str,
    all_chats: bool,
) -> Result<(), String> {
    runtime.answer_with_fields(
        record["sessionId"].as_str().unwrap(),
        PermissionAnswer {
            always: false,
            run: record["runId"].as_str().unwrap(),
            request: record["event"]["requestId"].as_str().unwrap(),
            call: record["event"]["toolCallId"].as_str().unwrap(),
            approved: true,
            session: false,
            network: false,
            rule: Some((prefix.to_owned(), all_chats)),
            reason: None,
            secret: None,
        },
    )
}

#[tokio::test]
async fn native_command_prefix_rule_spans_turns_and_journals_the_rule() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-command");
    let session = "native-rule-command";
    let (program, one, two, chained) = if cfg!(windows) {
        (
            "Write-Output",
            "Write-Output rule-one",
            "Write-Output rule-two",
            "Write-Output a; Write-Output b",
        )
    } else {
        (
            "printf",
            "printf rule-one",
            "printf rule-two",
            "printf a; printf b",
        )
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", "run_command", json!({"command":one}))]),
        Reply::final_text("first done"),
        Reply::tools(vec![("two", "run_command", json!({"command":two}))]),
        Reply::final_text("second done"),
        Reply::tools(vec![("three", "run_command", json!({"command":chained}))]),
        Reply::final_text("third done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "run once");
    let running = tokio::spawn(async move { native.execute(first, "rule-1").await });
    let permission = wait_event(&rig, "permission_requested").await;
    // The card proposed the program and its first argument; the user may widen it to the program.
    assert_eq!(
        permission["event"]["preview"]["rulePrefix"],
        json!(format!("{program} rule-one"))
    );
    answer_rule(&rig.services.native, &permission, program, true).unwrap();
    running.await.unwrap().unwrap();
    // The mutation written by the card answer is durable, and the command itself was journaled.
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(rig.paths.data_dir().join("native-permission-rules.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["rules"][0]["prefix"], json!(program));

    // The next command under the same program runs without a card, and the journal says why.
    let second = turn(session, &cwd, "run again");
    rig.services.native.execute(second, "rule-2").await.unwrap();
    let granted = events(&rig)
        .into_iter()
        .find(|event| {
            event["event"]["type"] == "permission_granted"
                && event["event"]["toolCallId"] == json!("two")
        })
        .expect("the rule allowed the second command");
    assert_eq!(granted["event"]["scope"], "rule");
    assert_eq!(granted["event"]["rule"], json!(program));
    // The same app-owned envelope is on disk, not only in the push stream.
    assert!(rig
        .services
        .native
        .store
        .read(&cwd, session)
        .unwrap()
        .iter()
        .any(|record| record["event"]["type"] == "permission_granted"
            && record["event"]["rule"] == json!(program)
            && record["event"]["toolCallId"] == json!("two")));
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        1,
        "a rule must not ask again for a covered command"
    );

    // Anything that can chain still asks: a rule covers one simple command only.
    let native = rig.services.native.clone();
    let third = turn(session, &cwd, "run chained");
    let running = tokio::spawn(async move { native.execute(third, "rule-3").await });
    let second_permission =
        wait_new_permission(&rig, permission["event"]["requestId"].as_str().unwrap()).await;
    answer(&rig.services.native, &second_permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        2
    );
}

#[tokio::test]
async fn a_prefix_rule_never_allows_start_process() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-start-process");
    let session = "native-rule-start-process";
    let (program, command, watcher) = if cfg!(windows) {
        (
            "Write-Output",
            "Write-Output rule-bounded",
            "Write-Output watch",
        )
    } else {
        ("printf", "printf rule-bounded", "printf watch")
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("run", "run_command", json!({"command":command}))]),
        Reply::final_text("ran once"),
        Reply::tools(vec![("watch", "start_process", json!({"command":watcher}))]),
        Reply::final_text("the watcher was not started"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "run once");
    let running = tokio::spawn(async move { native.execute(first, "rule-run").await });
    let permission = wait_event(&rig, "permission_requested").await;
    // The user's rule was created from a bounded command, so it is stored.
    answer_rule(&rig.services.native, &permission, program, true).unwrap();
    running.await.unwrap().unwrap();
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(rig.paths.data_dir().join("native-permission-rules.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["rules"][0]["prefix"], json!(program));

    // The same program as a background process must still ask: the rule is consent
    // for one bounded command, not for a process that keeps running after the turn.
    let native = rig.services.native.clone();
    let second = turn(session, &cwd, "start a watcher");
    let running = tokio::spawn(async move { native.execute(second, "rule-process").await });
    let start = wait_new_permission(&rig, permission["event"]["requestId"].as_str().unwrap()).await;
    assert_eq!(start["event"]["name"], json!("start_process"));
    assert_eq!(
        start["event"]["preview"]["rulePrefix"],
        Value::Null,
        "a background process card offers no prefix rule"
    );
    answer(&rig.services.native, &start, false).unwrap();
    running.await.unwrap().unwrap();

    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        2,
        "the rule must not auto-allow start_process"
    );
    assert!(!events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "process_started"));
}

#[cfg(windows)]
#[tokio::test]
async fn a_background_process_in_the_workspace_does_not_block_the_next_command() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-process-sandbox");
    let session = "native-process-sandbox";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "start",
            "start_process",
            json!({"command": "while ($true) { Start-Sleep -Seconds 1 }"}),
        )]),
        Reply::final_text("watcher started"),
        Reply::tools(vec![(
            "check",
            "run_command",
            json!({"command": "Write-Output integration-workspace-ok"}),
        )]),
        Reply::final_text("probe done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);

    // The watcher runs in the workspace and holds it as its working directory.
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "start the watcher");
    let running = tokio::spawn(async move { native.execute(first, "process-1").await });
    let start = wait_event(&rig, "permission_requested").await;
    assert_eq!(start["event"]["name"], json!("start_process"));
    answer(&rig.services.native, &start, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(
        events(&rig)
            .iter()
            .any(|event| event["event"]["type"] == "process_started"),
        "the supervised process started"
    );

    // Granting the same workspace for the next command opens a directory the running process
    // holds without share-delete: this failed with os error 32 before the mask change.
    let native = rig.services.native.clone();
    let second = turn(session, &cwd, "probe the workspace");
    let running = tokio::spawn(async move { native.execute(second, "process-2").await });
    let probe = wait_new_permission(&rig, start["event"]["requestId"].as_str().unwrap()).await;
    assert_eq!(probe["event"]["name"], json!("run_command"));
    answer(&rig.services.native, &probe, true).unwrap();
    running.await.unwrap().unwrap();

    let result = events(&rig)
        .into_iter()
        .find(|event| {
            event["event"]["type"] == "tool_result"
                && event["event"]["toolCallId"] == json!("check")
        })
        .expect("the probe command has a result");
    assert_eq!(result["event"]["isError"], false, "{result}");
    assert!(
        result["event"]["content"]["stdout"]
            .as_str()
            .is_some_and(|stdout| stdout.contains("integration-workspace-ok")),
        "{result}"
    );

    // End the process and let its owned cleanup finish.
    rig.services.native.processes.stop_session(session);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if events(&rig)
                .iter()
                .any(|event| event["event"]["type"] == "process_ended")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the stopped process records its end");
}

/// A1: a process started in one turn ends after the next turn wrote to the chat. Its end is written
/// through the chat's one journal handle, so the journal opens again and a third turn runs.
#[tokio::test]
async fn a_background_process_that_ends_after_the_next_turn_leaves_a_journal_that_opens() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-process-journal");
    let session = "native-process-journal";
    let watcher = if cfg!(windows) {
        "Start-Sleep -Seconds 600"
    } else {
        "sleep 600"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "start",
            "start_process",
            json!({"command": watcher}),
        )]),
        Reply::final_text("watcher started"),
        Reply::final_text("second turn"),
        Reply::final_text("third turn"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "start the watcher");
    let running = tokio::spawn(async move { native.execute(first, "journal-1").await });
    let start = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &start, true).unwrap();
    running.await.unwrap().unwrap();
    wait_event(&rig, "process_started").await;

    rig.services
        .native
        .execute(turn(session, &cwd, "go on"), "journal-2")
        .await
        .unwrap();
    rig.services.native.processes.stop_session(session);
    wait_event(&rig, "process_ended").await;

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let mut seqs = records
        .iter()
        .map(|r| r["seq"].as_u64().unwrap())
        .collect::<Vec<_>>();
    seqs.dedup();
    assert_eq!(seqs.len(), records.len(), "no seq is written twice");
    assert_eq!(
        records.last().unwrap()["event"]["type"],
        "process_ended",
        "the end came after the second turn"
    );
    rig.services
        .native
        .execute(turn(session, &cwd, "and again"), "journal-3")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "completed")
            .count(),
        3
    );
}

/// A command that prints `text`, in whichever shell the tests run.
fn echo_command(text: &str) -> String {
    if cfg!(windows) {
        format!("Write-Output {text}")
    } else {
        format!("printf {text}")
    }
}

#[tokio::test]
async fn a_rule_covers_a_harmless_redirection_and_a_filter_but_not_a_chain_behind_them() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-grammar");
    let session = "native-rule-grammar";
    let plain = echo_command("grammar");
    let filtered = if cfg!(windows) {
        format!("{plain} 2>&1 | Select-Object -First 1")
    } else {
        format!("{plain} 2>&1 | tail -5")
    };
    let chained = format!("{filtered}; {plain}");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("first", "run_command", json!({"command":plain}))]),
        Reply::final_text("first done"),
        Reply::tools(vec![
            ("filtered", "run_command", json!({"command":filtered})),
            ("chained", "run_command", json!({"command":chained})),
        ]),
        Reply::final_text("second done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "first");
    let running = tokio::spawn(async move { native.execute(request, "grammar-1").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let program = plain.split_whitespace().next().unwrap().to_owned();
    answer_rule(&rig.services.native, &permission, &program, false).unwrap();
    running.await.unwrap().unwrap();

    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "second");
    let running = tokio::spawn(async move { native.execute(request, "grammar-2").await });
    // The redirection and the filter ran under the rule; the chain raised a card of its own.
    let card = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(card) = events(&rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["toolCallId"] == "chained"
            }) {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(events(&rig).iter().any(|event| {
        event["event"]["type"] == "permission_granted"
            && event["event"]["toolCallId"] == "filtered"
            && event["event"]["scope"] == "rule"
    }));
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
}

/// Run one turn with `command` under a deny rule in `mode`, and return its tool result.
async fn denied_result(
    name: &str,
    mode: Option<&str>,
    tool: &str,
    command: &str,
) -> (TestRig, Value) {
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("denied", tool, json!({"command":command}))]),
        Reply::final_text("understood"),
    ])
    .await;
    configure(&rig, &gateway, name, &cwd);
    rig.services
        .native
        .create_permission_deny_rule("git push")
        .await
        .unwrap();
    let mut request = turn(name, &cwd, "go");
    request.mode = mode.map(str::to_owned);
    // No card can be answered here, so a card would time the test out instead of passing it.
    tokio::time::timeout(
        Duration::from_secs(60),
        rig.services.native.execute(request, name),
    )
    .await
    .expect("a deny rule raised a card")
    .unwrap();
    let result = events(&rig)
        .into_iter()
        .find(|event| event["event"]["type"] == "tool_result")
        .unwrap();
    assert!(!events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "permission_requested"));
    (rig, result)
}

#[tokio::test]
async fn a_deny_rule_refuses_before_any_card_and_in_full_access_too() {
    for (name, mode, tool, command) in [
        ("deny-default", None, "run_command", "git push origin main"),
        (
            "deny-bypass",
            Some("bypass"),
            "run_command",
            "git push origin main",
        ),
        (
            "deny-process",
            None,
            "start_process",
            "git push origin main",
        ),
        // A chain it cannot read is searched for the words.
        (
            "deny-chain",
            Some("bypass"),
            "run_command",
            "git status; git push",
        ),
    ] {
        let (_rig, result) = denied_result(name, mode, tool, command).await;
        assert_eq!(result["event"]["isError"], json!(true), "{name}");
        assert_eq!(result["event"]["outcome"], json!("not_started"), "{name}");
        assert!(
            result["event"]["content"]["error"]
                .as_str()
                .is_some_and(|error| error.contains("deny rule") && error.contains("git push")),
            "{name}: {result}"
        );
    }
}

#[tokio::test]
async fn a_broken_rules_file_is_a_notice_and_a_card_never_a_refusal_or_a_pass() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("deny-broken");
    let session = "deny-broken";
    let command = echo_command("still-asked");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", "run_command", json!({"command":command}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("native-permission-rules.json"), "{ broken").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "deny-broken").await });
    let card = wait_event(&rig, "permission_requested").await;
    assert_eq!(card["event"]["toolCallId"], json!("one"));
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_rule_notice")
            .count(),
        1
    );
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_declined_rule_answer_never_creates_a_rule() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-declined");
    let session = "native-rule-declined";
    let command = if cfg!(windows) {
        "Write-Output nope"
    } else {
        "printf nope"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", "run_command", json!({"command":command}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &cwd, "decline"), "rule-4")
            .await
    });
    let permission = wait_event(&rig, "permission_requested").await;
    // A denial cannot carry a rule, and the command is not started.
    assert!(rig
        .services
        .native
        .answer_with_fields(
            permission["sessionId"].as_str().unwrap(),
            PermissionAnswer {
                always: false,
                run: permission["runId"].as_str().unwrap(),
                request: permission["event"]["requestId"].as_str().unwrap(),
                call: permission["event"]["toolCallId"].as_str().unwrap(),
                approved: false,
                session: false,
                network: false,
                rule: Some(("printf".into(), true)),
                reason: None,
                secret: None,
            },
        )
        .is_err());
    answer(&rig.services.native, &permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(!rig
        .paths
        .data_dir()
        .join("native-permission-rules.json")
        .exists());
}

#[tokio::test]
async fn a_rule_prefix_that_does_not_prefix_the_pending_command_is_refused() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-prefix");
    let session = "native-rule-prefix";
    let command = if cfg!(windows) {
        "Write-Output exact"
    } else {
        "printf exact"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", "run_command", json!({"command":command}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &cwd, "prefix"), "rule-5")
            .await
    });
    let permission = wait_event(&rig, "permission_requested").await;
    // A different program, a metacharacter, and a word that is not in the command are all refused
    // before the decision is delivered, so the request stays answerable.
    for prefix in ["rm -rf /", "printf; echo x", "printf nonexistent"] {
        assert!(
            answer_rule(&rig.services.native, &permission, prefix, false).is_err(),
            "{prefix}"
        );
    }
    answer(&rig.services.native, &permission, false).unwrap();
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn native_session_grant_is_exact_for_a_command_and_spans_turns() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-session-command");
    let session = "native-session-command";
    let command = if cfg!(windows) {
        "Write-Output granted"
    } else {
        "printf granted"
    };
    let other = if cfg!(windows) {
        "Write-Output other"
    } else {
        "printf other"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", "run_command", json!({"command":command}))]),
        Reply::final_text("first done"),
        Reply::tools(vec![("two", "run_command", json!({"command":command}))]),
        Reply::final_text("second done"),
        Reply::tools(vec![("three", "run_command", json!({"command":other}))]),
        Reply::final_text("third done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "run once");
    let running = tokio::spawn(async move { native.execute(first, "grant-1").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer_session(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();

    let second = turn(session, &cwd, "run again");
    rig.services
        .native
        .execute(second, "grant-2")
        .await
        .unwrap();
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        1,
        "the exact command must not ask twice"
    );
    assert!(events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "permission_granted"));

    let native = rig.services.native.clone();
    let third = turn(session, &cwd, "run another");
    let running = tokio::spawn(async move { native.execute(third, "grant-3").await });
    let second_permission =
        wait_new_permission(&rig, permission["event"]["requestId"].as_str().unwrap()).await;
    assert_ne!(
        second_permission["event"]["requestId"],
        permission["event"]["requestId"]
    );
    answer(&rig.services.native, &second_permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        2,
        "a different command still requires an answer"
    );
}

#[tokio::test]
async fn native_session_grant_auto_approves_later_file_edits() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-session-edits");
    let session = "native-session-edits";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "one",
            "write_file",
            json!({"path":"a.txt","content":"a"}),
        )]),
        Reply::final_text("first"),
        Reply::tools(vec![(
            "two",
            "write_file",
            json!({"path":"b.txt","content":"b"}),
        )]),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "write a");
    let running = tokio::spawn(async move { native.execute(first, "edit-1").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer_session(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("a.txt")).unwrap(),
        "a"
    );
    rig.services
        .native
        .execute(turn(session, &cwd, "write b"), "edit-2")
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("b.txt")).unwrap(),
        "b"
    );
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_requested")
            .count(),
        1
    );
}
#[tokio::test]
async fn native_image_attachment_is_saved_by_hash_and_read_back_as_openai_content() {
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-image-attachment");
    let session = "native-image-attachment";
    let gateway = Gateway::new(vec![
        Reply::final_text("seen"),
        Reply::final_text("after switch"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .config
        .update(&json!({"imageInput":true}))
        .unwrap();
    let mut request = turn(session, &cwd, "What is in this image?");
    request.attachments = vec![json!({
        "type":"image","fileName":"dot.png","mimeType":"image/png","base64":PNG
    })];
    rig.services.native.execute(request, "image").await.unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|message| message["role"] == "user")
            .unwrap();
        let blocks = user["content"].as_array().unwrap();
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[1]["type"], "image_url");
        assert!(blocks[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let started = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap();
    let attachment = &started["event"]["attachments"][0];
    assert_eq!(attachment["type"], "image");
    assert!(attachment.get("base64").is_none());
    let relative = attachment["path"].as_str().unwrap();
    assert!(relative.starts_with("images/"));
    assert_eq!(attachment["sha256"].as_str().unwrap().len(), 64);
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    let bytes = std::fs::read(dir.join(relative)).unwrap();
    assert_eq!(bytes.len(), attachment["bytes"].as_u64().unwrap() as usize);
    let journal = rig.services.native.store.open(&cwd, session).unwrap();
    let messages = crate::native::store::messages_in(&journal).unwrap();
    let user = messages
        .iter()
        .rev()
        .find(|message| message["role"] == "user")
        .unwrap();
    assert_eq!(user["content"][1]["type"], "image_url");
    rig.services
        .native
        .config
        .update(&json!({"imageInput":false}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "image-off")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        !requests[1]["messages"].to_string().contains("image_url"),
        "turning image input off must replace old images with placeholders"
    );
}
#[tokio::test]
async fn a_new_profile_sends_images_and_a_refusal_names_the_switch() {
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-image-refused");
    let session = "native-image-refused";
    let gateway = Gateway::new(vec![
        Reply::error(400, "this model takes text only"),
        Reply::final_text("after switch"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let mut request = turn(session, &cwd, "What is in this image?");
    request.attachments = vec![json!({
        "type":"image","fileName":"dot.png","mimeType":"image/png","base64":PNG
    })];
    let error = rig
        .services
        .native
        .execute(request, "image")
        .await
        .unwrap_err();
    assert!(error.starts_with("Provider returned HTTP 400."), "{error}");
    assert!(error.contains("The model accepts images"), "{error}");
    assert!(gateway.requests.lock().unwrap()[0]["messages"]
        .to_string()
        .contains("image_url"));
    // The switch the refusal names lets the same chat continue.
    rig.services
        .native
        .config
        .update(&json!({"imageInput":false}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "image-off")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(!requests[1]["messages"].to_string().contains("image_url"));
}
#[tokio::test]
async fn task_result_apply_preview_names_a_conflict_per_file() {
    use crate::native::worktrees::{SavedChange, WorktreeIntent};
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-task-apply");
    let session = "native-task-apply";
    rig.services.native.store.open(&cwd, session).unwrap();
    let roots =
        crate::native::tools::paths::canonical_roots(&[std::path::PathBuf::from(&cwd)]).unwrap();
    std::fs::write(std::path::Path::new(&cwd).join("a.txt"), "outside").unwrap();
    let intent = WorktreeIntent {
        schema_version: 1,
        worktree_id: "worktree".into(),
        source_cwd: cwd.clone(),
        intended_path: std::path::PathBuf::from(&cwd)
            .join("unused")
            .to_string_lossy()
            .into_owned(),
    };
    let preview = crate::native::apply::preview(
        &rig.services.native,
        &intent,
        &cwd,
        session,
        "task",
        &roots,
        vec![SavedChange {
            path: "a.txt".into(),
            change: "modified".into(),
            before: Some(b"recorded base".to_vec()),
            after: Some(b"child result".to_vec()),
            error: None,
        }],
    )
    .unwrap();
    assert_eq!(preview["canApply"], false, "{preview}");
    assert_eq!(preview["files"][0]["beforeText"], "outside");
    assert_eq!(preview["files"][0]["afterText"], "child result");
    assert_eq!(preview["conflicts"][0]["path"], "a.txt");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("a.txt")).unwrap(),
        "outside"
    );
}

#[tokio::test]
async fn native_text_file_attachment_keeps_only_path_and_hash_and_reaches_the_model() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-text-attachment");
    let session = "native-text-attachment";
    let gateway = Gateway::new(vec![Reply::final_text("read it")]).await;
    configure(&rig, &gateway, session, &cwd);
    let source = tempfile::tempdir().unwrap();
    let notes = source.path().join("notes.txt");
    std::fs::write(&notes, "alpha\nbeta\n").unwrap();
    let mut request = turn(session, &cwd, "Read this");
    request.attachments = vec![json!({
        "type":"file","fileName":"notes.txt","absolutePath":notes
    })];
    rig.services
        .native
        .execute(request, "text-file")
        .await
        .unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        let user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|message| message["role"] == "user")
            .unwrap();
        let blocks = user["content"].as_array().unwrap();
        let file_text = blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .find(|text| text.contains("<file path="))
            .unwrap_or_else(|| panic!("the model did not receive a delimited file: {blocks:?}"));
        assert!(file_text.contains("alpha\nbeta"));
        assert!(file_text.contains("</file>"), "{file_text}");
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let attachment = &records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap()["event"]["attachments"][0];
    assert_eq!(attachment["type"], "file");
    assert!(attachment.get("base64").is_none());
    assert_eq!(attachment["sourcePath"], json!(notes.to_string_lossy()));
    let relative = attachment["path"].as_str().unwrap();
    assert!(relative.starts_with("files/"), "{relative}");
    assert_eq!(attachment["sha256"].as_str().unwrap().len(), 64);
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    assert_eq!(std::fs::read(dir.join(relative)).unwrap(), b"alpha\nbeta\n");
}

#[tokio::test]
async fn a_document_attachment_reaches_the_model_as_its_text_and_the_journal_keeps_only_the_text() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-document-attachment");
    let session = "native-document-attachment";
    let gateway = Gateway::new(vec![Reply::final_text("read it")]).await;
    configure(&rig, &gateway, session, &cwd);
    let source = tempfile::tempdir().unwrap();
    let offer = source.path().join("offer.docx");
    let document =
        crate::native::tools::office::sample_docx(&["Total price 1200", "Valid 30 days"]);
    std::fs::write(&offer, &document).unwrap();
    let mut request = turn(session, &cwd, "Read this");
    request.attachments = vec![json!({
        "type":"file","fileName":"offer.docx","absolutePath":offer
    })];
    rig.services
        .native
        .execute(request, "document")
        .await
        .unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        let user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|message| message["role"] == "user")
            .unwrap();
        let blocks = user["content"].as_array().unwrap();
        let file_text = blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .find(|text| text.contains("<file path="))
            .unwrap_or_else(|| panic!("the model did not receive a delimited file: {blocks:?}"));
        assert!(
            file_text.contains("Total price 1200\nValid 30 days"),
            "{file_text}"
        );
        assert!(file_text.contains("</file>"), "{file_text}");
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let attachment = &records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap()["event"]["attachments"][0];
    assert_eq!(attachment["fileName"], "offer.docx");
    assert_eq!(attachment["sourcePath"], json!(offer.to_string_lossy()));
    let relative = attachment["path"].as_str().unwrap();
    assert!(
        relative.starts_with("files/") && relative.ends_with(".txt"),
        "{relative}"
    );
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    // The chat holds the text and not a copy of the document.
    assert_eq!(
        std::fs::read(dir.join(relative)).unwrap(),
        b"Total price 1200\nValid 30 days"
    );
    let stored: Vec<_> = std::fs::read_dir(dir.join("files"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(stored.len(), 1);
    assert!(stored
        .iter()
        .all(|entry| entry.metadata().unwrap().len() < document.len() as u64));
}

#[tokio::test]
async fn a_document_that_cannot_be_read_is_refused_without_a_request_and_the_chat_stays_usable() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-document-refused");
    let session = "native-document-refused";
    let gateway = Gateway::new(vec![Reply::final_text("after the refusal")]).await;
    configure(&rig, &gateway, session, &cwd);
    let source = tempfile::tempdir().unwrap();
    // A workbook whose sheets hold nothing.
    let empty = source.path().join("empty.xlsx");
    std::fs::write(
        &empty,
        crate::native::tools::office::sample_zip(&[(
            "xl/workbook.xml",
            b"<workbook><sheets><sheet name=\"A\"/></sheets></workbook>",
        )]),
    )
    .unwrap();
    let mut request = turn(session, &cwd, "Read this");
    request.attachments = vec![json!({
        "type":"file","fileName":"empty.xlsx","absolutePath":empty
    })];
    let error = rig
        .services
        .native
        .execute(request, "empty-document")
        .await
        .unwrap_err();
    assert!(error.contains("has no text"), "{error}");
    assert!(gateway.requests.lock().unwrap().is_empty());
    rig.services
        .native
        .execute(turn(session, &cwd, "Next message"), "after-document")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_binary_or_oversized_text_attachment_is_refused_without_a_request() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-binary-attachment");
    let session = "native-binary-attachment";
    let gateway = Gateway::new(vec![Reply::final_text("must not answer")]).await;
    configure(&rig, &gateway, session, &cwd);
    let source = tempfile::tempdir().unwrap();
    let binary = source.path().join("image.bin");
    std::fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
    let mut request = turn(session, &cwd, "Read this");
    request.attachments = vec![json!({
        "type":"file","fileName":"image.bin","absolutePath":binary
    })];
    let error = rig
        .services
        .native
        .execute(request, "binary")
        .await
        .unwrap_err();
    assert!(error.contains("binary"), "{error}");
    assert!(gateway.requests.lock().unwrap().is_empty());
}

/// A3: a picture named `.png` whose bytes are a JPEG is refused before the journal hears of the turn.
/// The user is told why, the chat opens again and the next message runs.
#[tokio::test]
async fn an_image_whose_bytes_do_not_match_its_type_leaves_the_chat_usable() {
    // The first bytes of a JPEG file, sent as `image/png`, as a renamed photo arrives.
    const JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAA//EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AN//Z";
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mismatched-image");
    let session = "native-mismatched-image";
    let gateway = Gateway::new(vec![
        Reply::final_text("first answer"),
        Reply::final_text("after the refusal"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .config
        .update(&json!({"imageInput":true}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "mismatch-1")
        .await
        .unwrap();
    let mut request = turn(session, &cwd, "What is in this image?");
    request.attachments = vec![json!({
        "type":"image","fileName":"photo.png","mimeType":"image/png","base64":JPEG
    })];
    let error = rig
        .services
        .native
        .execute(request, "mismatch-2")
        .await
        .unwrap_err();
    assert!(error.contains("does not match its MIME type"), "{error}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    // Nothing of the refused turn is in the journal, and it opens.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_started")
            .count(),
        1
    );
    assert!(!records.iter().any(|r| r["event"]["type"] == "error"));
    rig.services
        .native
        .execute(turn(session, &cwd, "go on"), "mismatch-3")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(rig.services.native.store.read(&cwd, session).is_ok());
}

/// E2: a call whose arguments are `null`, a list, text or a number is told to the model as its mistake;
/// the turn goes on and the chat opens again.
#[tokio::test]
async fn tool_arguments_that_are_not_an_object_are_an_error_for_the_model_not_the_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-null-arguments");
    let session = "native-null-arguments";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            ("null", "read_file", Value::Null),
            ("list", "read_file", json!(["a.txt"])),
            ("text", "read_file", json!("a.txt")),
            ("number", "read_file", json!(7)),
        ]),
        Reply::final_text("resent nothing"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read it"), "null-arguments")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    for id in ["null", "list", "text", "number"] {
        let result = records
            .iter()
            .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == id)
            .unwrap_or_else(|| panic!("{id} has a result"));
        assert_eq!(result["event"]["outcome"], "not_started", "{result}");
        assert!(result["event"]["content"]["error"]
            .as_str()
            .unwrap()
            .contains("must be a JSON object"));
    }
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "completed"));
}

/// A run of read-only calls in one reply is read together (`read_batch`). Nothing the model or the
/// journal sees changes: every call has its record and its result in the order it was sent, a read
/// that fails is that call's own error, and a read that follows an edit sees the edit.
#[tokio::test]
async fn reads_sent_together_keep_their_order_and_a_read_after_an_edit_sees_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-read-batch");
    let session = "native-read-batch";
    let file = |name: &str| std::path::Path::new(&cwd).join(name);
    std::fs::write(file("a.txt"), "ALPHA-BEFORE").unwrap();
    std::fs::write(file("b.txt"), "BETA").unwrap();
    let calls = vec![
        ("r1", "read_file", json!({"path":"a.txt"})),
        ("r2", "read_file", json!({"path":"b.txt"})),
        ("r3", "read_file", json!({"path":"missing.txt"})),
        ("r4", "search_files", json!({"query":"BETA"})),
        (
            "w",
            "write_file",
            json!({"path":"a.txt","content":"ALPHA-AFTER"}),
        ),
        ("r5", "read_file", json!({"path":"a.txt"})),
        ("r6", "read_file", json!({"path":"b.txt"})),
    ];
    let order: Vec<&str> = calls.iter().map(|(id, _, _)| *id).collect();
    let gateway = Gateway::new(vec![Reply::tools(calls), Reply::final_text("read")]).await;
    configure(&rig, &gateway, session, &cwd);
    let mut turn = turn(session, &cwd, "read them");
    // Full access, so the edit in the middle shows no card.
    turn.mode = Some("bypass".into());
    rig.services
        .native
        .execute(turn, "read-batch")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let of = |kind: &str| -> Vec<&Value> {
        records
            .iter()
            .filter(|r| r["event"]["type"] == kind)
            .collect()
    };
    // One record and one result per call, in the model's order, each result right after its call.
    let sequence: Vec<(String, String)> = records
        .iter()
        .filter(|r| {
            matches!(
                r["event"]["type"].as_str(),
                Some("tool_call" | "tool_result")
            )
        })
        .map(|r| {
            (
                r["event"]["type"].as_str().unwrap().to_owned(),
                r["event"]["toolCallId"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = order
        .iter()
        .flat_map(|id| {
            [
                ("tool_call".to_owned(), (*id).to_owned()),
                ("tool_result".to_owned(), (*id).to_owned()),
            ]
        })
        .collect();
    assert_eq!(sequence, expected);
    let result = |id: &str| -> &Value {
        of("tool_result")
            .into_iter()
            .find(|r| r["event"]["toolCallId"] == id)
            .unwrap_or_else(|| panic!("{id} has a result"))
    };
    let text = |id: &str| result(id)["event"]["content"].to_string();
    assert!(text("r1").contains("ALPHA-BEFORE"), "{}", text("r1"));
    assert!(text("r2").contains("BETA"), "{}", text("r2"));
    assert_eq!(result("r3")["event"]["isError"], true, "{}", text("r3"));
    assert!(text("r4").contains("b.txt"), "{}", text("r4"));
    assert_eq!(result("w")["event"]["isError"], false, "{}", text("w"));
    // Read after the edit, not with the reads before it.
    assert!(text("r5").contains("ALPHA-AFTER"), "{}", text("r5"));
    assert!(!text("r5").contains("ALPHA-BEFORE"), "{}", text("r5"));
    assert!(text("r6").contains("BETA"), "{}", text("r6"));
    // The model gets every result under its own call id on the next request.
    let requests = gateway.requests.lock().unwrap();
    let answered: Vec<&str> = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .filter_map(|m| m["tool_call_id"].as_str())
        .collect();
    assert_eq!(answered, order);
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "completed"));
}

/// A3: a run that fails before its `turn_started` writes no `turn_ended`, and the user still hears why.
#[tokio::test]
async fn a_turn_that_fails_before_it_starts_writes_no_end_and_reports_the_error() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-fail-before-start");
    let session = "native-fail-before-start";
    let gateway = Gateway::new(vec![
        Reply::final_text("first answer"),
        Reply::final_text("second answer"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "before-start-1")
        .await
        .unwrap();
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    std::fs::write(dir.join(".fail-event-turn_started"), "").unwrap();
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "again"), "before-start-2")
        .await
        .unwrap_err();
    assert!(error.contains("Injected"), "{error}");
    assert!(rig
        .sink
        .sent_to("native-window")
        .iter()
        .any(|e| e.kind == MessageType::SERVICE_ERROR.as_str()));
    std::fs::remove_file(dir.join(".fail-event-turn_started")).unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended")
            .count(),
        1
    );
    rig.services
        .native
        .execute(turn(session, &cwd, "go on"), "before-start-3")
        .await
        .unwrap();
    assert!(rig.services.native.store.read(&cwd, session).is_ok());
}

#[tokio::test]
async fn native_proactive_compaction_runs_before_a_request_at_the_threshold() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-threshold-compaction");
    let session = "native-threshold-compaction";
    let gateway = Gateway::new(vec![
        Reply::final_text("first"),
        Reply::final_text("Goal: summary text"),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    rig.services
        .native
        .config
        .update(&json!({"contextWindow":1000}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "first"), "threshold-1")
        .await
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "threshold-2")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let started = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "compaction_started"
                && record["event"]["trigger"] == "threshold"
        })
        .expect("threshold compaction started");
    assert_eq!(started["event"]["trigger"], "threshold");
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "compaction_committed"
            && record["event"]["trigger"] == "threshold"
            && record["event"]["summary"] == "Goal: summary text"
    }));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}
#[tokio::test]
async fn native_session_edit_grant_never_covers_git_metadata() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-git-metadata-grant");
    let session = "native-git-metadata-grant";
    std::fs::create_dir_all(std::path::Path::new(&cwd).join(".git")).unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "one",
            "write_file",
            json!({"path":"a.txt","content":"a"}),
        )]),
        Reply::final_text("first"),
        Reply::tools(vec![(
            "two",
            "write_file",
            json!({"path":".git/config","content":"[evil]\n"}),
        )]),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "write a");
    let running = tokio::spawn(async move { native.execute(first, "git-grant-1").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer_session(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let native = rig.services.native.clone();
    let second = turn(session, &cwd, "write git config");
    let running = tokio::spawn(async move { native.execute(second, "git-grant-2").await });
    let second_permission =
        wait_new_permission(&rig, permission["event"]["requestId"].as_str().unwrap()).await;
    assert_eq!(second_permission["event"]["name"], "write_file");
    answer(&rig.services.native, &second_permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(!std::path::Path::new(&cwd).join(".git/config").exists());
}

#[tokio::test]
async fn nested_rules_follow_only_the_package_the_model_touched() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-nested-rules");
    let root = std::path::Path::new(&cwd);
    std::fs::write(root.join("AGENTS.md"), "root rule").unwrap();
    std::fs::create_dir_all(root.join("packages/a")).unwrap();
    std::fs::create_dir_all(root.join("packages/b")).unwrap();
    std::fs::write(root.join("packages/a/AGENTS.md"), "package a rule").unwrap();
    std::fs::write(root.join("packages/b/AGENTS.md"), "package b rule").unwrap();
    std::fs::write(root.join("packages/a/file.txt"), "hello").unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "read-1",
            "read_file",
            json!({"path":"packages/a/file.txt"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "nested-rules", &cwd);
    rig.services
        .native
        .execute(turn("nested-rules", &cwd, "read the file"), "nested-rules")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let first = serde_json::to_string(&requests[0]["messages"]).unwrap();
    let second = serde_json::to_string(&requests[1]["messages"]).unwrap();
    assert!(first.contains("root rule") && !first.contains("package a rule"));
    assert!(second.contains("root rule") && second.contains("package a rule"));
    assert!(!second.contains("package b rule"));
    drop(requests);
    let records = rig
        .services
        .native
        .store
        .read(&cwd, "nested-rules")
        .unwrap();
    let contexts = records
        .iter()
        .filter(|record| record["event"]["type"] == "prompt_context")
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), 2);
    assert!(contexts[1]["event"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .any(|rule| rule["path"]
            .as_str()
            .is_some_and(|path| path.replace('\\', "/").ends_with("packages/a/AGENTS.md"))));
}

#[tokio::test]
async fn a_package_rule_stays_for_the_next_turn_so_the_prompt_does_not_change_back() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-stays");
    let root = std::path::Path::new(&cwd);
    std::fs::create_dir_all(root.join("packages/a")).unwrap();
    std::fs::write(root.join("packages/a/AGENTS.md"), "package a rule").unwrap();
    std::fs::write(root.join("packages/a/file.txt"), "hello").unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "read-1",
            "read_file",
            json!({"path":"packages/a/file.txt"}),
        )]),
        Reply::final_text("done"),
        Reply::final_text("done again"),
    ])
    .await;
    configure(&rig, &gateway, "rule-stays", &cwd);
    let native = rig.services.native.clone();
    native
        .execute(turn("rule-stays", &cwd, "read the file"), "rule-stays-1")
        .await
        .unwrap();
    native
        .execute(turn("rule-stays", &cwd, "and now?"), "rule-stays-2")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let (second, third) = (
        requests[1]["messages"].as_array().unwrap(),
        requests[2]["messages"].as_array().unwrap(),
    );
    assert!(serde_json::to_string(second)
        .unwrap()
        .contains("package a rule"));
    let second = conversation(second);
    assert_eq!(third[..second.len()], second[..]);
}

#[tokio::test]
async fn each_request_of_a_turn_starts_with_the_request_before_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-stable-prefix");
    std::fs::write(std::path::Path::new(&cwd).join("file.txt"), "hello").unwrap();
    let steps = |status: &str| json!({"steps":[{"step":"look","status":status}]});
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("plan-1", "update_plan", steps("in_progress"))]),
        Reply::tools(vec![("read-1", "read_file", json!({"path":"file.txt"}))]),
        Reply::tools(vec![("plan-2", "update_plan", steps("done"))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "stable-prefix", &cwd);
    rig.services
        .native
        .execute(turn("stable-prefix", &cwd, "look"), "stable-prefix")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    for pair in requests.windows(2) {
        assert_eq!(pair[0]["tools"], pair[1]["tools"]);
        let (old, new) = (
            pair[0]["messages"].as_array().unwrap(),
            pair[1]["messages"].as_array().unwrap(),
        );
        let old = conversation(old);
        assert_eq!(new[..old.len()], old[..]);
    }
}

#[tokio::test]
async fn a_first_native_mutation_in_a_package_waits_for_its_rules() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-rule-gate");
    let root = std::path::Path::new(&cwd);
    std::fs::create_dir_all(root.join("packages/a")).unwrap();
    std::fs::write(root.join("packages/a/AGENTS.md"), "package a rule").unwrap();
    std::fs::write(root.join("packages/a/existing.txt"), "hello").unwrap();
    let write = json!({"path":"packages/a/new.ts","content":"export const a = 1;\n"});
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "read-0",
                "read_file",
                json!({"path":"packages/a/existing.txt"}),
            ),
            ("write-1", "write_file", write.clone()),
        ]),
        Reply::tools(vec![("write-2", "write_file", write)]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "rule-gate", &cwd);
    let native = rig.services.native.clone();
    let running = tokio::spawn({
        let cwd = cwd.clone();
        async move {
            native
                .execute(turn("rule-gate", &cwd, "create the file"), "rule-gate")
                .await
        }
    });
    let permission = wait_event(&rig, "permission_requested").await;
    assert!(!root.join("packages/a/new.ts").exists());
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("packages/a/new.ts")).unwrap(),
        "export const a = 1;\n"
    );
    let records = rig.services.native.store.read(&cwd, "rule-gate").unwrap();
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "tool_result"
            && record["event"]["outcome"] == "not_started"
            && record["event"]["content"]["error"]
                .as_str()
                .is_some_and(|error| error.contains("Project rules"))
    }));
    let contexts = records
        .iter()
        .filter(|record| record["event"]["type"] == "prompt_context")
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), 2);
    assert!(contexts[1]["event"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .any(|rule| rule["path"]
            .as_str()
            .is_some_and(|path| path.replace('\\', "/").ends_with("packages/a/AGENTS.md"))));
    let requests = gateway.requests.lock().unwrap();
    let first = serde_json::to_string(&requests[0]["messages"]).unwrap();
    let second = serde_json::to_string(&requests[1]["messages"]).unwrap();
    assert!(!first.contains("package a rule"));
    assert!(second.contains("package a rule"));
}

/// The review of a pull request takes no instructions from the branch: the rules of a folder it
/// works in do not reach it later either, and no call waits for them.
#[tokio::test]
async fn a_run_without_project_rules_does_not_wait_for_a_packages_rules() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-no-rule-gate");
    let root = std::path::Path::new(&cwd);
    std::fs::create_dir_all(root.join("packages/a")).unwrap();
    std::fs::write(root.join("packages/a/CLAUDE.md"), "package a rule").unwrap();
    std::fs::write(root.join("packages/a/existing.txt"), "hello").unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "read-0",
                "read_file",
                json!({"path":"packages/a/existing.txt"}),
            ),
            (
                "write-1",
                "write_file",
                json!({"path":"packages/a/new.ts","content":"export const a = 1;\n"}),
            ),
        ]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "no-rule-gate", &cwd);
    let native = &rig.services.native;
    native.set_headless_policy(super::headless::HeadlessPolicy {
        allowed_tools: super::headless::parse_tool_list("write_file", true).unwrap(),
        no_project_rules: true,
        ..Default::default()
    });
    native
        .execute(
            turn("no-rule-gate", &cwd, "create the file"),
            "no-rule-gate",
        )
        .await
        .unwrap();
    assert!(root.join("packages/a/new.ts").exists());
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(!request.to_string().contains("package a rule"));
    }
}

#[tokio::test]
async fn native_mcp_sampling_makes_exactly_one_provider_attempt_per_failure() {
    for (status, body) in [
        (400u16, "bad request"),
        (429, "rate limited; retry after 0 seconds"),
        (500, "boom"),
    ] {
        let gateway = Gateway::new(vec![
            Reply::error(status, body),
            Reply::final_text("a retry would have used this reply"),
        ])
        .await;
        let profile = super::config::Profile {
            id: "default".into(),
            public: json!({
                "id": "default",
                "name": "mock",
                "protocol": "openai_chat_completions",
                "endpoint": gateway.endpoint,
                "model": "mock-native"
            }),
            api_key: "mock-native-secret".into(),
            simulation: None,
            oauth: None,
        };
        let mut events = Vec::new();
        let result = super::provider::sampling(
            &profile,
            vec![json!({"role": "user", "content": "summarize"})],
            64,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            |event, _| {
                events.push(event);
                Ok(())
            },
        )
        .await;
        assert!(result.is_err(), "HTTP {status} must fail");
        assert_eq!(
            gateway.requests.lock().unwrap().len(),
            1,
            "HTTP {status} must not retry"
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event["type"] == "provider_request")
                .count(),
            1
        );
        assert!(
            !events.iter().any(|event| event["type"] == "provider_retry"),
            "HTTP {status} must not emit a retry"
        );
    }
}

#[tokio::test]
async fn a_429_to_one_request_holds_the_next_request_to_that_gateway_until_its_wait_ends() {
    let gateway = Gateway::new(vec![
        Reply::error(429, "rate limited; retry after 2 seconds"),
        Reply::final_text("after the wait"),
        Reply::final_text("at once"),
    ])
    .await;
    let id = format!("gate-{}", uuid::Uuid::new_v4());
    let profile = || super::config::Profile {
        id: id.clone(),
        public: json!({
            "id": "gate",
            "name": "mock",
            "protocol": "openai_chat_completions",
            "endpoint": gateway.endpoint,
            "model": "mock-native"
        }),
        api_key: "mock-native-secret".into(),
        simulation: None,
        oauth: None,
    };
    let ask = |profile: super::config::Profile| async move {
        let mut events = Vec::new();
        let started = std::time::Instant::now();
        let result = super::provider::sampling(
            &profile,
            vec![json!({"role": "user", "content": "summarize"})],
            64,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            |event, _| {
                events.push(event);
                Ok(())
            },
        )
        .await;
        (result, events, started.elapsed())
    };
    // A sampling request goes once: the 429 ends it, and the gateway's wait is kept for the next one.
    let (first, _, _) = ask(profile()).await;
    assert!(first.is_err());
    let (second, events, took) = ask(profile()).await;
    assert!(second.is_ok(), "{second:?}");
    assert!(took >= std::time::Duration::from_millis(1500), "{took:?}");
    let waited = events
        .iter()
        .find(|event| event["type"] == "provider_retry")
        .expect("the wait is recorded");
    assert_eq!(waited["reason"], "shared");
    assert_eq!(waited["status"], 429);
    assert_eq!(waited["attempt"], 1);
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    // The answer opened the gate: the next request goes at once.
    let (third, events, took) = ask(profile()).await;
    assert!(third.is_ok(), "{third:?}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
    assert!(!events.iter().any(|event| event["type"] == "provider_retry"));
}

#[tokio::test]
async fn a_sampling_reply_cut_at_its_token_limit_says_so() {
    // A thinking model that spent the budget on its reasoning: some reasoning, no answer, `length`.
    let gateway = Gateway::new(vec![Reply::frames(vec![
        json!({"choices":[{"index":0,"delta":{"reasoning_content":"Reading the diff..."}}]}),
        json!({"choices":[{"index":0,"delta":{"content":""},"finish_reason":"length"}]}),
    ])])
    .await;
    let profile = super::config::Profile {
        id: "default".into(),
        public: json!({
            "id": "default",
            "name": "mock",
            "protocol": "openai_chat_completions",
            "endpoint": gateway.endpoint,
            "model": "mock-native"
        }),
        api_key: "mock-native-secret".into(),
        simulation: None,
        oauth: None,
    };
    let error = super::provider::sampling(
        &profile,
        vec![json!({"role": "user", "content": "review"})],
        64,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |_, _| Ok(()),
    )
    .await
    .unwrap_err();
    assert_eq!(
        error,
        "This request requires a nonempty, complete stop response without tool calls. The reply reached its token limit (64) before it finished."
    );
    assert!(super::provider::deviation(&error), "{error}");
}

#[tokio::test]
async fn native_mcp_sampling_connection_failure_is_not_retried() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    drop(listener);
    let profile = super::config::Profile {
        id: "default".into(),
        public: json!({
            "id": "default",
            "name": "mock",
            "protocol": "openai_chat_completions",
            "endpoint": endpoint,
            "model": "mock-native"
        }),
        api_key: "mock-native-secret".into(),
        simulation: None,
        oauth: None,
    };
    let mut events = Vec::new();
    let result = super::provider::sampling(
        &profile,
        vec![json!({"role": "user", "content": "summarize"})],
        64,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |event, _| {
            events.push(event);
            Ok(())
        },
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        events
            .iter()
            .filter(|event| event["type"] == "provider_request")
            .count(),
        1
    );
    assert!(!events.iter().any(|event| event["type"] == "provider_retry"));
}

#[cfg(windows)]
#[tokio::test]
async fn native_command_preview_reads_the_injected_paths_home_not_the_user_home() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "home",
            "run_command",
            json!({"command": "Write-Output 'home'"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    // A fixture toolchain proves the preview reads the injected home. The real `.cargo`/`.rustup`
    // must never appear even though this machine has them.
    let fixture_bin = rig.paths.home().join(".cargo").join("bin");
    std::fs::create_dir_all(&fixture_bin).unwrap();
    let fixture_bin =
        crate::native::sandbox::plain_canonical(std::fs::canonicalize(&fixture_bin).unwrap());
    let cwd = rig.project_dir("toolchain-home");
    let session = "toolchain-home";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &cwd, "run a command"), "home-check")
            .await
    });
    let permission = wait_event(&rig, "permission_requested").await;
    let policy = &permission["event"]["preview"]["sandbox"];
    assert_eq!(
        policy["readExecute"],
        json!([fixture_bin.to_string_lossy()]),
        "the preview must name the injected Paths home only: {policy}"
    );
    if let Some(real) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        // The fixture itself lives under the profile temp tree, so a `starts_with(USERPROFILE)`
        // check would be meaningless. The real toolchain path is what must never be named.
        let real_bin = std::path::PathBuf::from(real).join(".cargo").join("bin");
        let real_bin = crate::native::sandbox::plain_canonical(real_bin);
        for path in policy["readExecute"].as_array().unwrap() {
            let path = path.as_str().unwrap().to_lowercase();
            assert_ne!(
                path,
                real_bin.to_string_lossy().to_lowercase(),
                "the real user toolchain was named in the approval preview: {path}"
            );
        }
    }
    answer(&rig.services.native, &permission, false).unwrap();
    let _ = running.await;
}

/// A secret file's bytes reach the model only through an approved read, shown as the file's name and
/// never its text, and the approval goes through the ordinary card with no change to the runtime.
#[tokio::test]
async fn a_secret_file_read_waits_for_its_approval_and_a_declined_one_sends_nothing() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("declined", "read_file", json!({"path":".env"}))]),
        Reply::tools(vec![("approved", "read_file", json!({"path":".env"}))]),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-secret-read");
    let session = "native-secret-read";
    configure(&rig, &gateway, session, &cwd);
    std::fs::write(std::path::Path::new(&cwd).join(".env"), "TOKEN=hunter2\n").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "read the settings");
    let running = tokio::spawn(async move { native.execute(request, "test-task").await });
    let requested = |id: &'static str| {
        let rig = &rig;
        async move {
            tokio::time::timeout(Duration::from_secs(60), async {
                loop {
                    if let Some(found) = events(rig).into_iter().find(|e| {
                        e["event"]["type"] == "permission_requested"
                            && e["event"]["toolCallId"] == id
                    }) {
                        return found;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap()
        }
    };
    let first = requested("declined").await;
    assert_eq!(first["event"]["name"], "read_file");
    assert_eq!(first["event"]["preview"]["secretFile"], true);
    assert!(!first.to_string().contains("hunter2"));
    answer(&rig.services.native, &first, false).unwrap();
    let second = requested("approved").await;
    assert!(
        !serde_json::to_string(&gateway.requests.lock().unwrap().clone())
            .unwrap()
            .contains("hunter2")
    );
    answer(&rig.services.native, &second, true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let tool_text = |id: &str| {
        requests[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["tool_call_id"] == id)
            .unwrap()["content"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(tool_text("declined").starts_with("Error: The user declined"));
    assert_eq!(tool_text("approved"), "1: TOKEN=hunter2");
}

/// A process that ended between turns is news on the next request, without the model asking and
/// without the note staying in the conversation afterwards.
#[tokio::test]
async fn the_model_learns_a_background_process_ended_once_without_asking() {
    const NOTE: &str = "background processes of this chat ended";
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-process-ended-note");
    let session = "native-process-ended-note";
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 2; exit 3"
    } else {
        "sleep 2; exit 3"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "start",
            "start_process",
            json!({"command": command}),
        )]),
        Reply::final_text("started"),
        Reply::final_text("noted"),
        Reply::final_text("next"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);

    let native = rig.services.native.clone();
    let first = turn(session, &cwd, "start it");
    let running = tokio::spawn(async move { native.execute(first, "ended-1").await });
    let start = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &start, true).unwrap();
    running.await.unwrap().unwrap();

    wait_event(&rig, "process_ended").await;
    // No turn was running: the chat stays idle until the user writes.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);

    for (run, text) in [("ended-2", "what now"), ("ended-3", "and now")] {
        rig.services
            .native
            .execute(turn(session, &cwd, text), run)
            .await
            .unwrap();
    }

    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 4);
    let carrying: Vec<_> = requests
        .iter()
        .map(|request| request.to_string().contains(NOTE))
        .collect();
    assert_eq!(
        carrying.iter().filter(|carries| **carries).count(),
        1,
        "told exactly once: {carrying:?}"
    );
    assert!(!carrying[3], "the next request does not repeat it");
    let told = requests[carrying.iter().position(|carries| *carries).unwrap()].to_string();
    assert!(told.contains("exited with code 3"), "{told}");
}

// B3: `apply_patch` has no `path` of its own, so a patch into `.git` skipped its card on a chat's
// edit grant. Every file of the patch counts now.
#[test]
fn a_patch_into_git_metadata_always_asks() {
    let patch =
        |path: &str| json!({"tool":"apply_patch","files":[{"path":"/w/a.txt"},{"path":path}]});
    assert!(super::touches_git_metadata(&patch(
        "/w/.git/hooks/pre-commit"
    )));
    assert!(super::touches_git_metadata(&patch("C:/w/.GIT/config")));
    assert!(!super::touches_git_metadata(&patch("/w/b.txt")));
    assert!(super::touches_git_metadata(
        &json!({"path":"/w/.git/config"})
    ));
    assert!(!super::touches_git_metadata(
        &json!({"path":"/w/.github/x"})
    ));
}

#[tokio::test]
async fn another_mcp_server_changing_costs_neither_the_call_nor_the_turn() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-other-server");
    let session = "native-mcp-other-server";
    let first = Mock::new("normal").await;
    let a = create(&rig.services.native.mcp, &first.url);
    enable(&rig.services.native.mcp, &a);
    let second = Mock::new("normal").await;
    let b = rig
        .services
        .native
        .mcp
        .mutate(
            "create",
            &json!({"name":"Other","config":{"type":"http","url":second.url,"headers":{}}}),
        )
        .unwrap()["server"]
        .clone();
    enable(&rig.services.native.mcp, &b);
    let on_a = model_name(a["id"].as_str().unwrap(), "external/mutate");
    let on_b = model_name(b["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("a-call", &on_a, json!({"value":1}))]),
        Reply::tools(vec![("b-call", &on_b, json!({"value":2}))]),
        Reply::final_text("Done with A"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use both servers");
    let running = tokio::spawn(async move { native.execute(request, "mcp-other").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert_eq!(permission["event"]["toolCallId"], "a-call");
    // B is turned off in Settings while A's card waits.
    rig.services
        .native
        .mcp
        .mutate(
            "enable",
            &json!({"serverId":b["id"],"revision":b["revision"],"enabled":false}),
        )
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(first.calls(), 1, "A's approved call was not sent");
    assert_eq!(second.calls(), 0, "B was called after it was turned off");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let b_result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == "b-call")
        .unwrap();
    assert_eq!(b_result["event"]["outcome"], "not_started");
    assert!(records.iter().any(|r| {
        r["event"]["type"] == "mcp_server_skipped" && r["event"]["serverId"] == b["id"]
    }));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

// ---- Tool approval modes (Settings › Permissions › Tool approvals) ----

/// The window follows one chat at a time, so a test that runs several chats points it at each.
fn focus(rig: &TestRig, session: &str, cwd: &str) {
    rig.services
        .sessions
        .subscribe("native-window", session, Some(cwd));
}

/// The open card of one tool call, whichever chat it is in.
async fn wait_card(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(event) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["toolCallId"] == call
            }) {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No card for {call}: {:?}", events(rig)))
}

fn requested(rig: &TestRig) -> usize {
    events(rig)
        .iter()
        .filter(|event| event["event"]["type"] == "permission_requested")
        .count()
}

fn granted_scope(rig: &TestRig, call: &str) -> Option<String> {
    events(rig)
        .iter()
        .find(|event| {
            event["event"]["type"] == "permission_granted" && event["event"]["toolCallId"] == call
        })
        .and_then(|event| event["event"]["scope"].as_str().map(str::to_owned))
}

/// "Allow in every chat" / "Allow from now on": the answer that asks to keep the approval.
fn answer_always(runtime: &NativeRuntime, record: &Value, approved: bool) -> Result<(), String> {
    runtime.answer_with_fields(
        record["sessionId"].as_str().unwrap(),
        PermissionAnswer {
            always: true,
            run: record["runId"].as_str().unwrap(),
            request: record["event"]["requestId"].as_str().unwrap(),
            call: record["event"]["toolCallId"].as_str().unwrap(),
            approved,
            session: false,
            network: false,
            rule: None,
            reason: None,
            secret: None,
        },
    )
}

fn rules_json(rig: &TestRig) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(rig.paths.data_dir().join("native-permission-rules.json"))
            .unwrap(),
    )
    .unwrap()
}

fn write_reply(call: &str, path: &str) -> Reply {
    Reply::tools(vec![(
        call,
        "write_file",
        json!({"path":path,"content":"x"}),
    )])
}

#[tokio::test]
async fn ask_mode_ignores_an_earlier_chat_grant_and_the_card_offers_no_chat_option() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-ask");
    let session = "approval-ask";
    let gateway = Gateway::new(vec![
        write_reply("one", "a.txt"),
        Reply::final_text("first"),
        write_reply("two", "b.txt"),
        Reply::final_text("second"),
        write_reply("three", "c.txt"),
        Reply::final_text("third"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let first = turn(session, &cwd, "write a");
    let running = tokio::spawn(async move { native.execute(first, "ask-1").await });
    let card = wait_card(&rig, "one").await;
    // The default card is exactly what it was: no mode, nothing to keep for every chat.
    assert!(card["event"]["preview"].get("approvalMode").is_none());
    assert!(card["event"]["preview"].get("mayAllowEveryChat").is_none());
    answer_session(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();

    rig.services
        .native
        .set_tool_approval_mode("edits", "ask")
        .await
        .unwrap();
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let second = turn(session, &cwd, "write b");
    let running = tokio::spawn(async move { native.execute(second, "ask-2").await });
    let card = wait_card(&rig, "two").await;
    assert_eq!(card["event"]["preview"]["approvalMode"], json!("ask"));
    assert!(card["event"]["preview"].get("mayAllowEveryChat").is_none());
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(requested(&rig), 2, "the earlier chat grant was ignored");
    // The grant was not deleted: with the default back it applies again.
    rig.services
        .native
        .set_tool_approval_mode("edits", "default")
        .await
        .unwrap();
    focus(&rig, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write c"), "ask-3")
        .await
        .unwrap();
    assert_eq!(requested(&rig), 2);
    assert_eq!(granted_scope(&rig, "three").as_deref(), Some("session"));
}

#[tokio::test]
async fn chat_mode_remembers_on_a_plain_approval_for_that_chat_only() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-chat");
    rig.services
        .native
        .set_tool_approval_mode("edits", "chat")
        .await
        .unwrap();
    let gateway = Gateway::new(vec![
        write_reply("one", "a.txt"),
        Reply::final_text("first"),
        write_reply("two", "b.txt"),
        Reply::final_text("second"),
        write_reply("three", "c.txt"),
        Reply::final_text("third"),
    ])
    .await;
    configure(&rig, &gateway, "chat-one", &cwd);
    configure(&rig, &gateway, "chat-two", &cwd);
    let native = rig.services.native.clone();
    focus(&rig, "chat-one", &cwd);
    let first = turn("chat-one", &cwd, "write a");
    let running = tokio::spawn(async move { native.execute(first, "chat-1").await });
    let card = wait_card(&rig, "one").await;
    assert_eq!(card["event"]["preview"]["approvalMode"], json!("chat"));
    // A plain approval (no session flag) is enough in this mode.
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        rig.services.native.chat_grants("chat-one")["edits"],
        json!(true)
    );

    focus(&rig, "chat-one", &cwd);

    rig.services
        .native
        .execute(turn("chat-one", &cwd, "write b"), "chat-2")
        .await
        .unwrap();
    assert_eq!(requested(&rig), 1);
    assert_eq!(granted_scope(&rig, "two").as_deref(), Some("session"));

    // Another chat asks again.
    let native = rig.services.native.clone();
    focus(&rig, "chat-two", &cwd);
    let third = turn("chat-two", &cwd, "write c");
    let running = tokio::spawn(async move { native.execute(third, "chat-3").await });
    let card = wait_card(&rig, "three").await;
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(requested(&rig), 2);
}

#[tokio::test]
async fn an_mcp_tool_kept_for_every_chat_goes_without_a_card_until_its_identity_changes() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-saved");
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    let call = |id: &str| Reply::tools(vec![(id, &name, json!({"value":3}))]);
    let gateway = Gateway::new(vec![
        call("a1"),
        Reply::final_text("a"),
        call("b1"),
        Reply::final_text("b"),
        call("c1"),
        Reply::final_text("c"),
        call("d1"),
        Reply::final_text("d"),
    ])
    .await;
    for session in ["chat-a", "chat-b", "chat-c", "chat-d"] {
        configure(&rig, &gateway, session, &cwd);
    }

    // Chat A: the default card offers it, and the answer keeps this exact tool.
    let native = rig.services.native.clone();
    focus(&rig, "chat-a", &cwd);
    let first = turn("chat-a", &cwd, "go");
    let running = tokio::spawn(async move { native.execute(first, "saved-a").await });
    let card = wait_card(&rig, "a1").await;
    assert_eq!(card["event"]["preview"]["mayAllowEveryChat"], json!(true));
    assert!(card["event"]["preview"].get("approvalMode").is_none());
    answer_always(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.calls(), 1);
    let stored = rules_json(&rig);
    assert_eq!(stored["grants"].as_array().unwrap().len(), 1);
    assert_eq!(stored["grants"][0]["group"], json!("mcp"));
    assert_eq!(
        stored["grants"][0]["label"],
        json!("Fixture · external/mutate")
    );
    // The saved identity is the exact key the chat grant uses.
    let key = stored["grants"][0]["key"].as_str().unwrap();
    assert!(key.starts_with(&format!("{}:", server["id"].as_str().unwrap())));
    assert!(key.ends_with(":external/mutate"));

    // Chat B: no card, and the journal says why.
    focus(&rig, "chat-b", &cwd);
    rig.services
        .native
        .execute(turn("chat-b", &cwd, "go"), "saved-b")
        .await
        .unwrap();
    assert_eq!(mcp.calls(), 2);
    assert_eq!(requested(&rig), 1);
    assert_eq!(granted_scope(&rig, "b1").as_deref(), Some("saved"));

    // Ask every time overrides it for as long as it is set, and the card offers nothing to keep.
    rig.services
        .native
        .set_tool_approval_mode("mcp", "ask")
        .await
        .unwrap();
    let native = rig.services.native.clone();
    focus(&rig, "chat-c", &cwd);
    let third = turn("chat-c", &cwd, "go");
    let running = tokio::spawn(async move { native.execute(third, "saved-c").await });
    let card = wait_card(&rig, "c1").await;
    assert_eq!(card["event"]["preview"]["approvalMode"], json!("ask"));
    assert!(card["event"]["preview"].get("mayAllowEveryChat").is_none());
    assert!(answer_always(&rig.services.native, &card, true).is_err());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.calls(), 2);
    rig.services
        .native
        .set_tool_approval_mode("mcp", "default")
        .await
        .unwrap();

    // A changed server configuration is another identity: it asks again.
    let updated = rig.services.native.mcp.mutate(
        "update",
        &json!({"serverId":server["id"],"revision":server["revision"],"name":"Fixture renamed","config":server["config"]}),
    )
    .unwrap()["server"]
        .clone();
    enable(&rig.services.native.mcp, &updated);
    let native = rig.services.native.clone();
    focus(&rig, "chat-d", &cwd);
    let fourth = turn("chat-d", &cwd, "go");
    let running = tokio::spawn(async move { native.execute(fourth, "saved-d").await });
    let card = wait_card(&rig, "d1").await;
    assert_eq!(card["event"]["preview"]["mayAllowEveryChat"], json!(true));
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(mcp.calls(), 2);
    // The old grant is still listed for the user to delete; it can only never match again.
    assert_eq!(rules_json(&rig)["grants"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn always_mode_keeps_a_plain_approval_for_every_chat() {
    use super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-always-mode");
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    let call = |id: &str| Reply::tools(vec![(id, &name, json!({"value":3}))]);
    let gateway = Gateway::new(vec![
        call("a1"),
        Reply::final_text("a"),
        call("b1"),
        Reply::final_text("b"),
    ])
    .await;
    configure(&rig, &gateway, "mode-a", &cwd);
    configure(&rig, &gateway, "mode-b", &cwd);
    rig.services
        .native
        .set_tool_approval_mode("mcp", "always")
        .await
        .unwrap();
    let native = rig.services.native.clone();
    focus(&rig, "mode-a", &cwd);
    let first = turn("mode-a", &cwd, "go");
    let running = tokio::spawn(async move { native.execute(first, "mode-1").await });
    let card = wait_card(&rig, "a1").await;
    assert_eq!(card["event"]["preview"]["approvalMode"], json!("always"));
    assert_eq!(card["event"]["preview"]["mayAllowEveryChat"], json!(true));
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(rules_json(&rig)["grants"].as_array().unwrap().len(), 1);
    focus(&rig, "mode-b", &cwd);
    rig.services
        .native
        .execute(turn("mode-b", &cwd, "go"), "mode-2")
        .await
        .unwrap();
    assert_eq!(requested(&rig), 1);
    assert_eq!(granted_scope(&rig, "b1").as_deref(), Some("saved"));
    assert_eq!(mcp.calls(), 2);
}

#[tokio::test]
async fn keeping_an_approval_for_every_chat_is_refused_for_a_command_and_when_declined() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-always-refused");
    let session = "approval-always-refused";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "one",
            "run_command",
            json!({"command":echo_command("kept")}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "refused-1").await });
    let card = wait_card(&rig, "one").await;
    assert!(card["event"]["preview"].get("mayAllowEveryChat").is_none());
    // The card showed nothing to keep, so no answer can keep it; the card stays answerable.
    assert!(answer_always(&rig.services.native, &card, true).is_err());
    assert!(answer_always(&rig.services.native, &card, false).is_err());
    // A mode a group does not offer is refused by the core too.
    assert!(rig
        .services
        .native
        .set_tool_approval_mode("commands", "always")
        .await
        .is_err());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(!rig
        .paths
        .data_dir()
        .join("native-permission-rules.json")
        .exists());
}

#[tokio::test]
async fn a_chats_remembered_approvals_can_be_listed_and_forgotten() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-forget");
    let session = "approval-forget";
    let gateway = Gateway::new(vec![
        write_reply("one", "a.txt"),
        Reply::final_text("first"),
        write_reply("two", "b.txt"),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let first = turn(session, &cwd, "write a");
    let running = tokio::spawn(async move { native.execute(first, "forget-1").await });
    let card = wait_card(&rig, "one").await;
    answer_session(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        rig.services.native.chat_grants(session)["edits"],
        json!(true)
    );
    rig.services.native.clear_grants(session);
    let view = rig.services.native.chat_grants(session);
    assert_eq!(view["edits"], json!(false));
    assert_eq!(view["commands"], json!(0));
    // Forgetting changes nothing about the history; the next call simply asks again.
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let second = turn(session, &cwd, "write b");
    let running = tokio::spawn(async move { native.execute(second, "forget-2").await });
    let card = wait_card(&rig, "two").await;
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(requested(&rig), 2);
}

#[tokio::test]
async fn a_broken_approvals_file_asks_the_default_card_with_one_notice() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-broken");
    let session = "approval-broken";
    let gateway = Gateway::new(vec![
        write_reply("one", "a.txt"),
        write_reply("two", "b.txt"),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let broken = r#"{"version":1,"rules":[],"tools":{"edits":"nope"}}"#;
    std::fs::write(dir.join("native-permission-rules.json"), broken).unwrap();
    let native = rig.services.native.clone();
    focus(&rig, session, &cwd);
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "broken-1").await });
    let card = wait_card(&rig, "one").await;
    assert!(card["event"]["preview"].get("approvalMode").is_none());
    answer(&rig.services.native, &card, false).unwrap();
    let card = wait_card(&rig, "two").await;
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|event| event["event"]["type"] == "permission_rule_notice")
            .count(),
        1
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("native-permission-rules.json")).unwrap(),
        broken
    );
}

#[tokio::test]
async fn a_saved_web_host_goes_without_a_card_in_another_chat_and_only_for_that_host() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("approval-saved-web");
    let host = "saved-grant.invalid";
    rig.services
        .native
        .rules
        .save_grant(super::tool_approvals::ToolGroup::WebFetch, host, host)
        .await
        .unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "web_fetch",
            json!({"url":format!("https://{host}/page")}),
        )]),
        Reply::final_text("first"),
        Reply::tools(vec![(
            "w2",
            "web_fetch",
            json!({"url":"https://other-saved-grant.invalid/page"}),
        )]),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, "web-a", &cwd);
    configure(&rig, &gateway, "web-b", &cwd);
    focus(&rig, "web-a", &cwd);
    rig.services
        .native
        .execute(turn("web-a", &cwd, "fetch"), "web-1")
        .await
        .unwrap();
    assert_eq!(requested(&rig), 0);
    assert_eq!(granted_scope(&rig, "w1").as_deref(), Some("saved"));

    // Another host is another identity: it asks, and the card offers to keep it.
    let native = rig.services.native.clone();
    focus(&rig, "web-b", &cwd);
    let second = turn("web-b", &cwd, "fetch other");
    let running = tokio::spawn(async move { native.execute(second, "web-2").await });
    let card = wait_card(&rig, "w2").await;
    assert_eq!(card["event"]["preview"]["mayAllowEveryChat"], json!(true));
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(requested(&rig), 1);
    assert_eq!(rules_json(&rig)["grants"].as_array().unwrap().len(), 1);
}
