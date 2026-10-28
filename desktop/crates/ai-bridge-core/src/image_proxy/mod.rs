//! The `chatCompletionsImageModels` setting: for these models the Claude CLI talks to a local server
//! here instead of the gateway in `ANTHROPIC_BASE_URL`.
//!
//! Ports `backend/src/core/features/chat-completions-image-proxy.ts` and its tests; the request
//! translation is [`translate`] (`chat-completions-translate.ts`).
//!
//! Everything goes on to the gateway unchanged, except a `/v1/messages` request for a listed model
//! that carries an image: that one goes to the gateway's `/v1/chat/completions`, translated both
//! ways. It is for gateways whose `/v1/messages` fails on images while their Chat Completions
//! endpoint reads them. The transcript the CLI writes is the same either way, since only the wire to
//! the gateway changes.
//!
//! The server listens on 127.0.0.1 only, answers only a `Host` of `127.0.0.1` or `localhost` on its
//! port (no DNS rebinding from a web page), and only under a random path per gateway, so it relays
//! to the gateways a launch configured and nowhere else. It adds no credentials: the CLI's own
//! headers go on.
//!
//! # Where it runs
//!
//! The Node proxy was module state of the backend process. Here a proxy is an [`ImageProxy`] with a
//! thread and a small Tokio runtime of its own, so it works whatever runtime asks for it and outlives
//! the request that started it; [`ImageProxy::global`] is the one the chat driver uses. It starts
//! when the first launch needs it and ends with the process (or [`ImageProxy::close`], for tests).
//!
//! # Differences from the Node proxy
//!
//! * The gateway is reached directly, as `fetch` did: an HTTP proxy in the environment is not used
//!   for it (only the CLI's request to this server is kept away from the proxy, by `NO_PROXY`).
//! * The gateway's answer is not decoded (the request never offers a compression), so
//!   `content-encoding` is passed on where Node, whose `fetch` decoded, dropped it.
//! * A request body of more than 256 MiB is answered 413 as before; an upstream stream that breaks
//!   off ends the connection (Node's `pipeline` destroyed the response).

pub mod translate;

use crate::cli::model_list::{model_list_matches, valid_model_list};
use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{HeaderMap, HeaderName, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tokio::sync::{mpsc, watch};
use translate::{
    has_image, to_chat_completions_request, to_messages_error, to_messages_response,
    MessagesEventStream,
};

type ProxyBody = BoxBody<Bytes, io::Error>;

const MAX_BODY_BYTES: usize = 256 * 1024 * 1024;

/// Hop-by-hop headers, and the ones the HTTP client sets itself. `accept-encoding` goes too: the
/// answer is not decoded here, so no compression is asked for.
const DROPPED_REQUEST_HEADERS: [&str; 12] = [
    "host",
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authorization",
    "transfer-encoding",
    "te",
    "trailer",
    "upgrade",
    "content-length",
    "accept-encoding",
    "expect",
];
const DROPPED_RESPONSE_HEADERS: [&str; 4] = [
    "connection",
    "keep-alive",
    "transfer-encoding",
    "content-length",
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Where a route leads: the gateway and the models whose image requests are translated.
#[derive(Clone)]
struct Route {
    upstream: String,
    models: Value,
}

type Routes = Arc<Mutex<HashMap<String, Route>>>;

struct Running {
    port: u16,
    routes: Routes,
    stop: watch::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The server's thread has ended - on its own, because its runtime or its listener failed, or
    /// after a stop.
    exited: Arc<AtomicBool>,
}

impl Running {
    fn has_exited(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
    }
}

/// Says the server's thread is over when it is dropped, however the thread ends.
struct ExitMark(Arc<AtomicBool>);

impl Drop for ExitMark {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct State {
    running: Option<Running>,
    /// `JSON.stringify([upstream, models])` -> the route id of that gateway and model list.
    route_ids: HashMap<String, String>,
}

/// A local server that relays the CLI's requests to a gateway, translating image requests.
#[derive(Default)]
pub struct ImageProxy {
    state: Mutex<State>,
}

impl ImageProxy {
    pub fn new() -> Self {
        Self::default()
    }

    /// The proxy the chat driver uses: one for the process.
    pub fn global() -> &'static ImageProxy {
        static GLOBAL: OnceLock<ImageProxy> = OnceLock::new();
        GLOBAL.get_or_init(ImageProxy::new)
    }

    /// The local base URL that stands for this gateway and model list; same inputs, same URL
    /// (`proxyBaseUrl`). Starts the server when it is not running.
    pub fn base_url(&self, upstream: &str, models: &[String]) -> io::Result<String> {
        let mut state = lock(&self.state);
        // A server whose thread ended on its own (a runtime that could not be built, a listener
        // that failed) serves nothing: URLs for its port would be refused for ever. Start another.
        if state.running.as_ref().is_some_and(Running::has_exited) {
            if let Some(mut dead) = state.running.take() {
                if let Some(thread) = dead.thread.take() {
                    let _ = thread.join();
                }
            }
        }
        if state.running.is_none() {
            state.running = Some(start_server()?);
        }
        let key = json!([upstream, models]).to_string();
        let id = match state.route_ids.get(&key) {
            Some(id) => id.clone(),
            None => {
                let id = random_route_id();
                state.route_ids.insert(key, id.clone());
                id
            }
        };
        let running = state.running.as_ref().expect("started above");
        lock(&running.routes).insert(
            id.clone(),
            Route {
                upstream: upstream.to_owned(),
                models: json!(models),
            },
        );
        Ok(format!("http://127.0.0.1:{}/{id}", running.port))
    }

    /// Close the server and forget every route (`closeChatCompletionsImageProxy`; for tests).
    pub fn close(&self) {
        let running = {
            let mut state = lock(&self.state);
            state.route_ids.clear();
            state.running.take()
        };
        if let Some(mut running) = running {
            let _ = running.stop.send(true);
            if let Some(thread) = running.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// The port the server listens on, when it is running.
    pub fn port(&self) -> Option<u16> {
        lock(&self.state).running.as_ref().map(|r| r.port)
    }
}

impl Drop for ImageProxy {
    fn drop(&mut self) {
        self.close();
    }
}

/// `randomBytes(16).toString('hex')`
fn random_route_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => {
            !text.is_empty() && text != "0" && !text.eq_ignore_ascii_case("false")
        }
        _ => false,
    }
}

/// The environment a chat launch gets for the `chatCompletionsImageModels` setting, or `None` when
/// it does not apply: an empty list, no gateway in `ANTHROPIC_BASE_URL` (the CLI's own resolution:
/// process env under the env of the Claude settings), or Bedrock, Vertex or Foundry
/// (`chatCompletionsImageEnv`). The pairs are in the order the Node object had: the base URL, then
/// the proxy exemptions.
pub fn chat_completions_image_env(
    proxy: &ImageProxy,
    models: &Value,
    env: &Map<String, Value>,
) -> io::Result<Option<Vec<(String, String)>>> {
    let Some(list) = models.as_array().filter(|_| valid_model_list(models)) else {
        return Ok(None);
    };
    if list.is_empty() {
        return Ok(None);
    }
    if [
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
    ]
    .iter()
    .any(|name| truthy(env.get(*name)))
    {
        return Ok(None);
    }
    let configured = match env.get("ANTHROPIC_BASE_URL") {
        Some(Value::String(text)) => text.trim(),
        _ => "",
    };
    let upstream = configured.trim_end_matches('/');
    if upstream.is_empty() || upstream.eq_ignore_ascii_case("https://api.anthropic.com") {
        return Ok(None);
    }
    match url::Url::parse(upstream) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => {}
        _ => return Ok(None),
    }
    let names: Vec<String> = list
        .iter()
        .filter_map(|model| model.as_str().map(str::to_owned))
        .collect();
    let mut launch = vec![(
        "ANTHROPIC_BASE_URL".to_owned(),
        proxy.base_url(upstream, &names)?,
    )];
    // An HTTP proxy in the environment must not be asked for 127.0.0.1.
    let proxied = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"]
        .iter()
        .any(|name| truthy(env.get(*name)));
    if proxied {
        let existing = [env.get("NO_PROXY"), env.get("no_proxy")]
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|value| !value.trim().is_empty());
        let value = [
            existing.map(str::trim),
            Some("127.0.0.1"),
            Some("localhost"),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(",");
        launch.push(("NO_PROXY".to_owned(), value.clone()));
        launch.push(("no_proxy".to_owned(), value));
    }
    Ok(Some(launch))
}

// --- the server ------------------------------------------------------------------------------------

struct Shared {
    routes: Routes,
    client: reqwest::Client,
    port: u16,
}

fn start_server() -> io::Result<Running> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let routes: Routes = Arc::default();
    let (stop, stopped) = watch::channel(false);
    let thread_routes = Arc::clone(&routes);
    let exited = Arc::new(AtomicBool::new(false));
    let mark = ExitMark(Arc::clone(&exited));
    let thread = std::thread::Builder::new()
        .name("image-proxy".to_owned())
        .spawn(move || {
            let _mark = mark;
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::error!(%error, "the image proxy could not start its runtime");
                    return;
                }
            };
            runtime.block_on(serve(listener, port, thread_routes, stopped));
        })?;
    Ok(Running {
        port,
        routes,
        stop,
        thread: Some(thread),
        exited,
    })
}

async fn serve(
    listener: TcpListener,
    port: u16,
    routes: Routes,
    mut stopped: watch::Receiver<bool>,
) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!(%error, "the image proxy could not listen");
            return;
        }
    };
    // reqwest's `rustls-no-provider` leaves the choice of crypto to the process; a provider
    // installed by someone else first is fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::error!(%error, "the image proxy could not build its HTTP client");
            return;
        }
    };
    let shared = Arc::new(Shared {
        routes,
        client,
        port,
    });
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let shared = Arc::clone(&shared);
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let shared = Arc::clone(&shared);
                        async move { Ok::<_, Infallible>(handle(shared, request).await) }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
            _ = stopped.changed() => break,
        }
    }
}

fn full(bytes: impl Into<Bytes>) -> ProxyBody {
    Full::new(bytes.into())
        .map_err(|never| match never {})
        .boxed()
}

fn reply_json(status: u16, body: &Value, extra: &[(&str, String)]) -> Response<ProxyBody> {
    let mut response = Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY))
        .header("content-type", "application/json");
    for (name, value) in extra {
        response = response.header(*name, value.as_str());
    }
    response
        .body(full(body.to_string()))
        .expect("a response with valid headers")
}

fn error_body(kind: &str, message: &str) -> Value {
    json!({ "type": "error", "error": { "type": kind, "message": message } })
}

/// The request headers worth passing on, several values of one header joined with `, `.
fn forward_headers(headers: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    for name in headers.keys() {
        if DROPPED_REQUEST_HEADERS.contains(&name.as_str()) {
            continue;
        }
        let joined = headers
            .get_all(name)
            .iter()
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
            .collect::<Vec<_>>()
            .join(", ");
        if let Ok(value) = HeaderValue::from_str(&joined) {
            out.insert(name.clone(), value);
        }
    }
    out
}

fn gateway_unreachable(error: &reqwest::Error) -> Response<ProxyBody> {
    // The most specific message of the chain: the OS error under the connection failure.
    let mut detail = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        detail = cause.to_string();
        source = cause.source();
    }
    reply_json(
        502,
        &error_body(
            "api_error",
            &format!("AI Bridge could not reach the gateway: {detail}"),
        ),
        &[],
    )
}

/// A stream of the frames a channel receives.
fn frames(
    receiver: mpsc::Receiver<io::Result<Frame<Bytes>>>,
) -> impl futures_util::Stream<Item = io::Result<Frame<Bytes>>> {
    futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|item| (item, receiver))
    })
}

/// The gateway's answer, as it comes: status, headers, then the body piece by piece.
fn relay(response: reqwest::Response) -> Response<ProxyBody> {
    let status = response.status();
    let mut builder = Response::builder().status(status);
    for (name, value) in response.headers() {
        if !DROPPED_RESPONSE_HEADERS.contains(&name.as_str()) {
            builder = builder.header(name, value);
        }
    }
    let (sender, receiver) = mpsc::channel::<io::Result<Frame<Bytes>>>(8);
    tokio::spawn(async move {
        let mut response = response;
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    // The CLI went away: stop reading from the gateway.
                    if sender.send(Ok(Frame::data(chunk))).await.is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let _ = sender.send(Err(io::Error::other(error))).await;
                    break;
                }
            }
        }
    });
    builder
        .body(StreamBody::new(frames(receiver)).boxed())
        .expect("a response with the gateway's headers")
}

async fn pass_through(
    shared: &Shared,
    method: Method,
    headers: &HeaderMap,
    target: String,
    body: Bytes,
) -> Response<ProxyBody> {
    let mut request = shared
        .client
        .request(method.clone(), target)
        .headers(forward_headers(headers));
    if method != Method::GET && method != Method::HEAD {
        request = request.body(body);
    }
    match request.send().await {
        Ok(response) => relay(response),
        Err(error) => gateway_unreachable(&error),
    }
}

async fn via_chat_completions(
    shared: &Shared,
    headers: &HeaderMap,
    upstream: &str,
    body: &Map<String, Value>,
) -> Response<ProxyBody> {
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let stream = body.get("stream") == Some(&Value::Bool(true));
    tracing::info!("Image request for {model} sent to {upstream}/v1/chat/completions");
    let mut forwarded = forward_headers(headers);
    let dropped: Vec<HeaderName> = forwarded
        .keys()
        .filter(|name| name.as_str().starts_with("anthropic-") || name.as_str() == "x-api-key")
        .cloned()
        .collect();
    for name in dropped {
        forwarded.remove(name);
    }
    if !forwarded.contains_key("authorization") {
        if let Some(key) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
            if let Ok(value) = HeaderValue::from_str(&format!("Bearer {key}")) {
                forwarded.insert("authorization", value);
            }
        }
    }
    forwarded.insert("content-type", HeaderValue::from_static("application/json"));
    forwarded.insert(
        "accept",
        HeaderValue::from_static(if stream {
            "text/event-stream"
        } else {
            "application/json"
        }),
    );
    let request = Value::Object(to_chat_completions_request(body)).to_string();
    let response = match shared
        .client
        .post(format!("{upstream}/v1/chat/completions"))
        .headers(forwarded)
        .body(request)
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => return gateway_unreachable(&error),
    };
    let status = response.status();
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let text = response.text().await.unwrap_or_default();
        let extra: Vec<(&str, String)> = retry_after
            .map(|value| ("retry-after", value))
            .into_iter()
            .collect();
        return reply_json(
            status.as_u16(),
            &to_messages_error(status.as_u16(), &text),
            &extra,
        );
    }
    let is_stream = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    if !stream {
        return match read_json(response).await {
            Some(Value::Object(completion)) => reply_json(
                200,
                &Value::Object(to_messages_response(&completion, &model)),
                &[],
            ),
            _ => reply_json(
                502,
                &error_body(
                    "api_error",
                    "The gateway's answer was not a Chat Completions answer.",
                ),
                &[],
            ),
        };
    }

    let (sender, receiver) = mpsc::channel::<io::Result<Frame<Bytes>>>(8);
    tokio::spawn(stream_events(response, is_stream, model, sender));
    Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .body(StreamBody::new(frames(receiver)).boxed())
        .expect("a response with valid headers")
}

/// The body of a gateway answer as JSON, when it is one.
async fn read_json(response: reqwest::Response) -> Option<Value> {
    serde_json::from_slice(&response.bytes().await.ok()?).ok()
}

/// Turn the gateway's Chat Completions stream into a Messages stream and send it on.
async fn stream_events(
    response: reqwest::Response,
    is_stream: bool,
    model: String,
    sender: mpsc::Sender<io::Result<Frame<Bytes>>>,
) {
    let mut events = MessagesEventStream::new(&model);
    let send = |text: String| {
        let sender = sender.clone();
        async move {
            text.is_empty()
                || sender
                    .send(Ok(Frame::data(Bytes::from(text))))
                    .await
                    .is_ok()
        }
    };
    if !is_stream {
        // A server that ignored stream:true: its one answer becomes one chunk.
        let completion = read_json(response).await.unwrap_or(Value::Null);
        let choice = completion
            .get("choices")
            .and_then(|choices| choices.get(0))
            .cloned()
            .unwrap_or(Value::Null);
        let mut chunk = completion.as_object().cloned().unwrap_or_default();
        chunk.insert(
            "choices".into(),
            json!([{ "delta": choice.get("message"), "finish_reason": choice.get("finish_reason") }]),
        );
        let pushed = events.push(&chunk);
        if send(pushed).await {
            send(events.end()).await;
        }
        return;
    }
    let mut response = response;
    let mut pending: Vec<u8> = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                pending.extend_from_slice(&chunk);
                let mut out = String::new();
                while let Some(newline) = pending.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = pending.drain(..=newline).collect();
                    let line = String::from_utf8_lossy(&line[..line.len() - 1]);
                    out.push_str(&events.line(line.trim_end_matches('\r')));
                }
                if !send(out).await {
                    return; // the CLI went away
                }
            }
            Ok(None) => {
                let last = String::from_utf8_lossy(&pending).into_owned();
                let mut out = events.line(&last);
                out.push_str(&events.end());
                send(out).await;
                return;
            }
            Err(error) => {
                let broke = json!({
                    "type": "error",
                    "error": { "type": "api_error", "message": format!("The gateway stream broke off: {error}") }
                });
                send(format!("event: error\ndata: {broke}\n\n")).await;
                return;
            }
        }
    }
}

async fn handle(shared: Arc<Shared>, request: Request<Incoming>) -> Response<ProxyBody> {
    let port = shared.port;
    let host = request
        .headers()
        .get("host")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return reply_json(403, &error_body("permission_error", "Forbidden"), &[]);
    }
    let path = request.uri().path().to_owned();
    let query = request
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let mut segments = path.split('/').skip(1);
    let id = segments.next().unwrap_or("").to_owned();
    let rest: Vec<&str> = segments.collect();
    let route = lock(&shared.routes).get(&id).cloned();
    let Some(route) = route else {
        return reply_json(404, &error_body("not_found_error", "Not found"), &[]);
    };
    let method = request.method().clone();
    let headers = request.headers().clone();
    let body = match Limited::new(request.into_body(), MAX_BODY_BYTES)
        .collect()
        .await
    {
        Ok(collected) => collected.to_bytes(),
        Err(error)
            if error
                .downcast_ref::<http_body_util::LengthLimitError>()
                .is_some() =>
        {
            return reply_json(
                413,
                &error_body("request_too_large", "Request too large"),
                &[],
            );
        }
        Err(error) => {
            tracing::error!(%error, "Image proxy request failed");
            return reply_json(
                500,
                &error_body("api_error", "AI Bridge image proxy failed"),
                &[],
            );
        }
    };
    let rest_path = format!("/{}", rest.join("/"));
    if method == Method::POST && (rest_path == "/v1/messages" || rest_path == "/v1/messages/") {
        if let Ok(Value::Object(json)) = serde_json::from_slice::<Value>(&body) {
            let model = json.get("model").and_then(Value::as_str);
            if let Some(model) = model {
                if has_image(&json) && model_list_matches(&route.models, &[model]) {
                    return via_chat_completions(&shared, &headers, &route.upstream, &json).await;
                }
            }
        }
    }
    let target = format!("{}{rest_path}{query}", route.upstream);
    pass_through(&shared, method, &headers, target, body).await
}

#[cfg(test)]
mod tests;
