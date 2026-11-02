//! Bounded streaming connector for the two documented provider protocols. Model IDs never select
//! protocols, and every provider frame is kept complete and unedited under `provider.raw`.
//!
//! The protocol seam is deliberately small: one request body, one auth step and one frame's meaning.
//! Retries, size/time limits, cancellation, durable ordering and app-owned events are shared, so the
//! OpenAI and Anthropic paths cannot drift apart.
use super::config::Profile;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_RESPONSE: usize = 32 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 8 * 1024;
const MAX_ATTEMPTS: usize = 4;
const RETRY_CAP: Duration = Duration::from_secs(60);
/// A refusal of this very request: it would be refused however long it waited. Every other status is
/// waited out, a used-up credit or a blocked gateway included, because a user may leave a turn running
/// for days.
const REFUSED: [u16; 7] = [400, 401, 404, 405, 413, 415, 422];
fn retryable(status: u16) -> bool {
    // A redirect is never followed, so it would answer the same however long the turn waited.
    !(300..400).contains(&status) && !REFUSED.contains(&status)
}
/// The Messages API requires a bound on the answer; a chat request without one uses this.
const ANTHROPIC_DEFAULT_MAX_TOKENS: u64 = 8192;
const LATER_SYSTEM: &str = "Notice from the AI Bridge harness, not written by the user:";
/// Gateways that refused a request with cache markers and took the same request without them. Lost
/// with the process, so a gateway that learns the field is tried again at the next start.
static REFUSES_CACHE_MARKERS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
const CONTEXT_OVERFLOW: &str =
    "Provider rejected the request because it exceeds the model context window.";
const OVERFLOW_MARKERS: [&str; 8] = [
    "context_length",
    "context length",
    "maximum context",
    "context window",
    "too many tokens",
    "prompt is too long",
    "input is too long",
    "token limit",
];
fn mentions_overflow(text: &str) -> bool {
    let text = text.to_lowercase();
    OVERFLOW_MARKERS.iter().any(|marker| text.contains(marker))
}
/// Whether asking again can help: the provider could not be reached, asked to be retried, broke off,
/// reported an error of its own or sent a malformed reply, which the next reply need not be. A refusal
/// (a revoked key, a missing model, a bad request) is not an outage, because the same request would be
/// refused however long it waited.
pub fn outage(error: &str) -> bool {
    match error.strip_prefix("Provider returned HTTP ") {
        Some(rest) => rest
            .trim_end_matches('.')
            .parse::<u16>()
            .is_ok_and(retryable),
        None => {
            error.starts_with("Provider ")
                && !context_overflow(error)
                && !error.contains("for this purpose")
                && !error.contains("allows none")
        }
    }
}
/// The wait a provider asked for, when it asked for more than a request's own retries cover.
pub fn retry_after(error: &str) -> Option<u64> {
    error
        .strip_prefix("Provider asked to retry after ")?
        .split(' ')
        .next()?
        .parse()
        .ok()
}
/// True only when the provider itself refused the request as too large for its context window.
pub fn context_overflow(error: &str) -> bool {
    error.starts_with(CONTEXT_OVERFLOW)
}
pub fn carries_image(messages: &[Value]) -> bool {
    messages.iter().any(|message| {
        message["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "image_url"))
    })
}
/// Images stay in a chat's history, so a gateway that refuses them refuses every later request too.
/// The refusal names the one switch that lets the chat continue; other failures stay as they are.
pub fn with_image_hint(error: String, carries_image: bool) -> String {
    let refused = ["400", "413", "415", "422"]
        .iter()
        .any(|status| error == format!("Provider returned HTTP {status}."));
    if carries_image && refused {
        format!("{error} This conversation has an image; if this model or gateway refuses images, turn off \"The model accepts images\" in the AI Bridge provider settings.")
    } else {
        error
    }
}
pub async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
fn explicit_retry_seconds(headers: Option<&reqwest::header::HeaderMap>, body: &str) -> Option<u64> {
    let header = headers
        .and_then(|headers| headers.get("retry-after"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    header.or_else(|| {
        let lower = body.to_lowercase();
        let at = lower.find("retry after")? + "retry after".len();
        lower[at..]
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u64>()
            .ok()
    })
}
/// `Retry-After` wins, then a "retry after N seconds" body, then jittered exponential backoff.
/// Waits are capped at 60 seconds so a turn stays under user control.
fn retry_delay(
    headers: Option<&reqwest::header::HeaderMap>,
    body: &str,
    attempt: usize,
) -> Duration {
    let explicit = explicit_retry_seconds(headers, body);
    let seconds = explicit.unwrap_or_else(|| 1u64 << (attempt.saturating_sub(1)).min(6));
    let jitter = if explicit.is_some() {
        0
    } else {
        u64::from(uuid::Uuid::new_v4().as_bytes()[0]) % 500
    };
    (Duration::from_secs(seconds) + Duration::from_millis(jitter)).min(RETRY_CAP)
}
async fn retry_wait(delay: Duration, cancel: &AtomicBool) -> Result<(), String> {
    tokio::select! {
        _ = tokio::time::sleep(delay) => Ok(()),
        _ = cancelled(cancel) => Err("Cancelled".into()),
    }
}

/// The exact context subset of the HTTP body; byte accounting uses this serializer too.
pub fn context(messages: &[Value], tools: &[Value]) -> Value {
    let mut value = json!({"messages":messages});
    if !tools.is_empty() {
        value["tools"] = json!(tools);
    }
    value
}
pub fn context_bytes(messages: &[Value], tools: &[Value]) -> usize {
    context(messages, tools).to_string().len()
}

#[derive(Clone, Copy, PartialEq)]
enum Wire {
    OpenAi,
    Anthropic,
}
fn wire(profile: &Profile) -> Result<Wire, String> {
    match profile.public["protocol"].as_str() {
        Some("openai_chat_completions") => Ok(Wire::OpenAi),
        Some("anthropic_messages") => Ok(Wire::Anthropic),
        _ => Err("Unknown native provider protocol.".into()),
    }
}

/// One provider frame's meaning, translated from either protocol into the same shape.
#[derive(Default)]
struct Frame {
    text: Option<String>,
    tool_use: Vec<ToolDelta>,
    /// The delta carried `tool_calls` at all, whatever its value: after the completion boundary
    /// even `null` or `[]` is a second answer.
    tool_calls_present: bool,
    /// That value is neither null nor an empty array, including a value this app cannot read: a
    /// request that allows no tools refuses it instead of guessing.
    tool_calls_set: bool,
    /// A tool-call part without an index; the request must fail rather than pick one.
    tool_call_without_index: bool,
    /// A tool call the app does not execute (`function_call`); summary requests refuse it.
    unsupported_tool_call: bool,
    usage: Option<Value>,
    finish: Option<String>,
    /// A `finish_reason` this protocol does not accept, including a value that is not a string.
    finish_rejected: bool,
    error: bool,
}
struct ToolDelta {
    index: u64,
    id: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
}

fn openai_frame(raw: &Value) -> Frame {
    let mut frame = Frame::default();
    if raw.get("error").is_some() {
        frame.error = true;
    }
    if let Some(usage) = raw.get("usage").filter(|usage| !usage.is_null()) {
        frame.usage = Some(usage.clone());
    }
    let Some(choice) = raw["choices"].as_array().and_then(|choices| {
        choices
            .iter()
            .find(|c| c["index"].as_u64().unwrap_or(0) == 0)
    }) else {
        return frame;
    };
    let delta = &choice["delta"];
    if let Some(tool_calls) = delta.get("tool_calls") {
        frame.tool_calls_present = true;
        frame.tool_calls_set =
            !tool_calls.is_null() && !tool_calls.as_array().is_some_and(Vec::is_empty);
        for part in tool_calls.as_array().into_iter().flatten() {
            let Some(index) = part["index"].as_u64() else {
                frame.tool_call_without_index = true;
                continue;
            };
            frame.tool_use.push(ToolDelta {
                index,
                id: part["id"].as_str().map(str::to_owned),
                name: part["function"]["name"].as_str().map(str::to_owned),
                arguments: part["function"]["arguments"].as_str().map(str::to_owned),
            });
        }
    }
    if delta
        .get("function_call")
        .is_some_and(|value| !value.is_null())
    {
        frame.unsupported_tool_call = true;
    }
    if let Some(text) = delta["content"].as_str() {
        frame.text = Some(text.to_owned());
    }
    if !choice["finish_reason"].is_null() {
        match choice["finish_reason"]
            .as_str()
            .filter(|reason| ["stop", "tool_calls", "length"].contains(reason))
        {
            Some(reason) => frame.finish = Some(reason.to_owned()),
            // `refusal` is a Messages API stop reason only: this protocol never produces one.
            None => frame.finish_rejected = true,
        }
    }
    frame
}

/// The Messages API requires alternating roles and one `system` field, so the OpenAI-shaped
/// projection is translated here rather than by changing the shared context builder. Only the system
/// messages before the conversation go to that field: it comes before every message, so one added
/// later would change the prefix of the whole history. A later one stays where it happened, as text.
fn anthropic_messages(messages: &[Value]) -> (Option<String>, Vec<Value>) {
    let mut system: Vec<String> = Vec::new();
    let mut leading = true;
    let mut out: Vec<Value> = Vec::new();
    let mut push = |role: &str, blocks: Vec<Value>| {
        if blocks.is_empty() {
            return;
        }
        if out.last().is_some_and(|last| last["role"] == json!(role)) {
            if let Some(content) = out.last_mut().unwrap()["content"].as_array_mut() {
                content.extend(blocks);
                return;
            }
        }
        out.push(json!({"role":role,"content":blocks}));
    };
    for message in messages {
        let role = message["role"].as_str().unwrap_or("");
        leading = leading && role == "system";
        match role {
            "system" if leading => {
                if let Some(text) = message["content"].as_str() {
                    system.push(text.to_owned());
                }
            }
            "system" => {
                if let Some(text) = message["content"].as_str() {
                    push(
                        "user",
                        vec![json!({"type":"text","text":format!("{LATER_SYSTEM}\n{text}")})],
                    );
                }
            }
            "tool" => {
                let text = message["content"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| message["content"].to_string());
                push(
                    "user",
                    vec![
                        json!({"type":"tool_result","tool_use_id":message["tool_call_id"].as_str().unwrap_or(""),"content":text}),
                    ],
                );
            }
            "assistant" => {
                let mut blocks = Vec::new();
                if let Some(text) = message["content"].as_str().filter(|text| !text.is_empty()) {
                    blocks.push(json!({"type":"text","text":text}));
                }
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    let input = call["function"]["arguments"]
                        .as_str()
                        .and_then(|args| serde_json::from_str::<Value>(args).ok())
                        .filter(Value::is_object)
                        .unwrap_or_else(|| json!({}));
                    blocks.push(json!({"type":"tool_use","id":call["id"],"name":call["function"]["name"],"input":input}));
                }
                push("assistant", blocks);
            }
            _ => {
                let mut blocks = Vec::new();
                match &message["content"] {
                    Value::String(text) if !text.is_empty() => {
                        blocks.push(json!({"type":"text","text":text}));
                    }
                    Value::Array(parts) => {
                        for part in parts {
                            match part["type"].as_str() {
                                Some("text") => {
                                    blocks.push(json!({"type":"text","text":part["text"]}))
                                }
                                Some("image_url") => {
                                    if let Some((mime, data)) = part["image_url"]["url"]
                                        .as_str()
                                        .and_then(|url| url.strip_prefix("data:"))
                                        .and_then(|rest| rest.split_once(";base64,"))
                                    {
                                        blocks.push(json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                push("user", blocks);
            }
        }
    }
    ((!system.is_empty()).then(|| system.join("\n\n")), out)
}

fn anthropic_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter_map(|tool| {
            let function = &tool["function"];
            let name = function["name"].as_str()?;
            Some(json!({
                "name":name,
                "description":function["description"].as_str().unwrap_or(""),
                "input_schema":input_schema(function["parameters"].clone()),
            }))
        })
        .collect()
}
fn input_schema(value: Value) -> Value {
    if value.is_object() {
        value
    } else {
        json!({"type":"object","properties":{}})
    }
}

/// `input_tokens` is only what the cache did not cover. `prompt_tokens` is the size of the prompt, as
/// on the other protocol, because the context budget and compaction read it as that.
fn anthropic_usage(usage: &Value) -> Value {
    let mut normalized = usage.clone();
    if let Some(input) = usage.get("input_tokens").and_then(Value::as_u64) {
        let cached = ["cache_creation_input_tokens", "cache_read_input_tokens"]
            .iter()
            .filter_map(|key| usage.get(*key).and_then(Value::as_u64))
            .sum::<u64>();
        normalized["prompt_tokens"] = json!(input + cached);
    }
    if let Some(output) = usage.get("output_tokens").filter(|value| value.is_number()) {
        normalized["completion_tokens"] = output.clone();
    }
    normalized
}

fn anthropic_frame(raw: &Value) -> Frame {
    let mut frame = Frame::default();
    match raw["type"].as_str() {
        Some("error") => frame.error = true,
        Some("message_start") => {
            let usage = &raw["message"]["usage"];
            if usage.is_object() {
                frame.usage = Some(anthropic_usage(usage));
            }
        }
        Some("content_block_start") => {
            let index = raw["index"].as_u64().unwrap_or(0);
            match raw["content_block"]["type"].as_str() {
                Some("text") => {
                    if let Some(text) = raw["content_block"]["text"].as_str() {
                        frame.text = Some(text.to_owned());
                    }
                }
                Some("tool_use") => frame.tool_use.push(ToolDelta {
                    index,
                    id: raw["content_block"]["id"].as_str().map(str::to_owned),
                    name: raw["content_block"]["name"].as_str().map(str::to_owned),
                    arguments: raw["content_block"]["input"]
                        .as_object()
                        .filter(|input| !input.is_empty())
                        .map(|input| Value::Object(input.clone()).to_string()),
                }),
                _ => {}
            }
        }
        Some("content_block_delta") => {
            let index = raw["index"].as_u64().unwrap_or(0);
            match raw["delta"]["type"].as_str() {
                Some("text_delta") => {
                    if let Some(text) = raw["delta"]["text"].as_str() {
                        frame.text = Some(text.to_owned());
                    }
                }
                Some("input_json_delta") => frame.tool_use.push(ToolDelta {
                    index,
                    id: None,
                    name: None,
                    arguments: raw["delta"]["partial_json"].as_str().map(str::to_owned),
                }),
                _ => {}
            }
        }
        Some("message_delta") => {
            if let Some(usage) = raw["usage"].as_object().filter(|usage| !usage.is_empty()) {
                frame.usage = Some(anthropic_usage(&Value::Object(usage.clone())));
            }
            frame.finish = match raw["delta"]["stop_reason"].as_str() {
                Some("tool_use") => Some("tool_calls".into()),
                Some("max_tokens") => Some("length".into()),
                Some("end_turn" | "stop_sequence") => Some("stop".into()),
                Some("refusal") => Some("refusal".into()),
                _ => None,
            };
        }
        // `message_stop` closes the stream; the completion boundary is the stop reason in
        // `message_delta`, so this frame adds none.
        _ => {}
    }
    frame
}

fn frame(wire: Wire, raw: &Value) -> Frame {
    match wire {
        Wire::OpenAi => openai_frame(raw),
        Wire::Anthropic => anthropic_frame(raw),
    }
}

/// How much of a prompt the provider served from its cache, under the name its protocol reports it:
/// the Messages API, OpenAI, or DeepSeek's own field. `None` when it says nothing about a cache.
pub fn cached_prompt_tokens(usage: &Value) -> Option<u64> {
    usage["cache_read_input_tokens"]
        .as_u64()
        .or_else(|| usage["prompt_tokens_details"]["cached_tokens"].as_u64())
        .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
}

/// The Messages API caches only up to a marker. The tools and the system prompt each get one, so a
/// change to the system prompt keeps the tools, and the end of the conversation gets the one that
/// moves forward with every request. Each request reads what the one before it wrote.
fn mark_cache(body: &mut Value) {
    let marker = json!({"type":"ephemeral"});
    if let Some(tool) = body["tools"].as_array_mut().and_then(|t| t.last_mut()) {
        tool["cache_control"] = marker.clone();
    }
    if let Some(text) = body["system"].as_str() {
        body["system"] = json!([{"type":"text","text":text,"cache_control":marker}]);
    }
    let last = body["messages"]
        .as_array_mut()
        .and_then(|messages| messages.last_mut())
        .and_then(|message| message["content"].as_array_mut())
        .and_then(|blocks| {
            // An empty text block cannot carry a marker.
            blocks
                .iter_mut()
                .rfind(|block| block["type"] != "text" || block["text"] != "")
        });
    if let Some(block) = last {
        block["cache_control"] = marker;
    }
}

fn body(
    wire: Wire,
    profile: &Profile,
    messages: &[Value],
    tools: &[Value],
    max_tokens: Option<u64>,
    cache_markers: bool,
) -> Value {
    let mut body = context(messages, tools);
    body["model"] = profile.public["model"].clone();
    body["stream"] = json!(true);
    match wire {
        Wire::OpenAi => {
            body["stream_options"] = json!({"include_usage":true});
            if let Some(max_tokens) = max_tokens {
                body["max_tokens"] = json!(max_tokens);
            }
        }
        Wire::Anthropic => {
            body.as_object_mut().unwrap().remove("tools");
            let (system, messages) = anthropic_messages(messages);
            body["messages"] = json!(messages);
            if let Some(system) = system {
                body["system"] = json!(system);
            }
            if !tools.is_empty() {
                body["tools"] = json!(anthropic_tools(tools));
            }
            body["max_tokens"] = json!(max_tokens.unwrap_or(ANTHROPIC_DEFAULT_MAX_TOKENS));
            if cache_markers {
                mark_cache(&mut body);
            }
        }
    }
    body
}

pub async fn stream(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    stream_for(profile, messages, tools, cancel, "chat", emit).await
}

pub async fn stream_for(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    purpose: &str,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    stream_with(profile, messages, tools, cancel, purpose, None, emit).await
}

/// One sampling request: no tools, the approved `max_tokens`, no chat rendering and one attempt.
pub async fn sampling(
    profile: &Profile,
    messages: Vec<Value>,
    max_tokens: u64,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    stream_with(
        profile,
        messages,
        vec![],
        cancel,
        "sampling",
        Some(max_tokens),
        emit,
    )
    .await
}

async fn stream_with(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    purpose: &str,
    max_tokens: Option<u64>,
    mut emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let wire = wire(profile)?;
    // One sampling approval authorizes exactly one provider request; chat keeps bounded retries.
    let max_attempts = if purpose == "sampling" {
        1
    } else {
        MAX_ATTEMPTS
    };
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        // A model may think for minutes between two bytes, and nothing limits a whole reply: a request
        // cut off at a fixed time would be sent again for ever and never finish.
        .read_timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| "Could not initialize provider transport.")?;
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled before provider dispatch".into());
    }
    let request_identity = uuid::Uuid::new_v4().to_string();
    emit(
        json!({"type":"provider_request","requestId":request_identity,"purpose":purpose,"protocol":profile.public["protocol"],"model":profile.public["model"],"messageCount":messages.len(),"contextJsonBytes":context_bytes(&messages,&tools),"toolsetId":super::mcp::hash(&json!({"definitions":tools,"mcp":[]}))}),
        None,
    )?;
    let endpoint = profile.public["endpoint"].as_str().unwrap_or("");
    // A summary or a sampling request is sent once, so a marker on it only pays for the write.
    let mut cache_markers = wire == Wire::Anthropic
        && purpose == "chat"
        && !super::lock(&REFUSES_CACHE_MARKERS).contains(endpoint);
    let mut markers_dropped = false;
    let mut request_body =
        body(wire, profile, &messages, &tools, max_tokens, cache_markers).to_string();
    let mut response = None;
    for attempt in 1..=max_attempts {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        let request = client
            .post(profile.public["endpoint"].as_str().unwrap())
            .header("Content-Type", "application/json");
        let request = match wire {
            Wire::OpenAi => request.bearer_auth(&profile.api_key),
            Wire::Anthropic => request
                .header("x-api-key", &profile.api_key)
                .header("anthropic-version", "2023-06-01"),
        };
        let request = request.body(request_body.clone()).send();
        let candidate = tokio::select! {biased; _ = cancelled(&cancel)=>return Err("Cancelled".into()),result=request=>result};
        match candidate {
            Ok(candidate) if candidate.status().is_success() => {
                if markers_dropped {
                    super::lock(&REFUSES_CACHE_MARKERS).insert(endpoint.to_owned());
                }
                response = Some(candidate);
                break;
            }
            Ok(candidate) => {
                let status = candidate.status().as_u16();
                let headers = candidate.headers().clone();
                let mut error_body = Vec::new();
                let mut candidate = candidate;
                while error_body.len() < MAX_ERROR_BODY {
                    let chunk = tokio::select! {
                        _ = cancelled(&cancel) => return Err("Cancelled".into()),
                        chunk = candidate.chunk() => match chunk {
                            Ok(Some(chunk)) => chunk,
                            _ => break,
                        },
                    };
                    let take = chunk.len().min(MAX_ERROR_BODY - error_body.len());
                    error_body.extend_from_slice(&chunk[..take]);
                }
                let text = String::from_utf8_lossy(&error_body).into_owned();
                if mentions_overflow(&text) {
                    let detail = text.chars().take(1024).collect::<String>();
                    return Err(format!("{CONTEXT_OVERFLOW} {detail}"));
                }
                // A gateway may implement the Messages API without `cache_control` and say so in
                // words of its own. A refusal costs nothing, so the same request goes once without
                // the markers, and the chat keeps working with no cache instead of failing.
                if status == 400 && cache_markers {
                    cache_markers = false;
                    markers_dropped = true;
                    request_body =
                        body(wire, profile, &messages, &tools, max_tokens, false).to_string();
                    continue;
                }
                if retryable(status) {
                    if let Some(seconds) = explicit_retry_seconds(Some(&headers), &text) {
                        if seconds > 60 {
                            return Err(format!(
                                "Provider asked to retry after {seconds} seconds; wait before sending another message."
                            ));
                        }
                    }
                }
                if !retryable(status) || attempt == max_attempts {
                    return Err(format!("Provider returned HTTP {status}."));
                }
                let delay = retry_delay(Some(&headers), &text, attempt);
                emit(
                    json!({"type":"provider_retry","requestId":request_identity,"purpose":purpose,"attempt":attempt,"delaySeconds":(delay.as_millis() as u64).div_ceil(1000),"status":status,"reason":"http"}),
                    None,
                )?;
                retry_wait(delay, &cancel).await?;
            }
            Err(_) => {
                if attempt == max_attempts {
                    return Err("Provider connection failed (URL and credentials redacted).".into());
                }
                let delay = retry_delay(None, "", attempt);
                emit(
                    json!({"type":"provider_retry","requestId":request_identity,"purpose":purpose,"attempt":attempt,"delaySeconds":(delay.as_millis() as u64).div_ceil(1000),"status":Value::Null,"reason":"connection"}),
                    None,
                )?;
                retry_wait(delay, &cancel).await?;
            }
        }
    }
    let mut response = response.ok_or("Provider did not return a response.")?;
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let protocol = profile.public["protocol"].as_str().unwrap_or("");
    let mut buffer = Vec::new();
    let mut total = 0;
    let mut text = String::new();
    let mut calls: BTreeMap<u64, (String, String, String)> = BTreeMap::new();
    let mut done = false;
    let mut finished = false;
    let mut truncated = false;
    let mut finish_reason = String::new();
    // Provider usage arrives in more than one frame on the Messages API; the merged view is what
    // every usage event carries, and each original frame stays complete under `provider.raw`.
    let mut usage_total: Option<Value> = None;
    while !done {
        let chunk = tokio::select! {_ = cancelled(&cancel)=>return Err("Cancelled".into()),r=response.chunk()=>r.map_err(|_|"Provider stream was interrupted.")?};
        let Some(chunk) = chunk else {
            break;
        };
        total += chunk.len();
        if total > MAX_RESPONSE {
            return Err("Provider response exceeded the size limit.".into());
        }
        buffer.extend_from_slice(&chunk);
        loop {
            let lf = buffer.windows(2).position(|b| b == b"\n\n").map(|p| (p, 2));
            let crlf = buffer
                .windows(4)
                .position(|b| b == b"\r\n\r\n")
                .map(|p| (p, 4));
            let end = match (lf, crlf) {
                (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
                (a, None) => a,
                (None, b) => b,
            };
            let Some((end, sep)) = end else {
                break;
            };
            if end > MAX_FRAME {
                return Err("Provider frame exceeded the size limit.".into());
            }
            let frame_bytes = buffer.drain(..end + sep).collect::<Vec<_>>();
            let frame_text = std::str::from_utf8(&frame_bytes[..end])
                .map_err(|_| "Provider sent invalid UTF-8.")?;
            let data = frame_text
                .lines()
                .filter_map(|l| {
                    l.strip_prefix("data:")
                        .map(|s| s.strip_prefix(' ').unwrap_or(s))
                })
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() {
                continue;
            }
            if data == "[DONE]" {
                done = true;
                break;
            }
            let raw: Value =
                serde_json::from_str(&data).map_err(|_| "Provider sent malformed JSON.")?;
            let name = frame_text
                .lines()
                .find_map(|l| l.strip_prefix("event:"))
                .unwrap_or("message")
                .trim();
            let provider =
                json!({"protocol":protocol,"requestId":request_id,"eventName":name,"raw":raw});
            emit(
                json!({"type":"provider_frame","requestId":request_identity,"purpose":purpose}),
                Some(provider),
            )?;
            let parsed = frame(wire, &raw);
            if parsed.error {
                let detail = raw["error"].to_string();
                if mentions_overflow(&detail) {
                    let detail = detail.chars().take(1024).collect::<String>();
                    return Err(format!("{CONTEXT_OVERFLOW} {detail}"));
                }
                if ["overloaded", "rate_limit"]
                    .iter()
                    .any(|marker| detail.contains(marker))
                {
                    return Err("Provider is overloaded (details retained in raw event).".into());
                }
                return Err("Provider reported an error (details retained in raw event).".into());
            }
            if let Some(usage) = parsed.usage {
                // The Messages API reports usage in more than one frame, so its events carry the
                // merged view. OpenAI sends one usage frame and it is forwarded unedited.
                let usage = match wire {
                    Wire::Anthropic => {
                        let merged = match usage_total.take() {
                            Some(mut total) => {
                                if let (Some(total), Some(next)) =
                                    (total.as_object_mut(), usage.as_object())
                                {
                                    for (key, value) in next {
                                        total.insert(key.clone(), value.clone());
                                    }
                                }
                                total
                            }
                            None => usage,
                        };
                        // The cache fields arrive in one frame and may be repeated in another.
                        let merged = anthropic_usage(&merged);
                        usage_total = Some(merged.clone());
                        merged
                    }
                    Wire::OpenAi => usage,
                };
                emit(
                    json!({"type":"usage","usage":usage,"requestId":request_identity,"purpose":purpose}),
                    None,
                )?;
            }
            if matches!(purpose, "compaction" | "sampling" | "goal_check")
                && (parsed.tool_calls_set
                    || parsed.unsupported_tool_call
                    || !parsed.tool_use.is_empty())
            {
                return Err("Provider returned tool calls for a request that allows none.".into());
            }
            if finished
                && (parsed.text.as_deref().is_some_and(|s| !s.is_empty())
                    || parsed.tool_calls_present
                    || !parsed.tool_use.is_empty())
            {
                return Err("Provider sent content after its completion boundary.".into());
            }
            if let Some(s) = parsed.text {
                text.push_str(&s);
                if matches!(purpose, "compaction" | "sampling" | "goal_check")
                    && text.len() > 64 * 1024
                {
                    return Err("Provider response exceeded 64 KiB for this purpose.".into());
                }
                if !matches!(purpose, "compaction" | "sampling" | "goal_check") {
                    emit(json!({"type":"text_delta","text":s}), None)?;
                }
            }
            if parsed.tool_call_without_index {
                return Err("Provider tool call has no index.".into());
            }
            for part in parsed.tool_use {
                if part.index > 127 {
                    return Err("Too many provider tool calls.".into());
                }
                let call = calls.entry(part.index).or_default();
                if let Some(id) = part.id {
                    if !call.0.is_empty() && call.0 != id {
                        return Err("Provider changed a tool call ID.".into());
                    }
                    call.0 = id;
                }
                if let Some(name) = part.name {
                    call.1.push_str(&name);
                }
                if let Some(args) = part.arguments {
                    call.2.push_str(&args);
                }
            }
            if parsed.finish_rejected {
                return Err("Provider stopped before a complete assistant/tool message.".into());
            }
            if let Some(reason) = parsed.finish {
                if !matches!(
                    reason.as_str(),
                    "stop" | "tool_calls" | "length" | "refusal"
                ) {
                    return Err("Provider stopped before a complete assistant/tool message.".into());
                }
                if finished {
                    return Err("Provider sent multiple completion boundaries.".into());
                }
                finish_reason = reason;
                truncated = finish_reason == "length";
                finished = true;
            }
        }
        if buffer.len() > MAX_FRAME {
            return Err("Provider frame exceeded the size limit.".into());
        }
    }
    if matches!(purpose, "compaction" | "sampling" | "goal_check")
        && buffer.iter().any(|b| !b.is_ascii_whitespace())
    {
        return Err("Provider stream ended with an incomplete trailing frame.".into());
    }
    // The completion boundary is the finish reason (OpenAI) or `message_delta.stop_reason`
    // (Messages API); `message_stop` only closes the stream.
    if !finished {
        return Err("Provider stream ended before a completed message.".into());
    }
    if matches!(purpose, "compaction" | "sampling" | "goal_check")
        && (finish_reason != "stop" || !calls.is_empty() || text.trim().is_empty())
    {
        return Err(
            "This request requires a nonempty, complete stop response without tool calls.".into(),
        );
    }
    let mut ids = std::collections::HashSet::new();
    let mut tool_calls = Vec::new();
    for (_, (id, name, args)) in calls {
        if id.is_empty() || name.is_empty() || !ids.insert(id.clone()) {
            return Err("Provider sent missing or duplicate tool IDs.".into());
        }
        if matches!(purpose, "compaction" | "sampling" | "goal_check") {
            let _: Value = serde_json::from_str(&args)
                .map_err(|_| "Provider sent malformed tool arguments.")?;
        }
        tool_calls
            .push(json!({"id":id,"type":"function","function":{"name":name,"arguments":args}}));
    }
    let mut message = json!({"role":"assistant","content":text});
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    if truncated {
        message["__nativeTruncated"] = json!(true);
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_message_after_the_conversation_began_stays_in_its_place() {
        let (system, messages) = anthropic_messages(&[
            json!({"role":"system","content":"policy"}),
            json!({"role":"system","content":"mode"}),
            json!({"role":"user","content":"hello"}),
            json!({"role":"assistant","tool_calls":[{"id":"c","function":{"name":"n","arguments":"{}"}}]}),
            json!({"role":"tool","tool_call_id":"c","content":"result"}),
            json!({"role":"system","content":"hook said this"}),
            json!({"role":"assistant","content":"answer"}),
        ]);
        assert_eq!(system.as_deref(), Some("policy\n\nmode"));
        assert_eq!(messages.len(), 4);
        // The tool result stays first in its message, as the API requires.
        let blocks = messages[2]["content"].as_array().unwrap();
        assert_eq!(blocks[0]["type"], "tool_result");
        let notice = blocks[1]["text"].as_str().unwrap();
        assert!(notice.starts_with(LATER_SYSTEM) && notice.ends_with("hook said this"));
    }

    #[test]
    fn only_a_request_that_asks_for_cache_markers_carries_them() {
        let anthropic = profile("anthropic_messages");
        let messages = [
            json!({"role":"system","content":"policy"}),
            json!({"role":"user","content":[{"type":"text","text":"hi"},{"type":"text","text":""}]}),
        ];
        let tools = [
            json!({"function":{"name":"a"}}),
            json!({"function":{"name":"b"}}),
        ];
        let plain = body(Wire::Anthropic, &anthropic, &messages, &tools, None, false);
        assert!(!plain.to_string().contains("cache_control"));
        assert_eq!(plain["system"], "policy");
        let marked = body(Wire::Anthropic, &anthropic, &messages, &tools, None, true);
        assert!(marked["tools"][0].get("cache_control").is_none());
        assert_eq!(marked["tools"][1]["cache_control"]["type"], "ephemeral");
        assert_eq!(marked["system"][0]["text"], "policy");
        assert_eq!(marked["system"][0]["cache_control"]["type"], "ephemeral");
        // The marker skips the empty block, which could not carry it.
        let blocks = &marked["messages"][0]["content"];
        assert_eq!(blocks[0]["cache_control"]["type"], "ephemeral");
        assert!(blocks[1].get("cache_control").is_none());
        // The other protocol caches by itself and has no such field.
        let openai = profile("openai_chat_completions");
        let openai = body(Wire::OpenAi, &openai, &messages, &tools, None, true);
        assert!(!openai.to_string().contains("cache_control"));
    }

    #[test]
    fn the_cached_share_of_a_prompt_is_read_under_each_providers_name() {
        for usage in [
            json!({"cache_read_input_tokens":5}),
            json!({"prompt_tokens_details":{"cached_tokens":5}}),
            json!({"prompt_cache_hit_tokens":5}),
        ] {
            assert_eq!(cached_prompt_tokens(&usage), Some(5));
        }
        assert_eq!(cached_prompt_tokens(&json!({"prompt_tokens":5})), None);
    }

    fn profile(protocol: &str) -> Profile {
        Profile {
            id: "p".into(),
            public: json!({"id":"p","name":"Test","protocol":protocol,"endpoint":"http://127.0.0.1:1/exact/chat/completions","model":"model-x"}),
            api_key: "mock".into(),
        }
    }

    #[test]
    fn retry_delays_prefer_explicit_waits_and_stay_bounded() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "retry-after",
            reqwest::header::HeaderValue::from_static("7"),
        );
        assert_eq!(
            retry_delay(Some(&headers), "anything", 1),
            Duration::from_secs(7)
        );
        assert_eq!(
            retry_delay(None, "Rate limited; retry after 12 seconds", 1),
            Duration::from_secs(12)
        );
        assert_eq!(retry_delay(None, "retry after 999", 1), RETRY_CAP);
        assert_eq!(
            explicit_retry_seconds(None, "retry after 120 seconds"),
            Some(120)
        );
        let backoff = retry_delay(None, "", 3);
        assert!(backoff >= Duration::from_secs(4) && backoff < Duration::from_millis(4500));
        assert!(retry_delay(None, "", 40) <= RETRY_CAP);
    }
    #[test]
    fn only_a_failure_that_time_can_fix_is_an_outage() {
        for error in [
            "Provider connection failed (URL and credentials redacted).",
            "Provider asked to retry after 120 seconds; wait before sending another message.",
            "Provider did not return a response.",
            "Provider is overloaded (details retained in raw event).",
            "Provider stream was interrupted.",
            "Provider stream ended before a completed message.",
            "Provider returned HTTP 429.",
            "Provider returned HTTP 503.",
            "Provider returned HTTP 529.",
            "Provider returned HTTP 402.",
            "Provider returned HTTP 403.",
            "Provider reported an error (details retained in raw event).",
            "Provider sent malformed JSON.",
        ] {
            assert!(outage(error), "{error}");
        }
        for error in [
            "Provider returned HTTP 400.",
            "Provider returned HTTP 307.",
            "Provider returned HTTP 401.",
            "Provider returned HTTP 404.",
            "Provider rejected the request because it exceeds the model context window.",
            "Native model loop panicked; execution stopped",
            "",
        ] {
            assert!(!outage(error), "{error}");
        }
        assert_eq!(
            retry_after(
                "Provider asked to retry after 120 seconds; wait before sending another message."
            ),
            Some(120)
        );
        assert_eq!(retry_after("Provider returned HTTP 429."), None);
    }

    #[test]
    fn only_provider_context_overflow_text_is_classified() {
        for text in [
            "context_length_exceeded",
            "This model's maximum context length is 8192 tokens",
            "the context window was exceeded",
            "prompt is too long for this model",
            "input is too long",
        ] {
            assert!(mentions_overflow(text), "{text}");
        }
        assert!(!mentions_overflow("invalid api key"));
        assert!(!mentions_overflow("rate limit exceeded"));
        assert!(context_overflow(CONTEXT_OVERFLOW));
        assert!(context_overflow(&format!(
            "{CONTEXT_OVERFLOW} maximum context length is 126000 tokens"
        )));
        assert!(!context_overflow("Provider returned HTTP 400."));
    }

    /// One assistant answer, one tool call across several deltas, usage and the completion
    /// boundary read the same on both protocols.
    #[test]
    fn the_frame_seam_reads_both_protocols_into_one_shape() {
        let openai = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"content":"Hi"},"finish_reason":null}]}),
        );
        assert_eq!(openai.text.as_deref(), Some("Hi"));
        assert!(openai.finish.is_none());
        let anthropic = anthropic_frame(
            &json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}),
        );
        assert_eq!(anthropic.text.as_deref(), Some("Hi"));

        let openai = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call-1","function":{"name":"read_file","arguments":"{\"path\":"}}]},"finish_reason":"tool_calls"}]}),
        );
        let anthropic = anthropic_frame(
            &json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call-1","name":"read_file","input":{}}}),
        );
        assert_eq!(openai.tool_use.len(), 1);
        assert_eq!(anthropic.tool_use.len(), 1);
        assert_eq!(openai.tool_use[0].id.as_deref(), Some("call-1"));
        assert_eq!(anthropic.tool_use[0].index, 1);
        assert_eq!(openai.finish.as_deref(), Some("tool_calls"));
        let delta = anthropic_frame(
            &json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
        );
        assert_eq!(delta.tool_use[0].arguments.as_deref(), Some("{\"path\":"));

        // A tool-free request refuses any `tool_calls` that is not null or an empty array, and a
        // malformed value counts: reading it as "no calls" was a regression.
        let malformed = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"tool_calls":{"malformed":"must reject"}},"finish_reason":"stop"}]}),
        );
        assert!(malformed.tool_calls_present);
        assert!(malformed.tool_calls_set);
        assert!(malformed.tool_use.is_empty());
        let empty = openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":[]}}]}));
        assert!(empty.tool_calls_present);
        assert!(!empty.tool_calls_set);
        let null = openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":null}}]}));
        assert!(null.tool_calls_present);
        assert!(!null.tool_calls_set);
        // A tool call with no index fails the request instead of being read as index 0.
        assert!(openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":[{"id":"c","function":{"name":"n","arguments":"{}"}}]}}]})).tool_call_without_index);
        // `refusal` is the Messages API's stop reason; this protocol never produces one, and a
        // finish reason that is not a string is refused too.
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":"refusal"}]}))
                .finish_rejected
        );
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":0}]}))
                .finish_rejected
        );
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":null}]}))
                .finish
                .is_none()
        );

        let usage = anthropic_frame(
            &json!({"type":"message_start","message":{"usage":{"input_tokens":7,"output_tokens":1,"cache_read_input_tokens":3}}}),
        );
        let usage = usage.usage.unwrap();
        assert_eq!(usage["prompt_tokens"], 10);
        assert_eq!(usage["completion_tokens"], 1);
        assert_eq!(usage["cache_read_input_tokens"], 3);
        let final_usage = anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":9}})).usage.unwrap();
        assert_eq!(final_usage["completion_tokens"], 9);

        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}))
                .finish
                .as_deref(),
            Some("stop")
        );
        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}))
                .finish
                .as_deref(),
            Some("length")
        );
        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"refusal"}}))
                .finish
                .as_deref(),
            Some("refusal")
        );
        assert!(
            anthropic_frame(&json!({"type":"error","error":{"type":"overloaded_error"}})).error
        );
    }

    #[test]
    fn the_anthropic_request_translates_the_shared_context() {
        let messages = vec![
            json!({"role":"system","content":"Be exact."}),
            json!({"role":"user","content":"read it"}),
            json!({"role":"assistant","content":"sure","tool_calls":[{"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}}]}),
            json!({"role":"tool","tool_call_id":"c1","content":"file body"}),
            json!({"role":"tool","tool_call_id":"c2","content":"second body"}),
        ];
        let tools = vec![
            json!({"type":"function","function":{"name":"read_file","description":"Read","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}}),
        ];
        let request = body(
            Wire::Anthropic,
            &profile("anthropic_messages"),
            &messages,
            &tools,
            None,
            false,
        );
        assert_eq!(request["system"], "Be exact.");
        assert_eq!(request["max_tokens"], ANTHROPIC_DEFAULT_MAX_TOKENS);
        assert_eq!(request["stream"], true);
        assert!(request.get("stream_options").is_none());
        assert_eq!(request["messages"][0]["role"], "user");
        assert_eq!(request["messages"][0]["content"][0]["text"], "read it");
        assert_eq!(request["messages"][1]["content"][1]["type"], "tool_use");
        assert_eq!(
            request["messages"][1]["content"][1]["input"],
            json!({"path":"a"})
        );
        // Two consecutive tool results become one user message: the API wants alternating roles.
        assert_eq!(request["messages"][2]["role"], "user");
        assert_eq!(
            request["messages"][2]["content"].as_array().unwrap().len(),
            2
        );
        assert_eq!(request["messages"][2]["content"][0]["tool_use_id"], "c1");
        assert_eq!(
            request["tools"][0]["input_schema"]["properties"]["path"]["type"],
            "string"
        );
        assert!(request["tools"][0].get("function").is_none());

        let openai = body(
            Wire::OpenAi,
            &profile("openai_chat_completions"),
            &messages,
            &tools,
            Some(300),
            false,
        );
        assert_eq!(openai["max_tokens"], 300);
        assert_eq!(openai["stream_options"]["include_usage"], true);
        assert_eq!(openai["tools"][0]["function"]["name"], "read_file");
        assert!(openai.get("system").is_none());
    }

    #[test]
    fn an_image_projection_becomes_an_anthropic_image_block() {
        let messages = vec![json!({"role":"user","content":[
            {"type":"text","text":"look"},
            {"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}
        ]})];
        let request = body(
            Wire::Anthropic,
            &profile("anthropic_messages"),
            &messages,
            &[],
            Some(100),
            false,
        );
        let content = request["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["source"]["media_type"], "image/png");
        assert_eq!(content[1]["source"]["data"], "AAAA");
    }
}
