//! The Anthropic Messages protocol against a scripted loopback SSE server. No live service.
use super::{events, turn};
use crate::native::{config::Profile, provider};
use crate::protocol::MessageType;
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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
/// One scripted SSE body per accepted connection; the connection closes at the end.
impl Gateway {
    async fn new(bodies: Vec<String>) -> Self {
        Self::open(bodies, false).await
    }
    /// `hold` sends no length and keeps the socket open, so the provider stream never completes.
    async fn open(bodies: Vec<String>, hold: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = format!("http://{}/exact/messages", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let task = tokio::spawn(async move {
            for body in bodies {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let (headers, request) = request(&mut socket).await;
                assert!(headers.starts_with("POST /exact/messages HTTP/1.1"));
                let lower = headers.to_ascii_lowercase();
                assert!(lower.contains("x-api-key: mock-native-secret"));
                assert!(lower.contains("anthropic-version: 2023-06-01"));
                assert!(!lower.contains("authorization:"), "no bearer auth");
                seen.lock().unwrap().push(request);
                let head = if hold {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                };
                socket.write_all(head.as_bytes()).await.unwrap();
                socket.write_all(body.as_bytes()).await.unwrap();
                if hold {
                    tokio::time::sleep(Duration::from_secs(30)).await;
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
        if let Some(index) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
            break index + 4;
        }
    };
    let headers = String::from_utf8(bytes[..end].to_vec()).unwrap();
    let length = headers
        .lines()
        .find_map(|line| {
            line.split_once(':')
                .filter(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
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

fn sse(frames: Vec<(&str, Value)>) -> String {
    frames
        .into_iter()
        .map(|(name, value)| format!("event: {name}\r\ndata: {value}\r\n\r\n"))
        .collect()
}

fn start(rig: &TestRig, gateway: &Gateway, session: &str, cwd: &str) {
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .native
        .config
        .update(&json!({
            "protocol":"anthropic_messages",
            "endpoint":gateway.endpoint,
            "model":"claude-test-exact",
            "apiKey":"mock-native-secret"
        }))
        .unwrap();
    rig.services.connections.add("native-window");
    rig.services
        .sessions
        .subscribe("native-window", session, Some(cwd));
}

fn text_answer() -> String {
    sse(vec![
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg-1","usage":{"input_tokens":11,"output_tokens":1}}}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done."}}),
        ),
        (
            "content_block_stop",
            json!({"type":"content_block_stop","index":0}),
        ),
        (
            "message_delta",
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}),
        ),
        ("message_stop", json!({"type":"message_stop"})),
    ])
}

#[tokio::test]
async fn the_messages_protocol_assembles_a_tool_call_across_deltas_and_sends_the_result_back() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-anthropic-tool");
    let session = "native-anthropic-tool";
    std::fs::write(std::path::Path::new(&cwd).join("note.txt"), "file body").unwrap();
    let tool_stream = sse(vec![
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg-1","usage":{"input_tokens":21,"output_tokens":1}}}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Reading it."}}),
        ),
        (
            "content_block_stop",
            json!({"type":"content_block_stop","index":0}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu-1","name":"list_files","input":{}}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pa"}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"th\":\".\"}"}}),
        ),
        (
            "content_block_stop",
            json!({"type":"content_block_stop","index":1}),
        ),
        (
            "message_delta",
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}),
        ),
        ("message_stop", json!({"type":"message_stop"})),
    ]);
    let gateway = Gateway::new(vec![tool_stream, text_answer()]).await;
    start(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    native
        .execute(turn(session, &cwd, "List the project"), "anthropic-task")
        .await
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2, "one tool round trip");
    // The Messages API request has no OpenAI fields and translates the shared context.
    assert_eq!(requests[0]["model"], "claude-test-exact");
    assert_eq!(requests[0]["stream"], true);
    assert!(requests[0].get("stream_options").is_none());
    assert!(requests[0]["max_tokens"].as_u64().unwrap() > 0);
    assert!(requests[0]["system"]
        .as_str()
        .unwrap()
        .contains("AI Bridge"));
    assert_eq!(requests[0]["messages"][0]["role"], "user");
    let tools = requests[0]["tools"].as_array().unwrap();
    let listing = tools
        .iter()
        .find(|tool| tool["name"] == "list_files")
        .expect("list_files is offered with the Messages API's own tool shape");
    assert!(listing["input_schema"]["properties"].is_object());
    assert!(tools.iter().all(|tool| tool.get("function").is_none()));
    // The second request carries the tool use and its result as the API's own block types.
    let sent = requests[1]["messages"].as_array().unwrap();
    let tool_use = sent
        .iter()
        .flat_map(|message| message["content"].as_array().cloned().unwrap_or_default())
        .find(|block| block["type"] == "tool_use")
        .expect("the assistant tool call is sent back as tool_use");
    assert_eq!(tool_use["id"], "toolu-1");
    assert_eq!(tool_use["name"], "list_files");
    assert_eq!(tool_use["input"], json!({"path":"."}));
    let result = sent
        .iter()
        .flat_map(|message| message["content"].as_array().cloned().unwrap_or_default())
        .find(|block| block["type"] == "tool_result")
        .expect("the tool result is sent back as tool_result");
    assert_eq!(result["tool_use_id"], "toolu-1");
    assert!(result["content"].as_str().unwrap().contains("note.txt"));

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records, events(&rig), "the push and the journal agree");
    let frame = records
        .iter()
        .find(|record| {
            record["provider"]["raw"]["type"] == "content_block_start"
                && record["provider"]["raw"]["content_block"]["type"] == "tool_use"
        })
        .unwrap();
    assert_eq!(frame["provider"]["protocol"], "anthropic_messages");
    assert_eq!(
        frame["provider"]["raw"]["content_block"]["name"],
        "list_files"
    );
    // Usage records belong to one request each: the window's second request (the plain answer,
    // 11 tokens) also reports usage, so pick the tool stream's own request.
    let request = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_request")
        .unwrap()["event"]["requestId"]
        .clone();
    let usage = records
        .iter()
        .filter(|record| {
            record["event"]["type"] == "usage" && record["event"]["requestId"] == request
        })
        .next_back()
        .unwrap();
    assert_eq!(usage["event"]["usage"]["prompt_tokens"], 21);
    assert_eq!(usage["event"]["usage"]["completion_tokens"], 9);
}

#[tokio::test]
async fn a_mid_stream_messages_error_that_does_not_heal_stops_the_turn_and_keeps_the_original_frame(
) {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-anthropic-error");
    let session = "native-anthropic-error";
    let body = sse(vec![
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg-1","usage":{"input_tokens":5,"output_tokens":1}}}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"partial"}}),
        ),
        (
            "error",
            json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded","future_field":true}}),
        ),
    ]);
    // The first attempt and the six a server failure gets.
    let gateway = Gateway::new(vec![body; 7]).await;
    start(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "Say something"), "anthropic-error-task")
        .await
        .unwrap_err();
    assert!(error.contains("Provider is overloaded"), "{error}");
    assert!(provider::outage(&error));
    assert_eq!(gateway.requests.lock().unwrap().len(), 7);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let raw = records
        .iter()
        .find(|record| record["provider"]["raw"]["type"] == "error")
        .unwrap();
    assert_eq!(raw["provider"]["raw"]["error"]["future_field"], true);
    assert_eq!(events(&rig), records);
    let ended = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_ended")
        .unwrap();
    assert_eq!(ended["event"]["status"], "failed");
}

#[tokio::test]
async fn a_refusal_stop_reason_completes_the_answer_without_tool_calls() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-anthropic-refusal");
    let session = "native-anthropic-refusal";
    let body = sse(vec![
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg-1","usage":{"input_tokens":7,"output_tokens":1}}}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"I can't help with that."}}),
        ),
        (
            "content_block_stop",
            json!({"type":"content_block_stop","index":0}),
        ),
        (
            "message_delta",
            json!({"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":6}}),
        ),
        ("message_stop", json!({"type":"message_stop"})),
    ]);
    let gateway = Gateway::new(vec![body]).await;
    start(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(
            turn(session, &cwd, "Do the forbidden thing"),
            "anthropic-refusal-task",
        )
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let message = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_message")
        .unwrap();
    assert_eq!(
        message["event"]["message"]["content"],
        "I can't help with that."
    );
    assert!(message["event"]["message"].get("tool_calls").is_none());
    let ended = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_ended")
        .unwrap();
    assert_eq!(ended["event"]["status"], "completed");
}

#[tokio::test]
async fn a_refusal_never_becomes_a_compaction_summary_or_a_sampling_result() {
    // `refusal` ends an answer without finishing it, so a request that needs a plain summary or
    // one sampling result fails instead of storing the refusal as either.
    let body = sse(vec![
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg-1","usage":{"input_tokens":9,"output_tokens":1}}}),
        ),
        (
            "content_block_start",
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"I can't summarize that."}}),
        ),
        (
            "content_block_stop",
            json!({"type":"content_block_stop","index":0}),
        ),
        (
            "message_delta",
            json!({"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":5}}),
        ),
        ("message_stop", json!({"type":"message_stop"})),
    ]);
    let gateway = Gateway::new(vec![body.clone(), body]).await;
    let profile = Profile {
        id: "refusal".into(),
        public: json!({"id":"refusal","name":"Refusal","protocol":"anthropic_messages","endpoint":gateway.endpoint,"model":"claude-test-exact"}),
        api_key: "mock-native-secret".into(),
    };
    let messages = vec![json!({"role":"user","content":"Summarize the conversation."})];
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let summary = provider::stream_for(
        &profile,
        messages.clone(),
        vec![],
        cancel,
        "compaction",
        |_, _| Ok(()),
    )
    .await
    .unwrap_err();
    assert!(summary.contains("complete stop response"), "{summary}");
    let sampled = provider::sampling(
        &profile,
        messages,
        64,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |_, _| Ok(()),
    )
    .await
    .unwrap_err();
    assert!(sampled.contains("complete stop response"), "{sampled}");
}

#[tokio::test]
async fn cancelling_a_messages_stream_ends_the_turn_as_cancelled() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-anthropic-cancel");
    let session = "native-anthropic-cancel";
    // A frame that never completes: the handler holds the connection open.
    let body = sse(vec![(
        "content_block_delta",
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"thinking"}}),
    )]);
    let gateway = Gateway::open(vec![body], true).await;
    start(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let working = cwd.clone();
    let running = tokio::spawn(async move {
        native
            .execute(
                turn(session, &working, "Wait forever"),
                "anthropic-cancel-task",
            )
            .await
    });
    let session_id = session.to_owned();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if events(&rig)
                .iter()
                .any(|event| event["event"]["type"] == "text_delta")
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(rig.services.native.stop(&session_id));
    let error = running.await.unwrap().unwrap_err();
    assert_eq!(error, "Cancelled");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let ended = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_ended")
        .unwrap();
    assert_eq!(ended["event"]["status"], "cancelled");
    assert!(!rig
        .sink
        .sent_to("native-window")
        .iter()
        .any(
            |envelope| envelope.kind == MessageType::ENGINE_EVENT.as_str()
                && envelope
                    .payload
                    .as_ref()
                    .is_some_and(|payload| payload["event"]["type"] == "error")
        ));
}
