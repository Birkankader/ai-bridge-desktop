//! Ports `chat-completions-image-proxy.test.ts`: a local mock gateway on 127.0.0.1, never a real API.

use super::*;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener as TokioListener, TcpStream};

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// What the gateway answers: status, headers, and the body in pieces (written with a pause between
/// them, so the proxy sees them arrive separately).
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    chunks: Vec<String>,
}

impl Reply {
    fn json(body: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type", "application/json".into())],
            chunks: vec![body.to_owned()],
        }
    }
}

type Answer = Box<dyn Fn(&Seen) -> Reply + Send + Sync>;

struct Gateway {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    answer: Arc<Mutex<Answer>>,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

async fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut buffer = Vec::new();
    let mut piece = [0u8; 8192];
    let head_end = loop {
        let read = stream.read(&mut piece).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&piece[..read]);
        if let Some(at) = find(&buffer, b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let url = request_line.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    while buffer.len() < head_end + length {
        let read = stream.read(&mut piece).await.ok()?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&piece[..read]);
    }
    let body = String::from_utf8_lossy(&buffer[head_end..(head_end + length).min(buffer.len())])
        .into_owned();
    Some(Seen {
        method,
        url,
        headers,
        body,
    })
}

impl Gateway {
    async fn start() -> Self {
        let listener = TokioListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let answer: Arc<Mutex<Answer>> = Arc::new(Mutex::new(Box::new(|_| Reply::json("{}"))));
        let (seen_in, answer_in) = (Arc::clone(&seen), Arc::clone(&answer));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let (seen, answer) = (Arc::clone(&seen_in), Arc::clone(&answer_in));
                tokio::spawn(async move {
                    let Some(request) = read_request(&mut stream).await else {
                        return;
                    };
                    lock(&seen).push(request.clone());
                    let reply = (lock(&answer))(&request);
                    let mut head = format!("HTTP/1.1 {} X\r\n", reply.status);
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("connection: close\r\n\r\n");
                    if stream.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    for chunk in &reply.chunks {
                        if stream.write_all(chunk.as_bytes()).await.is_err() {
                            return;
                        }
                        let _ = stream.flush().await;
                        tokio::time::sleep(Duration::from_millis(15)).await;
                    }
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self { port, seen, answer }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/gateway", self.port)
    }

    fn answer_with(&self, answer: impl Fn(&Seen) -> Reply + Send + Sync + 'static) {
        *lock(&self.answer) = Box::new(answer);
    }

    fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }
}

fn env_of(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), json!(value)))
        .collect()
}

fn launch(proxy: &ImageProxy, gateway: &Gateway, models: &[&str]) -> String {
    let env = chat_completions_image_env(
        proxy,
        &json!(models),
        &env_of(&[("ANTHROPIC_BASE_URL", &format!("{}/", gateway.url()))]),
    )
    .unwrap()
    .expect("the setting applies");
    env.into_iter()
        .find(|(name, _)| name == "ANTHROPIC_BASE_URL")
        .unwrap()
        .1
}

fn client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("content-type", "application/json"),
        ("authorization", "Bearer fixture-only-token"),
        ("anthropic-version", "2023-06-01"),
        ("anthropic-beta", "x"),
        ("x-office-tenant", "dev"),
    ]
}

async fn post(url: &str, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut request = client().post(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    request.body(body).send().await.unwrap()
}

async fn json_of(response: reqwest::Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

fn image_message(model: &str, stream: bool) -> String {
    json!({
        "model": model, "max_tokens": 64, "stream": stream,
        "messages": [{ "role": "user", "content": [
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw0K" } },
            { "type": "text", "text": "Color?" }
        ] }]
    })
    .to_string()
}

#[test]
fn applies_only_to_a_non_empty_list_and_a_gateway_that_is_not_anthropic_bedrock_vertex_or_foundry()
{
    let proxy = ImageProxy::new();
    let gateway_env = env_of(&[("ANTHROPIC_BASE_URL", "https://gateway.example")]);
    let applies = |models: Value, env: &Map<String, Value>| {
        chat_completions_image_env(&proxy, &models, env).unwrap()
    };
    assert_eq!(applies(json!([]), &gateway_env), None);
    assert_eq!(applies(Value::Null, &gateway_env), None);
    assert_eq!(applies(json!(["glm-*"]), &Map::new()), None);
    assert_eq!(
        applies(
            json!(["glm-*"]),
            &env_of(&[("ANTHROPIC_BASE_URL", "https://api.anthropic.com/")])
        ),
        None
    );
    assert_eq!(
        applies(
            json!(["glm-*"]),
            &env_of(&[("ANTHROPIC_BASE_URL", "file:///etc")])
        ),
        None
    );
    let mut bedrock = gateway_env.clone();
    bedrock.insert("CLAUDE_CODE_USE_BEDROCK".into(), json!("1"));
    assert_eq!(applies(json!(["glm-*"]), &bedrock), None);
    // Not a list of model ids at all: left alone.
    assert_eq!(applies(json!("glm-*"), &gateway_env), None);
    assert_eq!(applies(json!([" "]), &gateway_env), None);

    let first = applies(json!(["glm-*"]), &gateway_env).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].0, "ANTHROPIC_BASE_URL");
    let url = &first[0].1;
    let id = url
        .strip_prefix(&format!("http://127.0.0.1:{}/", proxy.port().unwrap()))
        .expect("on the loopback address");
    assert!(
        id.len() == 32
            && id
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    bedrock.insert("CLAUDE_CODE_USE_BEDROCK".into(), json!("0"));
    assert_eq!(applies(json!(["glm-*"]), &bedrock), Some(first.clone()));
    assert_ne!(
        applies(json!(["other"]), &gateway_env).unwrap()[0].1,
        first[0].1
    );
}

#[test]
fn keeps_an_http_proxy_away_from_the_loopback_address() {
    let proxy = ImageProxy::new();
    let env = chat_completions_image_env(
        &proxy,
        &json!(["glm-*"]),
        &env_of(&[
            ("ANTHROPIC_BASE_URL", "https://gateway.example"),
            ("HTTPS_PROXY", "http://proxy:3128"),
            ("NO_PROXY", ".corp"),
        ]),
    )
    .unwrap()
    .unwrap();
    let get = |name: &str| env.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    assert_eq!(get("NO_PROXY"), Some(".corp,127.0.0.1,localhost"));
    assert_eq!(get("no_proxy"), Some(".corp,127.0.0.1,localhost"));
    // Without an existing exemption list it is just the two addresses.
    let env = chat_completions_image_env(
        &proxy,
        &json!(["glm-*"]),
        &env_of(&[
            ("ANTHROPIC_BASE_URL", "https://gateway.example"),
            ("http_proxy", "http://p"),
        ]),
    )
    .unwrap()
    .unwrap();
    assert!(env.contains(&("NO_PROXY".to_owned(), "127.0.0.1,localhost".to_owned())));
}

#[tokio::test]
async fn passes_a_request_without_an_image_through_untouched_query_and_headers_included() {
    let gateway = Gateway::start().await;
    gateway.answer_with(|_| Reply {
        status: 200,
        headers: vec![
            ("content-type", "text/event-stream".into()),
            ("request-id", "req_1".into()),
        ],
        chunks: vec!["event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".into()],
    });
    let proxy = ImageProxy::new();
    let body = json!({ "model": "GLM-5.3-Flash", "stream": true, "messages": [{ "role": "user", "content": "hi" }] })
        .to_string();

    let response = post(
        &format!(
            "{}/v1/messages?beta=true",
            launch(&proxy, &gateway, &["glm-*"])
        ),
        &headers(),
        body.clone(),
    )
    .await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["request-id"], "req_1");
    assert_eq!(
        response.text().await.unwrap(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let seen = gateway.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].url, "/gateway/v1/messages?beta=true");
    assert_eq!(seen[0].body, body);
    assert_eq!(
        seen[0].header("authorization"),
        Some("Bearer fixture-only-token")
    );
    assert_eq!(seen[0].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(seen[0].header("x-office-tenant"), Some("dev"));
}

#[tokio::test]
async fn passes_an_image_request_through_when_its_model_is_not_listed() {
    let gateway = Gateway::start().await;
    gateway.answer_with(|_| Reply::json(r#"{"type":"message"}"#));
    let proxy = ImageProxy::new();

    post(
        &format!("{}/v1/messages", launch(&proxy, &gateway, &["glm-*"])),
        &headers(),
        image_message("claude-sonnet-4-5", false),
    )
    .await;

    assert_eq!(gateway.seen()[0].url, "/gateway/v1/messages");
}

#[tokio::test]
async fn sends_a_listed_models_image_request_to_chat_completions_and_streams_the_answer_back_as_messages_events(
) {
    let gateway = Gateway::start().await;
    gateway.answer_with(|_| Reply {
        status: 200,
        headers: vec![("content-type", "text/event-stream".into())],
        chunks: vec![
            "data: {\"id\":\"chatcmpl-1\",\"model\":\"GLM-5.3-Flash\",\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n".into(),
            "data: {\"choices\":[{\"delta\":{\"content\":\"Gr\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"con".into(),
            "tent\":\"een\"},\"finish_reason\":\"stop\"}]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":90,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n".into(),
        ],
    });
    let proxy = ImageProxy::new();

    let response = post(
        &format!(
            "{}/v1/messages?beta=true",
            launch(&proxy, &gateway, &["GLM-5.3-flash"])
        ),
        &headers(),
        image_message("GLM-5.3-Flash", true),
    )
    .await;

    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let text = response.text().await.unwrap();
    let seen = gateway.seen();
    assert_eq!(seen[0].url, "/gateway/v1/chat/completions");
    assert_eq!(
        seen[0].header("authorization"),
        Some("Bearer fixture-only-token")
    );
    assert_eq!(seen[0].header("x-office-tenant"), Some("dev"));
    assert_eq!(seen[0].header("anthropic-version"), None);
    assert_eq!(seen[0].header("accept"), Some("text/event-stream"));
    let sent: Value = serde_json::from_str(&seen[0].body).unwrap();
    assert_eq!(
        sent,
        json!({
            "model": "GLM-5.3-Flash", "max_tokens": 64, "stream": true, "stream_options": { "include_usage": true },
            "messages": [{ "role": "user", "content": [
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0K" } },
                { "type": "text", "text": "Color?" }
            ] }]
        })
    );
    let deltas: Vec<Value> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect();
    let kinds: Vec<&str> = deltas.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ]
    );
    let streamed: String = deltas
        .iter()
        .filter(|e| e["type"] == "content_block_delta")
        .map(|e| e["delta"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(streamed, "Green");
    assert_eq!(deltas[5]["delta"]["stop_reason"], "end_turn");
    assert_eq!(
        deltas[5]["usage"],
        json!({ "input_tokens": 90, "output_tokens": 2 })
    );
}

#[tokio::test]
async fn answers_a_non_streaming_image_request_with_a_messages_answer_and_an_x_api_key_becomes_a_bearer_token(
) {
    let gateway = Gateway::start().await;
    gateway.answer_with(|_| {
        Reply::json(
            &json!({
                "id": "chatcmpl-2",
                "choices": [{ "finish_reason": "stop", "message": { "content": "Green" } }],
                "usage": { "prompt_tokens": 5, "completion_tokens": 1 }
            })
            .to_string(),
        )
    });
    let proxy = ImageProxy::new();

    let response = post(
        &format!("{}/v1/messages", launch(&proxy, &gateway, &["glm-*"])),
        &[
            ("content-type", "application/json"),
            ("x-api-key", "fixture-key"),
        ],
        image_message("glm-5.3-flash", false),
    )
    .await;

    let answer = json_of(response).await;
    assert_eq!(answer["type"], "message");
    assert_eq!(
        answer["content"],
        json!([{ "type": "text", "text": "Green" }])
    );
    assert_eq!(answer["stop_reason"], "end_turn");
    let seen = gateway.seen();
    assert_eq!(seen[0].header("authorization"), Some("Bearer fixture-key"));
    assert_eq!(seen[0].header("x-api-key"), None);
    assert_eq!(seen[0].header("accept"), Some("application/json"));
}

#[tokio::test]
async fn returns_a_gateway_error_as_a_messages_error_with_its_status_and_retry_after() {
    let gateway = Gateway::start().await;
    gateway.answer_with(|_| Reply {
        status: 429,
        headers: vec![
            ("content-type", "application/json".into()),
            ("retry-after", "20".into()),
        ],
        chunks: vec![r#"{"error":{"message":"Per-minute rate limit exceeded."}}"#.into()],
    });
    let proxy = ImageProxy::new();

    let response = post(
        &format!("{}/v1/messages", launch(&proxy, &gateway, &["glm-*"])),
        &headers(),
        image_message("glm-5.3-flash", true),
    )
    .await;

    assert_eq!(response.status(), 429);
    assert_eq!(response.headers()["retry-after"], "20");
    assert_eq!(
        json_of(response).await,
        json!({ "type": "error", "error": { "type": "rate_limit_error", "message": "Per-minute rate limit exceeded." } })
    );
}

#[tokio::test]
async fn refuses_unknown_routes_and_foreign_host_headers() {
    let gateway = Gateway::start().await;
    let proxy = ImageProxy::new();
    let base = url::Url::parse(&launch(&proxy, &gateway, &["glm-*"])).unwrap();
    let origin = format!("http://127.0.0.1:{}", base.port().unwrap());

    let unknown = client()
        .post(format!(
            "{origin}/0123456789abcdef0123456789abcdef/v1/messages"
        ))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);

    // A foreign Host header: a web page reaching the loopback address by another name.
    let mut stream = TcpStream::connect(("127.0.0.1", base.port().unwrap()))
        .await
        .unwrap();
    let request = format!(
        "POST {}/v1/messages HTTP/1.1\r\nHost: evil.example\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
        base.path()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains("permission_error"));
    assert!(gateway.seen().is_empty());
}

#[tokio::test]
async fn reports_an_unreachable_gateway_as_a_bad_gateway_error() {
    let proxy = ImageProxy::new();
    // A port nobody listens on: bind and drop.
    let closed = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    };
    let env = env_of(&[(
        "ANTHROPIC_BASE_URL",
        &format!("http://127.0.0.1:{closed}/gateway"),
    )]);
    let base = chat_completions_image_env(&proxy, &json!(["glm-*"]), &env)
        .unwrap()
        .unwrap()[0]
        .1
        .clone();

    let response = post(
        &format!("{base}/v1/messages"),
        &headers(),
        image_message("other", false),
    )
    .await;

    assert_eq!(response.status(), 502);
    let body = json_of(response).await;
    assert_eq!(body["error"]["type"], "api_error");
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .starts_with("AI Bridge could not reach the gateway: "));
}

#[test]
fn listens_on_the_loopback_address_only_and_closing_forgets_every_route() {
    let proxy = ImageProxy::new();
    let url = proxy
        .base_url("http://gateway.example", &["glm-*".to_owned()])
        .unwrap();
    let port = proxy.port().unwrap();
    assert!(url.starts_with(&format!("http://127.0.0.1:{port}/")));
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    // Not on the machine's other addresses.
    if let Ok(local) = std::net::UdpSocket::bind(("0.0.0.0", 0))
        .and_then(|s| s.connect(("192.0.2.1", 9)).map(|()| s))
        .and_then(|s| s.local_addr())
    {
        if !local.ip().is_loopback() && !local.ip().is_unspecified() {
            assert!(std::net::TcpStream::connect_timeout(
                &SocketAddr::new(local.ip(), port),
                Duration::from_millis(500)
            )
            .is_err());
        }
    }
    proxy.close();
    assert_eq!(proxy.port(), None);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    // A new run is a new route table: the old id is gone.
    let again = proxy
        .base_url("http://gateway.example", &["glm-*".to_owned()])
        .unwrap();
    assert!(again.starts_with("http://127.0.0.1:"));
}

// The thread of the server can end before anyone asks it to stop (its runtime could not be built,
// its listener failed). The proxy used to go on handing out the URL of a port nobody listens on.
#[test]
fn a_server_whose_thread_ended_by_itself_is_started_again() {
    let proxy = ImageProxy::new();
    let exited = Arc::new(AtomicBool::new(false));
    let mark = ExitMark(Arc::clone(&exited));
    let thread = std::thread::spawn(move || {
        let _mark = mark;
        // The thread fails at once.
    });
    thread.join().unwrap();
    let (stop, _stopped) = watch::channel(false);
    lock(&proxy.state).running = Some(Running {
        port: 1,
        routes: Arc::default(),
        stop,
        thread: None,
        exited,
    });
    assert!(lock(&proxy.state).running.as_ref().unwrap().has_exited());

    let url = proxy
        .base_url("https://gateway.example", &["m".to_owned()])
        .unwrap();

    assert!(!url.starts_with("http://127.0.0.1:1/"), "{url}");
    assert_ne!(proxy.port(), Some(1));
    assert!(proxy.port().is_some());
    assert!(!lock(&proxy.state).running.as_ref().unwrap().has_exited());
    proxy.close();
}

#[test]
fn a_server_that_is_running_is_kept() {
    let proxy = ImageProxy::new();
    let first = proxy
        .base_url("https://gateway.example", &["m".to_owned()])
        .unwrap();
    let port = proxy.port();
    let second = proxy
        .base_url("https://gateway.example", &["m".to_owned()])
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(proxy.port(), port);
    proxy.close();
}
