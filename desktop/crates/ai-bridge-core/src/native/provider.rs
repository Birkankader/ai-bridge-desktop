//! Bounded OpenAI Chat Completions SSE connector. Model IDs never select protocols.
use super::config::Profile;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_RESPONSE: usize = 32 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 8 * 1024;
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
/// True only when the provider itself refused the request as too large for its context window.
pub fn context_overflow(error: &str) -> bool {
    error == CONTEXT_OVERFLOW
}
pub async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(25)).await;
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

/// One sampling request: no tools, the approved `max_tokens`, and no chat rendering.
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
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| "Could not initialize provider transport.")?;
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled before provider dispatch".into());
    }
    let request_identity = uuid::Uuid::new_v4().to_string();
    emit(
        json!({"type":"provider_request","requestId":request_identity,"purpose":purpose,"model":profile.public["model"],"messageCount":messages.len(),"contextJsonBytes":context_bytes(&messages,&tools),"toolsetId":super::mcp::hash(&json!({"definitions":tools,"mcp":[]}))}),
        None,
    )?;
    let mut body = context(&messages, &tools);
    body["model"] = profile.public["model"].clone();
    body["stream"] = json!(true);
    body["stream_options"] = json!({"include_usage":true});
    if let Some(max_tokens) = max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    let request = client
        .post(profile.public["endpoint"].as_str().unwrap())
        .bearer_auth(&profile.api_key)
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send();
    let mut response = tokio::select! {biased; _ = cancelled(&cancel)=>return Err("Cancelled".into()),result=request=>result.map_err(|_|"Provider connection failed (URL and credentials redacted).")?};
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let mut body = Vec::new();
        while body.len() < MAX_ERROR_BODY {
            let chunk = tokio::select! {
                _ = cancelled(&cancel) => return Err("Cancelled".into()),
                chunk = response.chunk() => match chunk {
                    Ok(Some(chunk)) => chunk,
                    _ => break,
                },
            };
            let take = chunk.len().min(MAX_ERROR_BODY - body.len());
            body.extend_from_slice(&chunk[..take]);
        }
        if mentions_overflow(&String::from_utf8_lossy(&body)) {
            return Err(CONTEXT_OVERFLOW.into());
        }
        return Err(format!("Provider returned HTTP {status}."));
    }
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut buffer = Vec::new();
    let mut total = 0;
    let mut text = String::new();
    let mut calls: BTreeMap<u64, (String, String, String)> = BTreeMap::new();
    let mut done = false;
    let mut finished = false;
    let mut finish_reason = String::new();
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
            let frame = buffer.drain(..end + sep).collect::<Vec<_>>();
            let frame =
                std::str::from_utf8(&frame[..end]).map_err(|_| "Provider sent invalid UTF-8.")?;
            let data = frame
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
            let name = frame
                .lines()
                .find_map(|l| l.strip_prefix("event:"))
                .unwrap_or("message")
                .trim();
            let provider = json!({"protocol":"openai_chat_completions","requestId":request_id,"eventName":name,"raw":raw});
            emit(
                json!({"type":"provider_frame","requestId":request_identity,"purpose":purpose}),
                Some(provider),
            )?;
            if raw.get("error").is_some() {
                if mentions_overflow(&raw["error"].to_string()) {
                    return Err(CONTEXT_OVERFLOW.into());
                }
                return Err("Provider reported an error (details retained in raw event).".into());
            }
            if let Some(u) = raw.get("usage").filter(|u| !u.is_null()) {
                emit(
                    json!({"type":"usage","usage":u,"requestId":request_identity,"purpose":purpose}),
                    None,
                )?;
            }
            if let Some(choice) = raw["choices"]
                .as_array()
                .and_then(|c| c.iter().find(|c| c["index"].as_u64().unwrap_or(0) == 0))
            {
                let delta = &choice["delta"];
                if matches!(purpose, "compaction" | "sampling")
                    && (delta
                        .get("tool_calls")
                        .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
                        || delta.get("function_call").is_some_and(|v| !v.is_null()))
                {
                    return Err(
                        "Provider returned tool calls for a request that allows none.".into(),
                    );
                }
                if finished
                    && (delta["content"].as_str().is_some_and(|s| !s.is_empty())
                        || delta.get("tool_calls").is_some())
                {
                    return Err("Provider sent content after its completion boundary.".into());
                }
                if let Some(s) = delta["content"].as_str() {
                    text.push_str(s);
                    if matches!(purpose, "compaction" | "sampling") && text.len() > 64 * 1024 {
                        return Err("Provider response exceeded 64 KiB for this purpose.".into());
                    }
                    if !matches!(purpose, "compaction" | "sampling") {
                        emit(json!({"type":"text_delta","text":s}), None)?;
                    }
                }
                if let Some(parts) = delta["tool_calls"].as_array() {
                    for part in parts {
                        let index = part["index"]
                            .as_u64()
                            .ok_or("Provider tool call has no index.")?;
                        if index > 127 {
                            return Err("Too many provider tool calls.".into());
                        }
                        let call = calls.entry(index).or_default();
                        if let Some(id) = part["id"].as_str() {
                            if !call.0.is_empty() && call.0 != id {
                                return Err("Provider changed a tool call ID.".into());
                            }
                            call.0 = id.into();
                        }
                        if let Some(name) = part["function"]["name"].as_str() {
                            call.1.push_str(name);
                        }
                        if let Some(args) = part["function"]["arguments"].as_str() {
                            call.2.push_str(args);
                        }
                    }
                }
                if !choice["finish_reason"].is_null() {
                    if !matches!(
                        choice["finish_reason"].as_str(),
                        Some("stop" | "tool_calls")
                    ) {
                        return Err(
                            "Provider stopped before a complete assistant/tool message.".into()
                        );
                    }
                    if finished {
                        return Err("Provider sent multiple completion boundaries.".into());
                    }
                    finish_reason = choice["finish_reason"].as_str().unwrap().into();
                    finished = true;
                }
            }
        }
        if buffer.len() > MAX_FRAME {
            return Err("Provider frame exceeded the size limit.".into());
        }
    }
    if matches!(purpose, "compaction" | "sampling")
        && buffer.iter().any(|b| !b.is_ascii_whitespace())
    {
        return Err("Provider stream ended with an incomplete trailing frame.".into());
    }
    if !finished {
        return Err("Provider stream ended before a completed message.".into());
    }
    if matches!(purpose, "compaction" | "sampling")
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
        let _: Value =
            serde_json::from_str(&args).map_err(|_| "Provider sent malformed tool arguments.")?;
        tool_calls
            .push(json!({"id":id,"type":"function","function":{"name":name,"arguments":args}}));
    }
    let mut message = json!({"role":"assistant","content":text});
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(!context_overflow("Provider returned HTTP 400."));
    }
}
