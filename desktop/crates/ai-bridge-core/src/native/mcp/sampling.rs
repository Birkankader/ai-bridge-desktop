//! Server-initiated `sampling/createMessage`, stdio only: one exact approval, one configured
//! provider request, an app-owned `mcp_sampling` record and no replay.
use super::super::config::Profile;
use super::super::{provider, store, NativeRuntime, Pending, Run};
use super::config::{Config, Server};
use super::{digest, lock};
use crate::mcp::client::ServerRequestHandler;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc, Mutex},
    time::Duration,
};

pub const MAX_MESSAGES: usize = 100;
pub const MAX_REQUEST_BYTES: usize = 256 * 1024;
pub const MAX_TOKENS: u64 = 4096;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
pub const DEADLINE: Duration = Duration::from_secs(60);
const REFUSED: i64 = -32000;
const INVALID_PARAMS: i64 = -32602;

/// Everything a connection needs to ask the running turn for one sampling approval.
pub struct Context {
    pub runtime: Arc<NativeRuntime>,
    pub run: Arc<Run>,
    pub journal: Arc<Mutex<store::Journal>>,
    pub profile: Arc<Profile>,
}
impl Context {
    pub fn handler(&self, server: &Server) -> Arc<dyn ServerRequestHandler> {
        Arc::new(Handler {
            runtime: Arc::clone(&self.runtime),
            run: Arc::clone(&self.run),
            journal: Arc::clone(&self.journal),
            profile: Arc::clone(&self.profile),
            server: server.clone(),
        })
    }
}
struct Handler {
    runtime: Arc<NativeRuntime>,
    run: Arc<Run>,
    journal: Arc<Mutex<store::Journal>>,
    profile: Arc<Profile>,
    server: Server,
}
/// Clears the approval slot even when the enclosing MCP call future is dropped by a timeout.
struct ClearPending<'a> {
    run: &'a Run,
    request: &'a str,
}
impl Drop for ClearPending<'_> {
    fn drop(&mut self) {
        let mut pending = lock(&self.run.pending);
        if pending.as_ref().is_some_and(|p| p.request == self.request) {
            pending.take();
        }
    }
}
/// Records an interrupted sampling exchange when the tool-call future is dropped mid-flight.
struct RecordOnDrop<'a> {
    handler: &'a Handler,
    request: &'a Value,
    done: bool,
}
impl Drop for RecordOnDrop<'_> {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.handler.record(
                self.request,
                "cancelled",
                "",
                &Value::Null,
                None,
                Some("The sampling request was cancelled before it completed."),
            );
        }
    }
}
#[derive(Debug)]
struct Failure {
    code: i64,
    message: String,
}
impl Failure {
    fn refused(message: impl Into<String>) -> Self {
        Self {
            code: REFUSED,
            message: message.into(),
        }
    }
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: INVALID_PARAMS,
            message: message.into(),
        }
    }
}
#[derive(Debug)]
struct Request {
    /// Provider messages: the system prompt (when present) followed by the server's messages.
    messages: Vec<Value>,
    /// The server's messages and system prompt, as approved.
    original_messages: Value,
    system: Option<String>,
    max_tokens: u64,
}
fn parse(request: &Value) -> Result<Request, Failure> {
    if request.to_string().len() > MAX_REQUEST_BYTES {
        return Err(Failure::invalid(
            "The sampling request exceeded the 256 KiB limit.",
        ));
    }
    let params = request
        .get("params")
        .and_then(Value::as_object)
        .ok_or_else(|| Failure::invalid("The sampling request has no params object."))?;
    match params.get("includeContext") {
        None | Some(Value::Null) => {}
        Some(value) if value == "none" => {}
        Some(_) => {
            return Err(Failure::invalid(
                "Only includeContext \"none\" is supported; this client never exports other conversations.",
            ))
        }
    }
    let messages = params
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| Failure::invalid("The sampling request has no messages array."))?;
    if messages.is_empty() || messages.len() > MAX_MESSAGES {
        return Err(Failure::invalid(
            "The sampling request must carry between 1 and 100 messages.",
        ));
    }
    let mut converted = Vec::with_capacity(messages.len() + 1);
    let system = params
        .get("systemPrompt")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty());
    if let Some(text) = system {
        converted.push(json!({"role":"system","content":text}));
    }
    for message in messages {
        let role = message["role"].as_str();
        if !matches!(role, Some("user" | "assistant")) {
            return Err(Failure::invalid(
                "Sampling messages must use the user or assistant role.",
            ));
        }
        let content = &message["content"];
        if content["type"] != "text" {
            return Err(Failure::invalid(
                "Only text sampling content is supported; images, audio and tool content are refused.",
            ));
        }
        let text = content["text"]
            .as_str()
            .ok_or_else(|| Failure::invalid("A sampling text block has no text."))?;
        converted.push(json!({"role":role,"content":text}));
    }
    let max_tokens = params
        .get("maxTokens")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .ok_or_else(|| Failure::invalid("The sampling request has no positive maxTokens."))?
        .min(MAX_TOKENS);
    Ok(Request {
        messages: converted,
        original_messages: json!(messages),
        system: system.map(str::to_owned),
        max_tokens,
    })
}
fn endpoint(server: &Server) -> (&'static str, Value, Option<String>) {
    match &server.config {
        Config::Stdio {
            command, args, cwd, ..
        } => (
            "stdio",
            json!(format!("{} {}", command, json!(args))),
            Some(cwd.clone()),
        ),
        Config::Http { url, .. } => ("http", json!(url), None),
        Config::Sse { url, .. } => ("sse", json!(url), None),
    }
}
impl Handler {
    fn emit(&self, event: Value) -> Result<(), String> {
        self.runtime.emit(&self.journal, &self.run.id, event, None)
    }
    fn record(
        &self,
        request: &Value,
        outcome: &str,
        provider_request_id: &str,
        usage: &Value,
        text: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), String> {
        let mut event = json!({
            "type":"mcp_sampling",
            "serverId":self.server.id,
            "serverName":self.server.name,
            "configRevision":self.server.revision,
            "serverRequest":request,
            "outcome":outcome,
            "providerRequestId":provider_request_id,
            "usage":usage,
        });
        if let Some(text) = text {
            event["responseSha256"] = json!(digest(text.as_bytes()));
            event["responseBytes"] = json!(text.len());
        }
        if let Some(error) = error {
            event["error"] = json!(error);
        }
        self.emit(event)
    }
    async fn run_sampling(&self, request: &Value) -> Result<String, Failure> {
        let parsed = match parse(request) {
            Ok(parsed) => parsed,
            Err(failure) => {
                let _ = self.record(
                    request,
                    "refused",
                    "",
                    &Value::Null,
                    None,
                    Some(&failure.message),
                );
                return Err(failure);
            }
        };
        let mut guard = RecordOnDrop {
            handler: self,
            request,
            done: false,
        };
        if self.run.child.is_some() {
            let message = "Sampling is unavailable in delegated child runs.";
            let _ = self.record(request, "refused", "", &Value::Null, None, Some(message));
            guard.done = true;
            return Err(Failure::refused(message));
        }
        if self.run.plan_mode() || self.run.cancel.load(Ordering::SeqCst) {
            let message = "Sampling is unavailable in plan mode or after cancellation.";
            let _ = self.record(request, "refused", "", &Value::Null, None, Some(message));
            guard.done = true;
            return Err(Failure::refused(message));
        }
        let (transport, endpoint, cwd) = endpoint(&self.server);
        let approval = uuid::Uuid::new_v4().to_string();
        let preview = json!({
            "tool":"mcp_sampling",
            "proposalId":approval,
            "sessionId":lock(&self.journal).session_id,
            "runId":self.run.id,
            "serverId":self.server.id,
            "serverName":self.server.name,
            "serverRequestId":request.get("id").cloned().unwrap_or(Value::Null),
            "configRevision":self.server.revision,
            "transport":transport,
            "endpointOrCommand":endpoint,
            "cwd":cwd,
            "provider":{"protocol":self.profile.public["protocol"],"endpoint":self.profile.public["endpoint"],"model":self.profile.public["model"]},
            "messages":parsed.original_messages,
            "systemPrompt":parsed.system,
            "includeContext":"none",
            "maxTokens":parsed.max_tokens,
            "warning":"The server receives the generated text. This request bills the configured provider.",
        });
        let (tx, rx) = tokio::sync::oneshot::channel();
        *lock(&self.run.pending) = Some(Pending {
            request: approval.clone(),
            call: approval.clone(),
            sender: tx,
            command: None,
            secret: false,
            saved: None,
        });
        let clear = ClearPending {
            run: &self.run,
            request: &approval,
        };
        if let Err(error) = self.emit(json!({
            "type":"permission_requested",
            "requestId":approval,
            "toolCallId":approval,
            "name":"mcp_sampling",
            "arguments":{"serverId":self.server.id,"requestId":request.get("id").cloned().unwrap_or(Value::Null),"maxTokens":parsed.max_tokens},
            "preview":preview,
        })) {
            guard.done = true;
            return Err(Failure::refused(error));
        }
        let decision = tokio::select! {
            _ = provider::cancelled(&self.run.cancel) => None,
            decision = rx => decision.ok(),
        };
        drop(clear);
        let approved = decision.is_some_and(|decision| decision.approved);
        self.emit(json!({
            "type":"permission_resolved",
            "requestId":approval,
            "toolCallId":approval,
            "approved":approved,
            "cancelled":self.run.cancel.load(Ordering::SeqCst),
        }))
        .map_err(Failure::refused)?;
        if !approved {
            let cancelled = self.run.cancel.load(Ordering::SeqCst);
            let message = if cancelled {
                "The sampling request was cancelled."
            } else {
                "The user declined this sampling request."
            };
            let _ = self.record(
                request,
                if cancelled { "cancelled" } else { "denied" },
                "",
                &Value::Null,
                None,
                Some(message),
            );
            guard.done = true;
            return Err(Failure::refused(message));
        }
        // The provider is asked only once the approval is on disk, like any other request this
        // turn sends.
        if !super::super::journal_saved(&self.run, &self.journal).await {
            let message = "The turn was stopped while the journal waited for the disk; the sampling request was not sent.";
            let _ = self.record(request, "cancelled", "", &Value::Null, None, Some(message));
            guard.done = true;
            return Err(Failure::refused(message));
        }
        let provider_request_id = Arc::new(Mutex::new(String::new()));
        let usage = Arc::new(Mutex::new(Value::Null));
        let seen_id = Arc::clone(&provider_request_id);
        let seen_usage = Arc::clone(&usage);
        let runtime = Arc::clone(&self.runtime);
        let journal = Arc::clone(&self.journal);
        let run = Arc::clone(&self.run);
        let stream = provider::sampling(
            &self.profile,
            parsed.messages.clone(),
            parsed.max_tokens,
            Arc::clone(&self.run.cancel),
            |mut event, raw| {
                if event["type"] == "provider_request" {
                    if let Some(id) = event["requestId"].as_str() {
                        *lock(&seen_id) = id.to_owned();
                    }
                }
                if event["type"] == "usage" {
                    *lock(&seen_usage) = event["usage"].clone();
                }
                if event["type"] == "provider_request" {
                    event["samplingServerId"] = json!(self.server.id);
                }
                runtime.emit(&journal, &run.id, event, raw)
            },
        );
        let result = tokio::time::timeout(DEADLINE, stream).await;
        let request_id = lock(&provider_request_id).clone();
        let usage = lock(&usage).clone();
        let text = match result {
            Err(_) => {
                let message = "The sampling provider call timed out.";
                let _ = self.record(request, "failed", &request_id, &usage, None, Some(message));
                guard.done = true;
                return Err(Failure::refused(message));
            }
            Ok(Err(error)) => {
                let _ = self.record(request, "failed", &request_id, &usage, None, Some(&error));
                guard.done = true;
                return Err(Failure::refused(format!(
                    "The sampling provider call failed: {error}"
                )));
            }
            Ok(Ok(response)) => match response["content"].as_str() {
                Some(text) => text.to_owned(),
                None => {
                    let message = "The provider returned no sampling text.";
                    let _ =
                        self.record(request, "failed", &request_id, &usage, None, Some(message));
                    guard.done = true;
                    return Err(Failure::refused(message));
                }
            },
        };
        if text.is_empty() || text.len() > MAX_RESPONSE_BYTES {
            let message = "The provider sampling text was empty or exceeded 64 KiB.";
            let _ = self.record(request, "failed", &request_id, &usage, None, Some(message));
            guard.done = true;
            return Err(Failure::refused(message));
        }
        let recorded = self
            .record(request, "completed", &request_id, &usage, Some(&text), None)
            .map_err(Failure::refused);
        guard.done = true;
        recorded?;
        // The server is given the text only once the record of it is on disk. Stopped before that,
        // the server gets an error and a second record says the text was not delivered.
        if !super::super::journal_saved(&self.run, &self.journal).await {
            let message = "The turn was stopped while the journal waited for the disk; the sampling text was not delivered to the server.";
            let _ = self.record(
                request,
                "cancelled",
                &request_id,
                &usage,
                None,
                Some(message),
            );
            return Err(Failure::refused(message));
        }
        Ok(text)
    }
}
#[async_trait]
impl ServerRequestHandler for Handler {
    async fn handle(&self, request: Value) -> Option<Value> {
        if request.get("method").and_then(Value::as_str) != Some("sampling/createMessage") {
            return None;
        }
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        Some(match self.run_sampling(&request).await {
            Ok(text) => json!({
                "jsonrpc":"2.0",
                "id":id,
                "result":{"role":"assistant","content":{"type":"text","text":text},"model":self.profile.public["model"]},
            }),
            Err(failure) => json!({
                "jsonrpc":"2.0",
                "id":id,
                "error":{"code":failure.code,"message":failure.message},
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn message(content: Value) -> Value {
        json!({"role":"user","content":content})
    }
    fn request(messages: Value, include: Option<&str>, max_tokens: Value) -> Value {
        let mut params = json!({"messages":messages,"maxTokens":max_tokens});
        if let Some(include) = include {
            params["includeContext"] = json!(include);
        }
        json!({"jsonrpc":"2.0","id":1,"method":"sampling/createMessage","params":params})
    }
    #[test]
    fn parses_text_and_clamps_excessive_tokens() {
        let parsed = parse(&request(
            json!([message(json!({"type":"text","text":"Hi"}))]),
            None,
            json!(99999),
        ))
        .unwrap();
        assert_eq!(parsed.max_tokens, MAX_TOKENS);
        assert_eq!(parsed.messages, vec![json!({"role":"user","content":"Hi"})]);
        assert_eq!(
            parsed.original_messages,
            json!([{"role":"user","content":{"type":"text","text":"Hi"}}])
        );
        let parsed = parse(&request(
            json!([message(json!({"type":"text","text":"Hi"}))]),
            Some("none"),
            json!(100),
        ))
        .unwrap();
        assert_eq!(parsed.max_tokens, 100);
    }
    #[test]
    fn refuses_context_export_nontext_roles_and_bounds_without_a_provider_call() {
        let text = json!([message(json!({"type":"text","text":"Hi"}))]);
        assert_eq!(
            parse(&request(text.clone(), Some("thisServer"), json!(100)))
                .unwrap_err()
                .code,
            INVALID_PARAMS
        );
        assert_eq!(
            parse(&request(
                json!([message(
                    json!({"type":"image","data":"AA==","mimeType":"image/png"})
                )]),
                None,
                json!(100)
            ))
            .unwrap_err()
            .code,
            INVALID_PARAMS
        );
        assert_eq!(
            parse(&request(
                json!([{"role":"system","content":{"type":"text","text":"Hi"}}]),
                None,
                json!(100)
            ))
            .unwrap_err()
            .code,
            INVALID_PARAMS
        );
        let many = (0..=MAX_MESSAGES)
            .map(|_| message(json!({"type":"text","text":"Hi"})))
            .collect::<Vec<_>>();
        assert_eq!(
            parse(&request(json!(many), None, json!(100)))
                .unwrap_err()
                .code,
            INVALID_PARAMS
        );
        assert_eq!(
            parse(&request(text, None, json!(0))).unwrap_err().code,
            INVALID_PARAMS
        );
        let huge = json!([message(
            json!({"type":"text","text":"x".repeat(MAX_REQUEST_BYTES)})
        )]);
        assert_eq!(
            parse(&request(huge, None, json!(100))).unwrap_err().code,
            INVALID_PARAMS
        );
    }
}
