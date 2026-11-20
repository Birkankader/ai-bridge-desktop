//! Named profiles: documented model discovery and a credential that never leaves the provider call.
use super::{configure, events, turn, Gateway, Reply};
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Models {
    base: String,
    seen: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Models {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Models {
    async fn new(body: String) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let headers = read_headers(&mut socket).await;
                recorded.lock().unwrap().push(headers.clone());
                // The client may stop reading at its size bound; that is the point of this fixture.
                let _ = socket
                    .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes())
                    .await;
            }
        });
        Self { base, seen, task }
    }
}

async fn read_headers(socket: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
        if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            return String::from_utf8(bytes).unwrap();
        }
    }
}

#[tokio::test]
async fn discovery_uses_the_documented_endpoint_with_the_credential_only_there() {
    let rig = TestRig::new();
    let mut entries = (0..520)
        .map(|index| json!({"id":format!("model-{index}")}))
        .collect::<Vec<_>>();
    entries.push(json!({"id":"model-0"}));
    entries.push(json!({"id":""}));
    let server = Models::new(json!({"data":entries}).to_string()).await;
    rig.services
        .native
        .config
        .update(&json!({
            "endpoint":format!("{}/v1/chat/completions", server.base),
            "model":"model-0",
            "apiKey":"mock-native-secret",
            "embeddingModel":null
        }))
        .unwrap();
    let listed = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(listed.len(), 500, "the list is bounded");
    assert_eq!(listed[0], "model-0");
    assert!(!listed.iter().any(|model| model.is_empty()));
    // The credential goes to the derived list URL and nowhere else, and lists nothing secret.
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("GET /v1/models HTTP/1.1"),
        "{}",
        seen[0]
    );
    assert!(seen[0]
        .to_ascii_lowercase()
        .contains("authorization: bearer mock-native-secret"));
    assert!(!listed
        .iter()
        .any(|model| model.contains("mock-native-secret")));
    // The second call answers from memory; Refresh asks the provider again.
    rig.services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(server.seen.lock().unwrap().len(), 1, "cached in memory");
    rig.services.native.config.models(None, true).await.unwrap();
    assert_eq!(
        server.seen.lock().unwrap().len(),
        2,
        "Refresh bypasses the cache"
    );
}

#[tokio::test]
async fn anthropic_discovery_asks_for_one_full_page_of_models() {
    let rig = TestRig::new();
    let server =
        Models::new(json!({"data":[{"id":"claude-a"},{"id":"claude-b"}]}).to_string()).await;
    rig.services
        .native
        .config
        .update(&json!({
            "protocol":"anthropic_messages",
            "endpoint":format!("{}/v1/messages", server.base),
            "model":"claude-a",
            "apiKey":"mock-native-secret",
            "embeddingModel":null
        }))
        .unwrap();
    let listed = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(listed, ["claude-a", "claude-b"]);
    // `GET /v1/models` answers one page of 20 by default on this protocol.
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("GET /v1/models?limit=1000 HTTP/1.1"),
        "{}",
        seen[0]
    );
    let headers = seen[0].to_ascii_lowercase();
    assert!(headers.contains("x-api-key: mock-native-secret"));
    assert!(headers.contains("anthropic-version: 2023-06-01"));
}

#[tokio::test]
async fn discovery_is_bounded_and_refuses_endpoints_without_a_list_path() {
    let rig = TestRig::new();
    let oversized = json!({"data":(0..6000).map(|index| json!({"id":format!("{index}-{}", "x".repeat(240))})).collect::<Vec<_>>()}).to_string();
    let server = Models::new(oversized).await;
    rig.services
        .native
        .config
        .update(&json!({
            "endpoint":format!("{}/v1/chat/completions", server.base),
            "model":"m",
            "apiKey":"mock-native-secret",
            "embeddingModel":null
        }))
        .unwrap();
    let error = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap_err();
    assert!(error.contains("size limit"), "{error}");
    // A URL whose documented list path cannot be derived never contacts anything.
    rig.services
        .native
        .config
        .update(&json!({"endpoint":"https://gateway.example/custom"}))
        .unwrap();
    let error = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap_err();
    assert!(error.contains("type the model ID"), "{error}");
    assert!(rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .is_err());
}

/// A gateway for one test: `GET /…/models` answers `models`, a chat request answers one short reply.
/// Each connection is served on its own, so a list that hangs holds nothing else up.
struct Both {
    endpoint: String,
    lists: Arc<Mutex<Vec<String>>>,
    chats: Arc<Mutex<Vec<Value>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Both {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Clone)]
enum ListAnswer {
    Status(u16, String),
    Hang,
}
impl Both {
    async fn new(models: ListAnswer, chat: Vec<Value>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        let lists = Arc::new(Mutex::new(Vec::new()));
        let chats = Arc::new(Mutex::new(Vec::new()));
        let (seen_lists, seen_chats) = (lists.clone(), chats.clone());
        let chat = chat
            .iter()
            .map(|frame| format!("data: {frame}\n\n"))
            .collect::<String>()
            + "data: [DONE]\n\n";
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let (models, chat) = (models.clone(), chat.clone());
                let (seen_lists, seen_chats) = (seen_lists.clone(), seen_chats.clone());
                tokio::spawn(async move {
                    let mut bytes = read_headers(&mut socket).await.into_bytes();
                    let head_end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
                    if head.starts_with("GET ") {
                        seen_lists.lock().unwrap().push(head);
                        let (status, body) = match models {
                            ListAnswer::Status(status, body) => (status, body),
                            ListAnswer::Hang => {
                                tokio::time::sleep(std::time::Duration::from_secs(600)).await;
                                return;
                            }
                        };
                        let _ = socket.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                        return;
                    }
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    let mut buffer = [0; 4096];
                    while bytes.len() < head_end + length {
                        let n = socket.read(&mut buffer).await.unwrap();
                        assert!(n > 0);
                        bytes.extend_from_slice(&buffer[..n]);
                    }
                    seen_chats
                        .lock()
                        .unwrap()
                        .push(serde_json::from_slice(&bytes[head_end..]).unwrap());
                    let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{chat}", chat.len()).as_bytes()).await;
                });
            }
        });
        Self {
            endpoint,
            lists,
            chats,
            task,
        }
    }
}

fn plain_reply() -> Vec<Value> {
    vec![
        json!({"choices":[{"index":0,"delta":{"content":"done"},"finish_reason":"stop"}]}),
        json!({"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":5}}),
    ]
}

fn budgets(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|envelope| envelope.kind == crate::MessageType::CONTEXT_BUDGET.as_str())
        .filter_map(|envelope| envelope.payload)
        .collect()
}

/// The profile of a test gateway, with a turn asking its list as the app does.
fn on_gateway(rig: &TestRig, gateway: &Both, model: &str, session: &str, cwd: &str) {
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    let config = &rig.services.native.config;
    config
        .ask_on_turn
        .store(true, std::sync::atomic::Ordering::SeqCst);
    config
        .update(&json!({"endpoint":gateway.endpoint,"model":model,"apiKey":"mock-native-secret","embeddingModel":null}))
        .unwrap();
    rig.services.connections.add("native-window");
    rig.services
        .sessions
        .subscribe("native-window", session, Some(cwd));
}

async fn until_source(rig: &TestRig, source: &str) -> Value {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let public = rig.services.native.config.get().unwrap();
            if public["contextWindowSource"] == source {
                return public;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}

/// The gateway's own number replaces the default, is asked for once, and never outranks the user.
#[tokio::test]
async fn a_turn_asks_the_gateway_once_and_the_budget_follows_what_it_says() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-discovery");
    let session = "native-discovery";
    let list = json!({"data":[{"id":"GLM-5.3-Flash","context_length":640000,"max_output_tokens":128000,"modalities":["text","image"],"supports_reasoning":true}]});
    let gateway = Both::new(ListAnswer::Status(200, list.to_string()), plain_reply()).await;
    on_gateway(&rig, &gateway, "GLM-5.3-Flash", session, &cwd);
    let before = rig.services.native.config.get().unwrap();
    assert_eq!(before["contextWindowSource"], "default");
    assert_eq!(before["effectiveContextWindow"], 1_000_000);
    rig.services
        .native
        .execute(turn(session, &cwd, "one"), "discovery-1")
        .await
        .unwrap();
    let public = until_source(&rig, "gateway").await;
    assert_eq!(public["effectiveContextWindow"], 640_000);
    assert_eq!(public["modelCapabilities"]["maxOutputTokens"], 128_000);
    assert_eq!(public["modelCapabilities"]["imageInput"], true);
    assert_eq!(public["modelCapabilities"]["reasoning"], true);
    // The file holds none of it: it is known for this run of the app only.
    let file = std::fs::read_to_string(rig.paths.data_dir().join("native-provider.json")).unwrap();
    assert!(!file.contains("640000"), "{file}");
    rig.services
        .native
        .execute(turn(session, &cwd, "two"), "discovery-2")
        .await
        .unwrap();
    assert_eq!(budgets(&rig).last().unwrap()["contextWindow"], 640_000);
    assert_eq!(gateway.lists.lock().unwrap().len(), 1, "asked once");
    // The credential and only the documented list path; the turn's body is untouched by it.
    let asked = gateway.lists.lock().unwrap()[0].clone();
    assert!(asked.starts_with("GET /v1/models HTTP/1.1"), "{asked}");
    // The user's own number wins from the next turn, and clearing it gives the gateway's back.
    rig.services
        .native
        .config
        .update(&json!({"contextWindow":70000}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "three"), "discovery-3")
        .await
        .unwrap();
    assert_eq!(budgets(&rig).last().unwrap()["contextWindow"], 70_000);
    // A push after a reply says what the prompt was made of, adding up to the provider's count.
    let last = budgets(&rig).last().unwrap().clone();
    let parts = last["breakdown"]["parts"].as_array().unwrap();
    assert_eq!(
        parts
            .iter()
            .map(|part| part["tokens"].as_i64().unwrap())
            .sum::<i64>(),
        12,
        "{last}"
    );
    for id in ["system", "tools", "dialogue"] {
        assert!(parts.iter().any(|part| part["id"] == id), "{id}: {last}");
    }
    // Three turns of the same size did not grow the context, so no runway is claimed.
    assert!(last.get("turnsLeft").is_none(), "{last}");
    let cleared = rig
        .services
        .native
        .config
        .update(&json!({"contextWindow":null}))
        .unwrap();
    assert_eq!(cleared["contextWindowSource"], "gateway");
    assert_eq!(
        gateway.lists.lock().unwrap().len(),
        1,
        "a save of the window keeps the list"
    );
}

/// A gateway that lists nothing useful costs the turn nothing, and its model keeps the default.
#[tokio::test]
async fn a_failing_or_silent_list_neither_delays_nor_fails_a_turn() {
    for answer in [
        ListAnswer::Hang,
        ListAnswer::Status(500, json!({"error":{"message":"list is down"}}).to_string()),
        ListAnswer::Status(200, json!({"data":[]}).to_string()),
    ] {
        let rig = TestRig::new();
        let cwd = rig.project_dir("native-discovery-down");
        let session = "native-discovery-down";
        let gateway = Both::new(answer.clone(), plain_reply()).await;
        on_gateway(&rig, &gateway, "glm-5.3-flash", session, &cwd);
        // The hanging list's own limit is 10 s; a turn waiting on it could not finish under that.
        let started = std::time::Instant::now();
        rig.services
            .native
            .execute(turn(session, &cwd, "one"), "discovery-down-1")
            .await
            .unwrap();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
        rig.services
            .native
            .execute(turn(session, &cwd, "two"), "discovery-down-2")
            .await
            .unwrap();
        assert_eq!(gateway.chats.lock().unwrap().len(), 2);
        assert_eq!(gateway.lists.lock().unwrap().len(), 1, "asked once");
        assert_eq!(budgets(&rig).last().unwrap()["contextWindow"], 1_000_000);
        assert_eq!(
            rig.services.native.config.get().unwrap()["contextWindowSource"],
            "default"
        );
    }
}

/// An unknown model on a gateway that says nothing has an unknown window: nothing is made up.
#[tokio::test]
async fn another_model_gets_no_made_up_window() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-discovery-other");
    let session = "native-discovery-other";
    let gateway = Both::new(ListAnswer::Status(404, String::new()), plain_reply()).await;
    on_gateway(&rig, &gateway, "company/other", session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "one"), "discovery-other")
        .await
        .unwrap();
    assert_eq!(budgets(&rig).last().unwrap()["contextWindow"], 0);
    assert!(rig
        .services
        .native
        .config
        .get()
        .unwrap()
        .get("contextWindowSource")
        .is_none());
}

/// A failed list still offers the default model, and says the gateway's own words without the key.
#[tokio::test]
async fn the_model_list_falls_back_to_the_default_and_names_the_failure() {
    let rig = TestRig::new();
    let gateway = Both::new(
        ListAnswer::Status(
            401,
            json!({"error":{"message":"Token mock-native-secret has expired"}}).to_string(),
        ),
        plain_reply(),
    )
    .await;
    let config = &rig.services.native.config;
    config
        .update(&json!({"endpoint":gateway.endpoint,"model":"mine","apiKey":"mock-native-secret","embeddingModel":null}))
        .unwrap();
    let answer = config.model_list(None, false).await.unwrap();
    assert_eq!(
        answer["models"],
        json!([crate::native::config::DEFAULT_MODEL])
    );
    assert_eq!(answer["source"], "default");
    let error = answer["error"].as_str().unwrap();
    assert!(error.contains("HTTP 401"), "{error}");
    assert!(error.contains("has expired"), "{error}");
    assert!(
        !answer.to_string().contains("mock-native-secret"),
        "{answer}"
    );
    // The fallback is only an offer: the user's model stays what it was.
    assert_eq!(config.get().unwrap()["model"], "mine");
    // Nothing cached, so Refresh asks again; an unknown profile is still an error.
    config.model_list(None, true).await.unwrap();
    assert_eq!(gateway.lists.lock().unwrap().len(), 2);
    assert!(config.model_list(Some("missing"), false).await.is_err());
    // An endpoint with no list path offers the same, with the reason.
    config
        .update(&json!({"endpoint":"https://gateway.example/custom"}))
        .unwrap();
    let answer = config.model_list(None, false).await.unwrap();
    assert_eq!(
        answer["models"],
        json!([crate::native::config::DEFAULT_MODEL])
    );
    assert!(answer["error"]
        .as_str()
        .unwrap()
        .contains("type the model ID"));
}

/// The list goes out with the profile's own headers, and a list answers what it was asked.
#[tokio::test]
async fn discovery_sends_the_custom_headers_and_a_good_list_has_no_error() {
    let rig = TestRig::new();
    let server = Models::new(json!({"data":[{"id":"a"}]}).to_string()).await;
    let config = &rig.services.native.config;
    config
        .update(&json!({"endpoint":format!("{}/v1/chat/completions", server.base),"apiKey":"mock-native-secret","embeddingModel":null,"headers":{"X-Team":"core"}}))
        .unwrap();
    let answer = config.model_list(None, false).await.unwrap();
    assert_eq!(answer["models"], json!(["a"]));
    assert_eq!(answer["source"], "gateway");
    assert!(answer.get("error").is_none());
    assert!(server.seen.lock().unwrap()[0]
        .to_ascii_lowercase()
        .contains("x-team: core"));
    // Saving another header is a reason to ask again; saving a window is not.
    config.update(&json!({"contextWindow":1000})).unwrap();
    config.model_list(None, false).await.unwrap();
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    config
        .update(&json!({"headers":{"X-Team":"other"}}))
        .unwrap();
    config.model_list(None, false).await.unwrap();
    assert_eq!(server.seen.lock().unwrap().len(), 2);
}

/// The Test connection row says the gateway's words, bounded, and never the key.
#[tokio::test]
async fn the_connection_test_says_the_gateways_words_without_the_key() {
    let rig = TestRig::new();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = read_headers(&mut socket).await;
            let body =
                json!({"error":{"message":"Key mock-native-secret lacks plan access"}}).to_string();
            let _ = socket.write_all(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    rig.services
        .native
        .config
        .update(&json!({"endpoint":format!("{base}/v1/chat/completions"),"apiKey":"mock-native-secret","embeddingModel":null}))
        .unwrap();
    rig.router()
        .handle(
            "main",
            crate::testing::envelope(
                crate::MessageType::TEST_NATIVE_PROVIDER.as_str(),
                Some("r1"),
                json!({}),
            ),
        )
        .await;
    let ack = rig
        .sink
        .sent_to("main")
        .into_iter()
        .find(|envelope| envelope.kind == "ACK")
        .unwrap()
        .payload
        .unwrap();
    task.abort();
    assert_eq!(ack["status"], "error", "{ack}");
    let message = ack["message"].as_str().unwrap();
    assert!(message.contains("lacks plan access"), "{message}");
    assert!(!message.contains("mock-native-secret"), "{message}");
}

/// The composer's microphone: a recording goes through the router to the profile's speech-to-text
/// model beside its chat endpoint, with its key, and the words come back in the answer; a profile
/// without a model says so and sends nothing.
#[tokio::test]
async fn a_recording_through_the_router_comes_back_as_words() {
    use base64::Engine as _;
    let rig = TestRig::new();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let record = seen.clone();
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let read = socket.read(&mut chunk).await.unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            record
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&request).into_owned());
            let body = json!({"text":" Merhaba "}).to_string();
            let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    let audio = base64::engine::general_purpose::STANDARD.encode(b"RIFFfakeWAVE");
    let ask = |id: &'static str| {
        let router = rig.router();
        let audio = audio.clone();
        async move {
            router
                .handle(
                    "main",
                    crate::testing::envelope(
                        crate::MessageType::TRANSCRIBE_AUDIO.as_str(),
                        Some(id),
                        json!({"audio": audio, "mimeType": "audio/wav", "language": "tr"}),
                    ),
                )
                .await;
        }
    };
    let answer = |id: &str| {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|envelope| envelope.kind == "ACK" && envelope.request_id.as_deref() == Some(id))
            .unwrap()
            .payload
            .unwrap()
    };
    rig.services
        .native
        .config
        .update(&json!({"endpoint":format!("{base}/v1/chat/completions"),"apiKey":"mock-native-secret","embeddingModel":null,"transcriptionModel":null}))
        .unwrap();
    ask("none").await;
    let refused = answer("none");
    assert_eq!(refused["status"], "error", "{refused}");
    assert!(refused["message"]
        .as_str()
        .unwrap()
        .contains("speech-to-text model"));
    assert!(seen.lock().unwrap().is_empty());

    rig.services
        .native
        .config
        .update(&json!({"transcriptionModel":"whisper-large-v3"}))
        .unwrap();
    ask("words").await;
    let ack = answer("words");
    task.abort();
    assert_eq!(ack["status"], "ok", "{ack}");
    assert_eq!(ack["text"], "Merhaba");
    let request = seen.lock().unwrap().remove(0);
    assert!(
        request.starts_with("POST /v1/audio/transcriptions?model=whisper-large-v3 "),
        "{request}"
    );
    assert!(request
        .to_ascii_lowercase()
        .contains("authorization: bearer mock-native-secret"));
    assert!(request.contains("whisper-large-v3"));
    assert!(request.contains("RIFFfakeWAVE"));
    assert!(request.contains("name=\"language\"\r\n\r\ntr\r\n"));
}

/// The context label's cache share comes from the provider's own usage, and from nothing else.
#[tokio::test]
async fn the_budget_carries_the_cache_share_only_when_the_provider_reports_one() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-cache-share");
    let session = "native-cache-share";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"a"},"finish_reason":"stop"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":80}}}),
        ]),
        Reply::final_text("b"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "one"), "cache-1")
        .await
        .unwrap();
    let last = budgets(&rig).last().unwrap().clone();
    assert_eq!(last["totalTokens"], 100);
    assert_eq!(last["cachedPromptTokens"], 80);
    // A turn starts from the journal's last usage, so it reads the same share back.
    let before = budgets(&rig).len();
    rig.services
        .native
        .execute(turn(session, &cwd, "two"), "cache-2")
        .await
        .unwrap();
    let next = budgets(&rig);
    assert_eq!(next[before]["cachedPromptTokens"], 80);
    // The next reply says nothing about a cache, so nothing is shown.
    let last = next.last().unwrap();
    assert_eq!(last["totalTokens"], 12);
    assert!(last.get("cachedPromptTokens").is_none(), "{last}");
}

/// A chat's profile choice, its journal record and what a new chat starts from.
#[tokio::test]
async fn a_chat_keeps_its_own_profile_and_model_and_records_the_switch() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-model-switch");
    let session = "native-model-switch";
    let gateway = Gateway::new(vec![Reply::final_text("first answer")]).await;
    configure(&rig, &gateway, session, &cwd);
    let active = rig.services.native.config.get().unwrap();
    let active_id = active["id"].as_str().unwrap().to_owned();
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "switch-task")
        .await
        .unwrap();
    let created = rig.services.native.config.create("Other", None).unwrap();
    let other = created["profiles"][1]["id"].as_str().unwrap().to_owned();
    rig.services
        .native
        .config
        .update(&json!({"profileId":other,"endpoint":gateway.endpoint,"model":"other-default","apiKey":"other-secret","embeddingModel":null}))
        .unwrap();
    // The chat's own choice is stored and recorded as one app-owned journal event.
    rig.services
        .native
        .set_model(&cwd, session, &other, "other-model")
        .unwrap();
    let choice = rig
        .services
        .native
        .store
        .model_choice(&cwd, session)
        .unwrap()
        .unwrap();
    assert_eq!(choice["profileId"], json!(other));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let switched = records
        .iter()
        .find(|record| record["event"]["type"] == "model_switched")
        .unwrap();
    assert_eq!(switched["event"]["profileId"], json!(other));
    assert_eq!(switched["event"]["model"], "other-model");
    assert_eq!(switched["provider"], Value::Null);
    assert_eq!(events(&rig), records);
    // The chat's model comes from its choice; a new chat answers from the active profile.
    let chat = rig
        .services
        .native
        .chat_model(Some(&cwd), Some(session))
        .unwrap();
    assert_eq!(chat["profileId"], json!(other));
    assert_eq!(chat["model"], "other-model");
    assert_eq!(chat["choiceMissing"], false);
    let fresh = rig.services.native.chat_model(None, None).unwrap();
    assert_eq!(fresh["profileId"], json!(active_id));
    // A profile that loses its credential refuses the send instead of falling back to another one.
    rig.services
        .native
        .config
        .update(&json!({"profileId":other,"apiKey":null}))
        .unwrap();
    let refused = rig
        .services
        .native
        .execute(turn(session, &cwd, "again"), "switch-task-2")
        .await
        .unwrap_err();
    assert!(refused.contains("API key"), "{refused}");
    // Deleting the profile fails the chat closed and the picker says the choice is gone.
    let deleted = rig.services.native.config.delete(&other).unwrap();
    assert_eq!(deleted["activeProfileId"], json!(active_id));
    let missing = rig
        .services
        .native
        .chat_model(Some(&cwd), Some(session))
        .unwrap();
    assert_eq!(missing["choiceMissing"], true);
    assert!(rig
        .services
        .native
        .execute(turn(session, &cwd, "again"), "switch-task-3")
        .await
        .unwrap_err()
        .contains("no longer exists"));
}

/// The stored key never reaches a journal, a push or a log.
#[tokio::test]
async fn the_provider_credential_never_reaches_a_journal_push_or_log() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-credential");
    let session = "native-credential";
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "credential-task")
        .await
        .unwrap();
    let directory = rig.services.native.store.directory(&cwd, session).unwrap();
    let journal = std::fs::read(directory.join("journal.jsonl")).unwrap();
    assert!(
        !String::from_utf8_lossy(&journal).contains("mock-native-secret"),
        "the journal must never hold the credential"
    );
    for envelope in rig.sink.sent_to("native-window") {
        assert!(
            !serde_json::to_string(&envelope)
                .unwrap()
                .contains("mock-native-secret"),
            "a push must never hold the credential"
        );
    }
    for envelope in rig.sink.broadcasts() {
        assert!(!serde_json::to_string(&envelope)
            .unwrap()
            .contains("mock-native-secret"));
    }
    let logs = rig.paths.data_dir().join("logs");
    if let Ok(entries) = std::fs::read_dir(logs) {
        for entry in entries.flatten() {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                assert!(
                    !String::from_utf8_lossy(&bytes).contains("mock-native-secret"),
                    "{} must never hold the credential",
                    entry.path().display()
                );
            }
        }
    }
}
