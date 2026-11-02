//! A minimal client of the open Model Context Protocol: connect to one server and ask for its
//! `tools/list`.
//!
//! The Node backend used `@modelcontextprotocol/sdk` for this (`mcp-tools.ts`). The SDK is a client
//! for an open, vendor-neutral standard: it does NOT route through Claude's API, account or policy,
//! so speaking the protocol ourselves stays inside the principle of independence from official
//! support (CLAUDE.md). The part of the protocol the screens use is small, so it is written out
//! here instead of being linked in:
//!
//! * `initialize` (with the newest protocol version the SDK 1.29 offered; the server may answer
//!   with an older one it supports), the `notifications/initialized` notification, `tools/list`;
//! * the three transports the SDK had: **stdio** (a child process, one JSON message per line),
//!   **streamable HTTP** (each message a POST; the answer is JSON or an event stream) and the
//!   legacy **SSE** (a GET event stream that names an endpoint to POST to).
//!
//! What it deliberately does not do: sign in. A request carries the headers of the config and
//! nothing else, so an OAuth-protected server answers 401 and the caller says so (see
//! `getMcpServerToolsHandler`). Server-initiated requests are answered with "method not found",
//! except `ping`; a caller may install a [`ServerRequestHandler`] for one method (stdio only).

use super::text::{SseParser, Utf8Decoder};
use crate::cli::{CliChild, CliStdin, CliStdout, Env, LiveChildren, SpawnSpec};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Newest legacy initialized revision this client supports; not a universal latest revision.
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
/// `SUPPORTED_PROTOCOL_VERSIONS` of SDK 1.29.
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 5] = [
    LATEST_PROTOCOL_VERSION,
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];

/// A connection or protocol failure, worded like the SDK's errors. `code` is the HTTP status of a
/// refused request (what `isMcpAuthError` looks at), or the JSON-RPC error code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct McpError {
    pub message: String,
    pub code: Option<i64>,
}

impl McpError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
        }
    }

    pub fn with_code(message: impl Into<String>, code: i64) -> Self {
        Self {
            message: message.into(),
            code: Some(code),
        }
    }

    /// `MCP error -32000: Connection closed`
    fn connection_closed() -> Self {
        Self::with_code("MCP error -32000: Connection closed", -32000)
    }
}

/// One way of exchanging JSON-RPC messages with a server.
/// Answers a request the SERVER made while one of ours is in flight. `None` leaves it to the
/// default `ping`/method-not-found reply. Attached only where an approval channel exists.
#[async_trait]
pub trait ServerRequestHandler: Send + Sync {
    async fn handle(&self, request: Value) -> Option<Value>;
}

#[async_trait]
pub trait McpTransport: Send {
    /// Spawn the process / open the stream.
    async fn start(&mut self) -> Result<(), McpError>;
    /// Send a request and return the response MESSAGE that answers it (its `id` equals the
    /// request's), whether it holds a `result` or an `error`.
    async fn request(&mut self, message: Value) -> Result<Value, McpError>;
    /// Send a notification (no answer).
    async fn notify(&mut self, message: Value) -> Result<(), McpError>;
    /// The version both sides agreed on, for transports that name it in a header.
    fn set_protocol_version(&mut self, _version: &str) {}
    /// Answer server-initiated requests through this handler. HTTP/SSE carry no inbound requests.
    fn set_server_request_handler(&mut self, _handler: Arc<dyn ServerRequestHandler>) {}
    fn catalogue_changed(&self) -> bool {
        false
    }
    /// Release everything: end the process, drop the connection. Best effort, never fails.
    async fn close(&mut self);
}

/// A client over one transport.
pub struct McpClient {
    transport: Box<dyn McpTransport>,
    next_id: u64,
    pub initialize_response: Option<Value>,
    pub protocol_version: Option<String>,
}

impl McpClient {
    pub fn new(transport: Box<dyn McpTransport>) -> Self {
        Self {
            transport,
            next_id: 0,
            initialize_response: None,
            protocol_version: None,
        }
    }

    /// `client.connect(transport)`: start the transport and run the initialize handshake.
    pub async fn connect(&mut self) -> Result<(), McpError> {
        self.transport.start().await?;
        let response = self
            .raw_call(
                "initialize",
                Some(json!({
                    "protocolVersion":LATEST_PROTOCOL_VERSION,"capabilities":{},
                    "clientInfo":{"name":"ai-bridge","version":"1.0.0"}
                })),
            )
            .await?;
        self.initialize_response = Some(response.clone());
        let result = result_of(response)?;
        let version = result.get("protocolVersion").and_then(Value::as_str);
        let Some(version) = version else {
            return Err(McpError::new(format!(
                "Server sent invalid initialize result: {result}"
            )));
        };
        if !SUPPORTED_PROTOCOL_VERSIONS.contains(&version) {
            return Err(McpError::new(format!(
                "Server's protocol version is not supported: {version}"
            )));
        }
        self.protocol_version = Some(version.into());
        self.transport.set_protocol_version(version);
        self.transport
            .notify(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await
    }

    /// `client.listTools()`: the `tools` of the first page, as the server sent them.
    pub async fn list_tools(&mut self) -> Result<Vec<Value>, McpError> {
        let result = self.call_without_params("tools/list").await?;
        match result.get("tools") {
            Some(Value::Array(tools)) => Ok(tools.clone()),
            _ => Err(McpError::new(format!(
                "Invalid tools/list result: {result}"
            ))),
        }
    }

    pub async fn close(&mut self) {
        self.transport.close().await;
    }

    /// Install the handler that answers server-initiated requests (stdio only).
    pub fn set_server_request_handler(&mut self, handler: Arc<dyn ServerRequestHandler>) {
        self.transport.set_server_request_handler(handler);
    }

    pub fn request_generation(&self) -> u64 {
        self.next_id
    }
    pub fn catalogue_changed(&self) -> bool {
        self.transport.catalogue_changed()
    }
    pub async fn list_tools_page(&mut self, cursor: Option<&str>) -> Result<Value, McpError> {
        self.raw_call("tools/list", cursor.map(|c| json!({"cursor":c})))
            .await
    }
    pub async fn call_tool(&mut self, name: &str, arguments: &Value) -> Result<Value, McpError> {
        self.raw_call(
            "tools/call",
            Some(json!({"name":name,"arguments":arguments})),
        )
        .await
    }
    pub async fn list_resources_page(&mut self, cursor: Option<&str>) -> Result<Value, McpError> {
        self.raw_call("resources/list", cursor.map(|c| json!({"cursor":c})))
            .await
    }
    pub async fn read_resource(&mut self, uri: &str) -> Result<Value, McpError> {
        self.raw_call("resources/read", Some(json!({"uri":uri})))
            .await
    }
    pub async fn list_prompts_page(&mut self, cursor: Option<&str>) -> Result<Value, McpError> {
        self.raw_call("prompts/list", cursor.map(|c| json!({"cursor":c})))
            .await
    }
    pub async fn get_prompt(&mut self, name: &str, arguments: &Value) -> Result<Value, McpError> {
        self.raw_call(
            "prompts/get",
            Some(json!({"name":name,"arguments":arguments})),
        )
        .await
    }
    /// Called only after the request future has been dropped, avoiding a mutable-borrow deadlock.
    pub async fn cancel_request(&mut self) {
        if self.next_id > 0 {
            let _ = tokio::time::timeout(
                Duration::from_secs(1),
                self.transport.notify(json!({
                    "jsonrpc":"2.0","method":"notifications/cancelled",
                    "params":{"requestId":self.next_id-1,"reason":"Client cancelled"}
                })),
            )
            .await;
        }
    }
    async fn raw_call(&mut self, method: &str, params: Option<Value>) -> Result<Value, McpError> {
        let id = self.next_id;
        self.next_id += 1;
        let mut request = json!({"jsonrpc":"2.0","id":id,"method":method});
        if let Some(params) = params {
            request["params"] = params;
        }
        let response = self.transport.request(request).await?;
        if response["jsonrpc"] != "2.0"
            || response["id"] != id
            || !response.is_object()
            || response.get("result").is_some() == response.get("error").is_some()
        {
            return Err(McpError::new(
                "Invalid JSON-RPC response; complete matching capture unavailable",
            ));
        }
        if response.to_string().len() > MAX_NATIVE_RESPONSE {
            return Err(McpError::new(
                "MCP response limit exceeded; incomplete capture",
            ));
        }
        Ok(response)
    }
    async fn call_without_params(&mut self, method: &str) -> Result<Value, McpError> {
        result_of(self.raw_call(method, None).await?)
    }
}

/// The `result` of a response, or the server's error as the SDK words it.
fn result_of(response: Value) -> Result<Value, McpError> {
    if let Some(error) = response.get("error") {
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
        let message = error.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(McpError::with_code(
            format!("MCP error {code}: {message}"),
            code,
        ));
    }
    Ok(response.get("result").cloned().unwrap_or(Value::Null))
}

/// Does this JSON-RPC message answer the request `id`?
fn answers(message: &Value, id: &Value) -> bool {
    message.get("id") == Some(id) && message.get("method").is_none()
}

/// What to send back to a request the SERVER made: `ping` is answered, the rest is refused.
fn reply_to_server_request(message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    message.get("method")?;
    Some(
        if message.get("method").and_then(Value::as_str) == Some("ping") {
            json!({ "jsonrpc": "2.0", "id": id, "result": {} })
        } else {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } })
        },
    )
}

pub const MAX_NATIVE_RESPONSE: usize = 16 * 1024 * 1024;

fn native_http_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("native MCP HTTP client")
}

// --- stdio ------------------------------------------------------------------------------------------

/// A server that is a child process: JSON-RPC messages, one per line, on its stdin and stdout.
///
/// Started like every other child of the app ([`CliChild`]): in a job object / process group, so
/// ending it ends whatever it started, and tracked, so exiting the app ends it.
pub struct StdioTransport {
    command: String,
    args: Vec<String>,
    /// The complete environment of the server (nothing is inherited).
    env: Env,
    cwd: Option<PathBuf>,
    live: LiveChildren,
    child: Option<CliChild>,
    stdin: Option<CliStdin>,
    stdout: Option<CliStdout>,
    native: bool,
    max_total_bytes: usize,
    catalogue_changed: bool,
    server_requests: Option<Arc<dyn ServerRequestHandler>>,
}

impl StdioTransport {
    pub fn new(
        command: String,
        args: Vec<String>,
        env: Env,
        cwd: Option<PathBuf>,
        live: &LiveChildren,
    ) -> Self {
        Self {
            command,
            args,
            env,
            cwd,
            live: live.clone(),
            child: None,
            stdin: None,
            stdout: None,
            native: false,
            max_total_bytes: 4 * MAX_NATIVE_RESPONSE,
            catalogue_changed: false,
            server_requests: None,
        }
    }

    pub fn native(mut self) -> Self {
        self.native = true;
        self
    }
    /// For the app's own server, whose responses are large by nature: each one stays bounded by
    /// `MAX_NATIVE_RESPONSE`, what a connection delivers altogether does not.
    pub fn without_total_limit(mut self) -> Self {
        self.max_total_bytes = usize::MAX;
        self
    }
    async fn write(&self, message: &Value) -> Result<(), McpError> {
        let stdin = self
            .stdin
            .as_ref()
            .ok_or_else(McpError::connection_closed)?;
        stdin
            .write_json(message)
            .await
            .map_err(|_| McpError::connection_closed())
    }
}

#[async_trait]
impl McpTransport for StdioTransport {
    async fn start(&mut self) -> Result<(), McpError> {
        let mut spec = SpawnSpec::new(self.command.clone(), self.args.clone())
            .env(self.env.clone())
            .tracked_by(&self.live);
        if self.native {
            spec.private_diagnostics = true;
            spec.stdout_limits = Some(crate::cli::StdoutLimits {
                max_line_bytes: MAX_NATIVE_RESPONSE,
                max_total_bytes: self.max_total_bytes,
            });
        }
        if let Some(cwd) = &self.cwd {
            spec = spec.cwd(cwd.clone());
        }
        let mut child = CliChild::spawn(spec).map_err(|error| {
            if error.is_not_found() {
                McpError::new(format!("spawn {} ENOENT", self.command))
            } else {
                McpError::new(error.to_string())
            }
        })?;
        self.stdin = child.stdin();
        self.stdout = child.take_stdout();
        self.child = Some(child);
        Ok(())
    }

    async fn request(&mut self, message: Value) -> Result<Value, McpError> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        self.write(&message).await?;
        loop {
            let stdout = self
                .stdout
                .as_mut()
                .ok_or_else(McpError::connection_closed)?;
            let Some(incoming) = stdout.next().await else {
                return Err(McpError::connection_closed());
            };
            if incoming["method"] == "notifications/tools/list_changed" {
                self.catalogue_changed = true;
            }
            if self.native && incoming.get("__nativeProtocolError").is_some() {
                return Err(McpError::new("Malformed MCP stdout; incomplete capture"));
            }
            if answers(&incoming, &id) {
                return Ok(incoming);
            }
            if incoming.get("id").is_some() && incoming.get("method").is_some() {
                let handler = self.server_requests.clone();
                if let Some(handler) = handler {
                    if let Some(reply) = handler.handle(incoming.clone()).await {
                        self.write(&reply).await?;
                        continue;
                    }
                }
            }
            if let Some(reply) = reply_to_server_request(&incoming) {
                self.write(&reply).await?;
            }
        }
    }

    async fn notify(&mut self, message: Value) -> Result<(), McpError> {
        self.write(&message).await
    }

    fn catalogue_changed(&self) -> bool {
        self.catalogue_changed
    }
    fn set_server_request_handler(&mut self, handler: Arc<dyn ServerRequestHandler>) {
        self.server_requests = Some(handler);
    }
    async fn close(&mut self) {
        let Some(child) = self.child.take() else {
            return;
        };
        self.stdout.take();
        // What the SDK does: end its input, give it two seconds, ask it to stop, give it two more,
        // then end it for good.
        if let Some(stdin) = self.stdin.take() {
            stdin.close().await;
        }
        if tokio::time::timeout(Duration::from_secs(2), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        child.kill_tree();
        if tokio::time::timeout(Duration::from_secs(2), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        child.kill_tree_force();
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    }
}

// --- HTTP -------------------------------------------------------------------------------------------

fn header_map(headers: &[(String, String)]) -> Result<reqwest::header::HeaderMap, McpError> {
    let mut map = reqwest::header::HeaderMap::new();
    for (name, value) in headers {
        let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| McpError::new(format!("Invalid header name: {name}")))?;
        let value = reqwest::header::HeaderValue::from_str(value)
            .map_err(|_| McpError::new(format!("Invalid header value for {name}")))?;
        map.insert(name, value);
    }
    Ok(map)
}

fn network_error(error: &reqwest::Error) -> McpError {
    // The deepest message of the chain: "tcp connect error: ... refused" says more than
    // "error sending request".
    let mut message = error.to_string();
    let mut current: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(error);
    while let Some(link) = current {
        message = link.to_string();
        current = link.source();
    }
    McpError::new(message)
}

/// A server on the streamable HTTP transport: every message is a POST to one URL. The answer to a
/// request is a JSON body or an event stream that carries it.
pub struct StreamableHttpTransport {
    url: url::Url,
    headers: Vec<(String, String)>,
    session_id: Option<String>,
    protocol_version: Option<String>,
    native: bool,
    catalogue_changed: bool,
    client: Option<reqwest::Client>,
}

impl StreamableHttpTransport {
    pub fn new(url: url::Url, headers: Vec<(String, String)>) -> Self {
        Self {
            url,
            headers,
            session_id: None,
            protocol_version: None,
            native: false,
            catalogue_changed: false,
            client: None,
        }
    }
    pub fn native(mut self) -> Self {
        self.native = true;
        self.client = Some(native_http_client());
        self
    }

    async fn post(&mut self, message: &Value) -> Result<reqwest::Response, McpError> {
        let mut headers = header_map(&self.headers)?;
        let fixed = [
            ("content-type", "application/json".to_owned()),
            ("accept", "application/json, text/event-stream".to_owned()),
        ];
        for (name, value) in fixed {
            headers.insert(
                reqwest::header::HeaderName::from_static(name),
                reqwest::header::HeaderValue::from_str(&value).expect("a fixed header value"),
            );
        }
        if let Some(session) = &self.session_id {
            if let Ok(value) = reqwest::header::HeaderValue::from_str(session) {
                headers.insert(
                    reqwest::header::HeaderName::from_static("mcp-session-id"),
                    value,
                );
            }
        }
        if let Some(version) = &self.protocol_version {
            if let Ok(value) = reqwest::header::HeaderValue::from_str(version) {
                headers.insert(
                    reqwest::header::HeaderName::from_static("mcp-protocol-version"),
                    value,
                );
            }
        }
        let body = serde_json::to_vec(message).map_err(|error| McpError::new(error.to_string()))?;
        let response = self
            .client
            .as_ref()
            .unwrap_or_else(|| super::http::client())
            .post(self.url.clone())
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(|error| network_error(&error))?;
        if let Some(session) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
        {
            self.session_id = Some(session.to_owned());
        }
        if !response.status().is_success() {
            let status = response.status().as_u16();
            if self.native {
                return Err(McpError::with_code(
                    format!("MCP HTTP status {status}"),
                    i64::from(status),
                ));
            }
            let text = response.text().await.unwrap_or_default();
            return Err(McpError::with_code(
                format!("Streamable HTTP error: Error POSTing to endpoint: {text}"),
                i64::from(status),
            ));
        }
        Ok(response)
    }
}

#[async_trait]
impl McpTransport for StreamableHttpTransport {
    async fn start(&mut self) -> Result<(), McpError> {
        Ok(())
    }

    async fn request(&mut self, message: Value) -> Result<Value, McpError> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let mut response = self.post(&message).await?;
        if response.status().as_u16() == 202 {
            return Err(McpError::new(
                "Streamable HTTP error: the server accepted a request without answering it",
            ));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        if content_type.contains("text/event-stream") {
            let mut decoder = Utf8Decoder::new();
            let mut parser = SseParser::new();
            let mut total = 0usize;
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| network_error(&error))?
            {
                total = total.saturating_add(chunk.len());
                if self.native && total > MAX_NATIVE_RESPONSE {
                    return Err(McpError::new(
                        "MCP response limit exceeded; incomplete capture",
                    ));
                }
                for event in parser.feed(&decoder.push(&chunk)) {
                    if event.event != "message" {
                        continue;
                    }
                    let Ok(incoming) = serde_json::from_str::<Value>(&event.data) else {
                        continue;
                    };
                    if incoming["method"] == "notifications/tools/list_changed" {
                        self.catalogue_changed = true;
                    }
                    if answers(&incoming, &id) {
                        return Ok(incoming);
                    }
                    if let Some(reply) = reply_to_server_request(&incoming) {
                        self.post(&reply).await?;
                    }
                }
            }
            return Err(McpError::connection_closed());
        }
        if content_type.contains("application/json") {
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| network_error(&error))?
            {
                if self.native && bytes.len().saturating_add(chunk.len()) > MAX_NATIVE_RESPONSE {
                    return Err(McpError::new(
                        "MCP response limit exceeded; incomplete capture",
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }
            let body: Value = serde_json::from_slice(&bytes)
                .map_err(|error| McpError::new(format!("Invalid JSON from the server: {error}")))?;
            let messages = match body {
                Value::Array(messages) => messages,
                single => vec![single],
            };
            let mut matching = None;
            for incoming in messages {
                if incoming["method"] == "notifications/tools/list_changed" {
                    self.catalogue_changed = true;
                }
                if answers(&incoming, &id) {
                    if matching.is_some() && self.native {
                        return Err(McpError::new("Duplicate matching MCP response"));
                    }
                    matching = Some(incoming);
                } else if let Some(reply) = reply_to_server_request(&incoming) {
                    self.post(&reply).await?;
                }
            }
            return matching.ok_or_else(McpError::connection_closed);
        }
        Err(McpError::with_code(
            format!("Streamable HTTP error: Unexpected content type: {content_type}"),
            -1,
        ))
    }

    async fn notify(&mut self, message: Value) -> Result<(), McpError> {
        let response = self.post(&message).await?;
        // 202 Accepted carries no body; anything else is not read either.
        drop(response);
        Ok(())
    }

    fn set_protocol_version(&mut self, version: &str) {
        self.protocol_version = Some(version.to_owned());
    }

    fn catalogue_changed(&self) -> bool {
        self.catalogue_changed
    }
    async fn close(&mut self) {
        if self.native {
            if let Some(session) = self.session_id.take() {
                if let Ok(mut headers) = header_map(&self.headers) {
                    if let Ok(value) = reqwest::header::HeaderValue::from_str(&session) {
                        headers.insert("mcp-session-id", value);
                    }
                    if let Some(version) = &self.protocol_version {
                        if let Ok(value) = reqwest::header::HeaderValue::from_str(version) {
                            headers.insert("mcp-protocol-version", value);
                        }
                    }
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        self.client
                            .as_ref()
                            .unwrap()
                            .delete(self.url.clone())
                            .headers(headers)
                            .send(),
                    )
                    .await;
                }
            }
        }
    }
}

/// A server on the legacy SSE transport: a GET event stream that first names the endpoint to POST
/// to, and then carries the answers.
pub struct SseTransport {
    url: url::Url,
    headers: Vec<(String, String)>,
    protocol_version: Option<String>,
    stream: Option<reqwest::Response>,
    endpoint: Option<url::Url>,
    decoder: Utf8Decoder,
    parser: SseParser,
    /// Events that arrived with the one that was being waited for.
    pending: std::collections::VecDeque<(String, String)>,
    native: bool,
    catalogue_changed: bool,
    received: usize,
    client: Option<reqwest::Client>,
    stream_client: Option<reqwest::Client>,
}

impl SseTransport {
    pub fn new(url: url::Url, headers: Vec<(String, String)>) -> Self {
        Self {
            url,
            headers,
            protocol_version: None,
            stream: None,
            endpoint: None,
            decoder: Utf8Decoder::new(),
            parser: SseParser::new(),
            pending: Default::default(),
            native: false,
            catalogue_changed: false,
            received: 0,
            client: None,
            stream_client: None,
        }
    }

    pub fn native(mut self) -> Self {
        self.native = true;
        self.client = Some(native_http_client());
        self.stream_client = Some(
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(15))
                .build()
                .expect("native persistent SSE HTTP client"),
        );
        self
    }

    /// The next event of the stream.
    async fn next_event(&mut self) -> Result<(String, String), McpError> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(event);
            }
            let stream = self
                .stream
                .as_mut()
                .ok_or_else(McpError::connection_closed)?;
            let Some(chunk) = stream
                .chunk()
                .await
                .map_err(|error| network_error(&error))?
            else {
                return Err(McpError::connection_closed());
            };
            self.received = self.received.saturating_add(chunk.len());
            if self.native && self.received > MAX_NATIVE_RESPONSE {
                return Err(McpError::new(
                    "MCP response limit exceeded; incomplete capture",
                ));
            }
            let text = self.decoder.push(&chunk);
            for event in self.parser.feed(&text) {
                self.pending.push_back((event.event, event.data));
            }
        }
    }

    async fn post(&mut self, message: &Value) -> Result<(), McpError> {
        let endpoint = self
            .endpoint
            .clone()
            .ok_or_else(|| McpError::new("Not connected"))?;
        let mut headers = header_map(&self.headers)?;
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static("application/json"),
        );
        if let Some(version) = &self.protocol_version {
            if let Ok(value) = reqwest::header::HeaderValue::from_str(version) {
                headers.insert(
                    reqwest::header::HeaderName::from_static("mcp-protocol-version"),
                    value,
                );
            }
        }
        let body = serde_json::to_vec(message).map_err(|error| McpError::new(error.to_string()))?;
        let response = self
            .client
            .as_ref()
            .unwrap_or_else(|| super::http::client())
            .post(endpoint)
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(|error| network_error(&error))?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            if self.native {
                return Err(McpError::with_code(
                    format!("MCP HTTP status {status}"),
                    i64::from(status),
                ));
            }
            let text = response.text().await.unwrap_or_default();
            return Err(McpError::new(format!(
                "Error POSTing to endpoint (HTTP {status}): {text}"
            )));
        }
        Ok(())
    }
}

#[async_trait]
impl McpTransport for SseTransport {
    async fn start(&mut self) -> Result<(), McpError> {
        let mut headers = header_map(&self.headers)?;
        headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("text/event-stream"),
        );
        let response = self
            .stream_client
            .as_ref()
            .unwrap_or_else(|| super::http::client())
            .get(self.url.clone())
            .headers(headers)
            .send()
            .await
            .map_err(|error| network_error(&error))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(McpError::with_code(
                format!("SSE error: Non-200 status code ({status})"),
                i64::from(status),
            ));
        }
        self.stream = Some(response);
        loop {
            let (event, data) = self.next_event().await?;
            if event != "endpoint" {
                continue;
            }
            let endpoint = self
                .url
                .join(data.trim())
                .map_err(|_| McpError::new(format!("Invalid endpoint: {data}")))?;
            if endpoint.origin() != self.url.origin() {
                return Err(McpError::new(format!(
                    "Endpoint origin does not match connection origin: {}",
                    endpoint.origin().ascii_serialization()
                )));
            }
            self.endpoint = Some(endpoint);
            return Ok(());
        }
    }

    async fn request(&mut self, message: Value) -> Result<Value, McpError> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        self.post(&message).await?;
        loop {
            let (event, data) = self.next_event().await?;
            if event != "message" {
                continue;
            }
            let Ok(incoming) = serde_json::from_str::<Value>(&data) else {
                continue;
            };
            if incoming["method"] == "notifications/tools/list_changed" {
                self.catalogue_changed = true;
            }
            if answers(&incoming, &id) {
                return Ok(incoming);
            }
            if let Some(reply) = reply_to_server_request(&incoming) {
                self.post(&reply).await?;
            }
        }
    }

    async fn notify(&mut self, message: Value) -> Result<(), McpError> {
        self.post(&message).await
    }

    fn set_protocol_version(&mut self, version: &str) {
        self.protocol_version = Some(version.to_owned());
    }

    fn catalogue_changed(&self) -> bool {
        self.catalogue_changed
    }
    async fn close(&mut self) {
        self.stream = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::http::testing::{serve, Answer};
    use std::sync::Arc;

    fn url_of(base: &str, path: &str) -> url::Url {
        url::Url::parse(&format!("{base}{path}")).unwrap()
    }

    /// An MCP server over streamable HTTP that answers each request as JSON (or as an event stream
    /// when `streamed`), and issues a session id.
    fn http_server(streamed: bool) -> crate::mcp::http::testing::TestServer {
        serve(Arc::new(move |request| {
            let message: Value = serde_json::from_str(&request.body).unwrap_or(Value::Null);
            let id = message.get("id").cloned();
            let method = message.get("method").and_then(Value::as_str).unwrap_or("");
            let result = match method {
                "initialize" => {
                    json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "t", "version": "1" } })
                }
                "tools/list" => {
                    json!({ "tools": [{ "name": "echo", "annotations": { "readOnlyHint": true } }, { "name": "rm" }] })
                }
                _ => {
                    return Answer {
                        status: 202,
                        reason: "Accepted",
                        headers: vec![],
                        body: String::new(),
                        delay_ms: 0,
                    }
                }
            };
            let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
            let mut answer = if streamed {
                Answer::event_stream(&format!("event: message\ndata: {reply}\n\n"))
            } else {
                Answer::json(200, "OK", &reply)
            };
            if method == "initialize" {
                answer
                    .headers
                    .push(("Mcp-Session-Id".into(), "sess-7".into()));
            }
            answer
        }))
    }

    async fn list(mut client: McpClient) -> Result<Vec<Value>, McpError> {
        client.connect().await?;
        let tools = client.list_tools().await;
        client.close().await;
        tools
    }

    #[tokio::test]
    async fn streamable_http_answers_in_json_and_keeps_the_session() {
        let server = http_server(false);
        let transport = StreamableHttpTransport::new(
            url_of(&server.base, "/mcp"),
            vec![("X-Api-Key".into(), "k1".into())],
        );
        let tools = list(McpClient::new(Box::new(transport))).await.unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["name"], "echo");

        let seen = server.requests();
        assert_eq!(seen.len(), 3, "initialize, initialized, tools/list");
        assert_eq!(seen[0].header("x-api-key"), Some("k1"));
        assert_eq!(seen[0].header("content-type"), Some("application/json"));
        assert_eq!(
            seen[0].header("accept"),
            Some("application/json, text/event-stream")
        );
        assert!(seen[0].header("mcp-session-id").is_none());
        let initialize: Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(
            initialize["params"]["protocolVersion"],
            LATEST_PROTOCOL_VERSION
        );
        assert_eq!(initialize["params"]["clientInfo"]["name"], "ai-bridge");
        // The session and the negotiated version ride on everything after the handshake.
        for later in &seen[1..] {
            assert_eq!(later.header("mcp-session-id"), Some("sess-7"));
        }
        assert_eq!(seen[2].header("mcp-protocol-version"), Some("2025-06-18"));
        assert!(seen[1].body.contains("notifications/initialized"));
        let list: Value = serde_json::from_str(&seen[2].body).unwrap();
        assert_eq!(list["method"], "tools/list");
        assert!(list.get("params").is_none());
    }

    #[tokio::test]
    async fn streamable_http_answers_in_an_event_stream() {
        let server = http_server(true);
        let transport = StreamableHttpTransport::new(url_of(&server.base, "/mcp"), vec![]);
        let tools = list(McpClient::new(Box::new(transport))).await.unwrap();
        assert_eq!(tools[1]["name"], "rm");
    }

    #[tokio::test]
    async fn a_401_carries_its_status_so_the_caller_can_name_the_auth_wall() {
        let server = serve(Arc::new(|_| {
            Answer::text(401, "Unauthorized", "Unauthorized")
        }));
        let transport = StreamableHttpTransport::new(url_of(&server.base, "/mcp"), vec![]);
        let error = list(McpClient::new(Box::new(transport))).await.unwrap_err();
        assert_eq!(error.code, Some(401));
        assert!(error.message.contains("Unauthorized"), "{error}");
        assert!(crate::mcp::tools::is_mcp_auth_error(
            error.code,
            &error.message
        ));
    }

    #[tokio::test]
    async fn a_server_that_speaks_an_unknown_protocol_version_is_refused() {
        let server = serve(Arc::new(|request| {
            let id = serde_json::from_str::<Value>(&request.body)
                .ok()
                .and_then(|m| m.get("id").cloned());
            Answer::json(200, "OK", &json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "1999-01-01" } }).to_string())
        }));
        let transport = StreamableHttpTransport::new(url_of(&server.base, "/mcp"), vec![]);
        let error = list(McpClient::new(Box::new(transport))).await.unwrap_err();
        assert_eq!(
            error.message,
            "Server's protocol version is not supported: 1999-01-01"
        );
    }

    #[tokio::test]
    async fn a_json_rpc_error_is_worded_like_the_sdk_and_carries_its_code() {
        let server = serve(Arc::new(|request| {
            let id = serde_json::from_str::<Value>(&request.body)
                .ok()
                .and_then(|m| m.get("id").cloned());
            Answer::json(200, "OK", &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": "bad params" } }).to_string())
        }));
        let transport = StreamableHttpTransport::new(url_of(&server.base, "/mcp"), vec![]);
        let error = list(McpClient::new(Box::new(transport))).await.unwrap_err();
        assert_eq!(error.message, "MCP error -32602: bad params");
        assert_eq!(error.code, Some(-32602));
    }

    #[tokio::test]
    async fn the_legacy_sse_transport_posts_to_the_endpoint_and_reads_the_answers_from_the_stream()
    {
        // The GET stream sends the endpoint event first and keeps all its answers in one body;
        // the test server closes the connection after the body, which ends the stream, so the
        // answers have to be there when the client asks. The POSTs return 202.
        let answers = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let for_server = Arc::clone(&answers);
        let server = serve(Arc::new(move |request| {
            if request.method == "GET" {
                // Pre-computed answers: ids are 0 (initialize) and 1 (tools/list).
                let init = json!({ "jsonrpc": "2.0", "id": 0, "result": { "protocolVersion": "2024-11-05" } });
                let tools = json!({ "jsonrpc": "2.0", "id": 1, "result": { "tools": [{ "name": "only" }] } });
                return Answer::event_stream(&format!(
                    "event: endpoint\ndata: /messages?session=9\n\nevent: message\ndata: {init}\n\nevent: message\ndata: {tools}\n\n"
                ));
            }
            for_server
                .lock()
                .unwrap()
                .push(format!("{} {}", request.path, request.body));
            Answer {
                status: 202,
                reason: "Accepted",
                headers: vec![],
                body: "Accepted".into(),
                delay_ms: 0,
            }
        }));
        let transport = SseTransport::new(url_of(&server.base, "/sse"), vec![]);
        let tools = list(McpClient::new(Box::new(transport))).await.unwrap();
        assert_eq!(tools, vec![json!({ "name": "only" })]);
        let posts = answers.lock().unwrap();
        assert!(
            posts
                .iter()
                .all(|post| post.starts_with("/messages?session=9 ")),
            "{posts:?}"
        );
        assert_eq!(posts.len(), 3);
    }

    #[tokio::test]
    async fn the_sse_transport_refuses_a_non_200_stream_and_a_foreign_endpoint() {
        let refused = serve(Arc::new(|_| Answer::text(401, "Unauthorized", "no")));
        let error = list(McpClient::new(Box::new(SseTransport::new(
            url_of(&refused.base, "/sse"),
            vec![],
        ))))
        .await
        .unwrap_err();
        assert_eq!(error.message, "SSE error: Non-200 status code (401)");
        assert_eq!(error.code, Some(401));

        let foreign = serve(Arc::new(|_| {
            Answer::event_stream("event: endpoint\ndata: http://elsewhere.test/post\n\n")
        }));
        let error = list(McpClient::new(Box::new(SseTransport::new(
            url_of(&foreign.base, "/sse"),
            vec![],
        ))))
        .await
        .unwrap_err();
        assert!(
            error
                .message
                .starts_with("Endpoint origin does not match connection origin"),
            "{error}"
        );
    }

    #[test]
    fn a_server_request_is_answered_ping_with_a_result_and_the_rest_as_unknown() {
        let ping = reply_to_server_request(&json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }))
            .unwrap();
        assert_eq!(ping, json!({ "jsonrpc": "2.0", "id": 5, "result": {} }));
        let sampling = reply_to_server_request(
            &json!({ "jsonrpc": "2.0", "id": "a", "method": "sampling/createMessage" }),
        )
        .unwrap();
        assert_eq!(sampling["error"]["code"], -32601);
        // A notification (no id) and a response (no method) need no reply.
        assert!(reply_to_server_request(
            &json!({ "jsonrpc": "2.0", "method": "notifications/message" })
        )
        .is_none());
        assert!(
            reply_to_server_request(&json!({ "jsonrpc": "2.0", "id": 1, "result": {} })).is_none()
        );
    }

    #[test]
    fn only_a_response_with_the_same_id_answers_a_request() {
        let id = json!(3);
        assert!(answers(&json!({ "id": 3, "result": {} }), &id));
        assert!(!answers(&json!({ "id": 4, "result": {} }), &id));
        // A request of the server that happens to reuse the number is not our answer.
        assert!(!answers(&json!({ "id": 3, "method": "ping" }), &id));
    }
}
