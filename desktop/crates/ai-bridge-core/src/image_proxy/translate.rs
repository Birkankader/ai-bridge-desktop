//! Anthropic Messages <-> OpenAI Chat Completions, for the `chatCompletionsImageModels` setting
//! ([`super`]).
//!
//! Ports `backend/src/core/features/chat-completions-translate.ts` and its tests.
//!
//! Some OpenAI-compatible servers also answer `/v1/messages`, but fail every request there that
//! carries an image, while their `/v1/chat/completions` reads the same image. Such a request is
//! translated to Chat Completions, and the answer back into a Messages answer or event stream, so
//! the CLI gets what it would have got from `/v1/messages`.
//!
//! Kept: system prompt, text, images (base64 and url), tool definitions, tool calls and their
//! results (a result's images follow it in a user message, since a tool message carries text only),
//! `tool_choice`, `max_tokens`, `temperature`, `top_p` and stop sequences.
//! Dropped: thinking blocks of earlier turns, the `thinking` parameter (the server's own default
//! applies), the server's reasoning text, `cache_control`, `metadata` and server tools. Reasoning is
//! not turned into thinking blocks: they would carry no signature, and a later request without an
//! image takes them to `/v1/messages` as they are.

use serde_json::{json, Map, Value};

type Json = Map<String, Value>;

/// `record(value)`: the object, or an empty one.
fn record(value: Option<&Value>) -> Json {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// `list(value)`: the array's items, or none.
fn list(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

/// `text(value)`: the string, or an empty one.
fn text(value: Option<&Value>) -> &str {
    match value {
        Some(Value::String(text)) => text,
        _ => "",
    }
}

/// `count(value)`: a finite number as it is, else 0.
fn count(value: Option<&Value>) -> Value {
    match value {
        Some(number @ Value::Number(_)) => number.clone(),
        _ => json!(0),
    }
}

fn random_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..24].to_owned()
}

/// JavaScript truthiness of a JSON value.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// Whether a Messages request carries an image anywhere, tool results included.
pub fn has_image(body: &Json) -> bool {
    fn visit(blocks: Option<&Value>) -> bool {
        list(blocks).iter().any(|block| {
            let entry = record(Some(block));
            let kind = text(entry.get("type"));
            kind == "image" || (kind == "tool_result" && visit(entry.get("content")))
        })
    }
    list(body.get("messages"))
        .iter()
        .any(|message| visit(record(Some(message)).get("content")))
}

fn image_part(block: &Json) -> Option<Value> {
    let source = record(block.get("source"));
    let kind = text(source.get("type"));
    if kind == "base64" && !text(source.get("data")).is_empty() {
        let media_type = match text(source.get("media_type")) {
            "" => "image/png",
            other => other,
        };
        return Some(json!({
            "type": "image_url",
            "image_url": { "url": format!("data:{media_type};base64,{}", text(source.get("data"))) }
        }));
    }
    if kind == "url" && !text(source.get("url")).is_empty() {
        return Some(
            json!({ "type": "image_url", "image_url": { "url": text(source.get("url")) } }),
        );
    }
    None
}

fn content_part(block: &Json) -> Option<Value> {
    match text(block.get("type")) {
        "text" => {
            let body = text(block.get("text"));
            (!body.is_empty()).then(|| json!({ "type": "text", "text": body }))
        }
        "image" => image_part(block),
        "document" => {
            let source = record(block.get("source"));
            if text(source.get("type")) == "text" && !text(source.get("data")).is_empty() {
                return Some(json!({ "type": "text", "text": text(source.get("data")) }));
            }
            let title = text(block.get("title"));
            let shown = if title.is_empty() {
                String::new()
            } else {
                format!(" ({title})")
            };
            Some(json!({
                "type": "text",
                "text": format!("[A document{shown} was attached here, in a form this endpoint cannot read.]")
            }))
        }
        _ => None,
    }
}

fn user_messages(content: Option<&Value>) -> Vec<Value> {
    if let Some(Value::String(body)) = content {
        return vec![json!({ "role": "user", "content": body })];
    }
    let mut results: Vec<Value> = Vec::new();
    let mut result_images: Vec<Value> = Vec::new();
    let mut parts: Vec<Value> = Vec::new();
    for block in list(content).iter().map(|block| record(Some(block))) {
        if text(block.get("type")) != "tool_result" {
            if let Some(part) = content_part(&block) {
                parts.push(part);
            }
            continue;
        }
        let inner: Vec<Json> = match block.get("content") {
            Some(Value::String(body)) => {
                vec![record(Some(&json!({ "type": "text", "text": body })))]
            }
            other => list(other)
                .iter()
                .map(|entry| record(Some(entry)))
                .collect(),
        };
        let images: Vec<Value> = inner
            .iter()
            .filter(|entry| text(entry.get("type")) == "image")
            .filter_map(image_part)
            .collect();
        let output = inner
            .iter()
            .filter(|entry| text(entry.get("type")) == "text")
            .map(|entry| text(entry.get("text")))
            .collect::<Vec<_>>()
            .join("\n");
        let shown = if !output.is_empty() {
            output
        } else if !images.is_empty() {
            "(an image, attached below)".to_owned()
        } else {
            String::new()
        };
        results.push(json!({
            "role": "tool",
            "tool_call_id": text(block.get("tool_use_id")),
            "content": shown
        }));
        result_images.extend(images);
    }
    if !result_images.is_empty() {
        let mut lead =
            vec![json!({ "type": "text", "text": "Images from the tool results above:" })];
        lead.extend(result_images);
        lead.extend(parts);
        parts = lead;
    }
    if !parts.is_empty() {
        results.push(json!({ "role": "user", "content": parts }));
    } else if results.is_empty() {
        results.push(json!({ "role": "user", "content": "" }));
    }
    results
}

fn assistant_message(content: Option<&Value>) -> Value {
    if let Some(Value::String(body)) = content {
        return json!({ "role": "assistant", "content": body });
    }
    let blocks: Vec<Json> = list(content)
        .iter()
        .map(|block| record(Some(block)))
        .collect();
    let reply = blocks
        .iter()
        .filter(|block| text(block.get("type")) == "text")
        .map(|block| text(block.get("text")))
        .collect::<Vec<_>>()
        .join("\n");
    let calls: Vec<Value> = blocks
        .iter()
        .filter(|block| text(block.get("type")) == "tool_use")
        .map(|block| {
            let input = match block.get("input") {
                None | Some(Value::Null) => json!({}),
                Some(other) => other.clone(),
            };
            json!({
                "id": text(block.get("id")),
                "type": "function",
                "function": { "name": text(block.get("name")), "arguments": input.to_string() }
            })
        })
        .collect();
    if calls.is_empty() {
        json!({ "role": "assistant", "content": reply })
    } else {
        json!({
            "role": "assistant",
            "content": if reply.is_empty() { Value::Null } else { Value::String(reply) },
            "tool_calls": calls
        })
    }
}

fn system_prompt(system: Option<&Value>) -> String {
    if let Some(Value::String(body)) = system {
        return body.clone();
    }
    list(system)
        .iter()
        .map(|block| record(Some(block)))
        .filter(|block| text(block.get("type")) == "text")
        .map(|block| text(block.get("text")).to_owned())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn tool_choice(choice: Option<&Value>) -> Option<Value> {
    let entry = record(choice);
    match text(entry.get("type")) {
        "auto" => Some(json!("auto")),
        "any" => Some(json!("required")),
        "none" => Some(json!("none")),
        "tool" => {
            Some(json!({ "type": "function", "function": { "name": text(entry.get("name")) } }))
        }
        _ => None,
    }
}

/// The Chat Completions request for a Messages request.
pub fn to_chat_completions_request(body: &Json) -> Json {
    let mut messages: Vec<Value> = Vec::new();
    let system = system_prompt(body.get("system"));
    if !system.is_empty() {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for message in list(body.get("messages"))
        .iter()
        .map(|message| record(Some(message)))
    {
        if text(message.get("role")) == "assistant" {
            messages.push(assistant_message(message.get("content")));
        } else {
            messages.extend(user_messages(message.get("content")));
        }
    }
    let mut request = Map::new();
    if let Some(model) = body.get("model") {
        request.insert("model".into(), model.clone());
    }
    request.insert("messages".into(), Value::Array(messages));
    for key in ["max_tokens", "temperature", "top_p"] {
        if let Some(number @ Value::Number(_)) = body.get(key) {
            request.insert(key.into(), number.clone());
        }
    }
    let stop: Vec<Value> = list(body.get("stop_sequences"))
        .into_iter()
        .filter(Value::is_string)
        .collect();
    if !stop.is_empty() {
        request.insert("stop".into(), Value::Array(stop));
    }
    // Server tools (web search and the like) have a type and no input_schema.
    let tools: Vec<Json> = list(body.get("tools"))
        .iter()
        .map(|tool| record(Some(tool)))
        .filter(|tool| {
            truthy(tool.get("input_schema"))
                && (!tool.contains_key("type") || text(tool.get("type")) == "custom")
        })
        .collect();
    if !tools.is_empty() {
        let functions: Vec<Value> = tools
            .iter()
            .map(|tool| {
                let mut function = Map::new();
                function.insert("name".into(), json!(text(tool.get("name"))));
                if !text(tool.get("description")).is_empty() {
                    function.insert("description".into(), json!(text(tool.get("description"))));
                }
                function.insert(
                    "parameters".into(),
                    tool.get("input_schema").cloned().unwrap_or(Value::Null),
                );
                json!({ "type": "function", "function": Value::Object(function) })
            })
            .collect();
        request.insert("tools".into(), Value::Array(functions));
        if let Some(choice) = tool_choice(body.get("tool_choice")) {
            request.insert("tool_choice".into(), choice);
        }
        if record(body.get("tool_choice")).get("disable_parallel_tool_use")
            == Some(&Value::Bool(true))
        {
            request.insert("parallel_tool_calls".into(), json!(false));
        }
    }
    if body.get("stream") == Some(&Value::Bool(true)) {
        request.insert("stream".into(), json!(true));
        request.insert("stream_options".into(), json!({ "include_usage": true }));
    }
    request
}

/// Tool call arguments as the JSON text of an object; anything else becomes `{}`.
fn arguments_json(value: &Value) -> String {
    match value {
        Value::Object(_) => value.to_string(),
        Value::String(body) => {
            let trimmed = body.trim();
            let source = if trimmed.is_empty() { "{}" } else { trimmed };
            match serde_json::from_str::<Value>(source) {
                Ok(parsed @ Value::Object(_)) => parsed.to_string(),
                _ => "{}".to_owned(),
            }
        }
        _ => "{}".to_owned(),
    }
}

fn stop_reason(finish_reason: &str, called_tools: bool) -> &'static str {
    if called_tools || finish_reason == "tool_calls" || finish_reason == "function_call" {
        "tool_use"
    } else if finish_reason == "length" {
        "max_tokens"
    } else {
        "end_turn"
    }
}

fn message_id(id: Option<&Value>) -> String {
    let id = text(id);
    if id.starts_with("msg_") {
        id.to_owned()
    } else if id.is_empty() {
        format!("msg_{}", random_id())
    } else {
        format!("msg_{id}")
    }
}

/// The Messages answer for a Chat Completions answer.
pub fn to_messages_response(completion: &Json, model: &str) -> Json {
    let choice = record(list(completion.get("choices")).first());
    let message = record(choice.get("message"));
    let mut content: Vec<Value> = Vec::new();
    if !text(message.get("content")).is_empty() {
        content.push(json!({ "type": "text", "text": text(message.get("content")) }));
    }
    let calls: Vec<Json> = list(message.get("tool_calls"))
        .iter()
        .map(|call| record(Some(call)))
        .collect();
    for call in &calls {
        let function = record(call.get("function"));
        let id = match text(call.get("id")) {
            "" => format!("toolu_{}", random_id()),
            other => other.to_owned(),
        };
        let input = function
            .get("arguments")
            .map(arguments_json)
            .unwrap_or_else(|| "{}".to_owned());
        content.push(json!({
            "type": "tool_use",
            "id": id,
            "name": text(function.get("name")),
            "input": serde_json::from_str::<Value>(&input).unwrap_or_else(|_| json!({}))
        }));
    }
    let usage = record(completion.get("usage"));
    let answered_by = match text(completion.get("model")) {
        "" => model,
        other => other,
    };
    let mut answer = Map::new();
    answer.insert("id".into(), json!(message_id(completion.get("id"))));
    answer.insert("type".into(), json!("message"));
    answer.insert("role".into(), json!("assistant"));
    answer.insert("model".into(), json!(answered_by));
    answer.insert("content".into(), Value::Array(content));
    answer.insert(
        "stop_reason".into(),
        json!(stop_reason(
            text(choice.get("finish_reason")),
            !calls.is_empty()
        )),
    );
    answer.insert("stop_sequence".into(), Value::Null);
    answer.insert(
        "usage".into(),
        json!({
            "input_tokens": count(usage.get("prompt_tokens")),
            "output_tokens": count(usage.get("completion_tokens"))
        }),
    );
    answer
}

fn sse(kind: &str, data: Value) -> String {
    let mut event = Map::new();
    event.insert("type".into(), json!(kind));
    if let Value::Object(fields) = data {
        event.extend(fields);
    }
    format!("event: {kind}\ndata: {}\n\n", Value::Object(event))
}

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: Value,
}

/// Turns a Chat Completions event stream into a Messages event stream, as SSE text. Text is passed
/// on as it arrives. Tool calls are collected and sent whole at the end: their pieces can
/// interleave, which Messages blocks cannot.
pub struct MessagesEventStream {
    model: String,
    started: bool,
    index: u64,
    text_open: bool,
    calls: Vec<(i64, PendingCall)>,
    finish_reason: String,
    input_tokens: Value,
    output_tokens: Value,
}

impl MessagesEventStream {
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_owned(),
            started: false,
            index: 0,
            text_open: false,
            calls: Vec::new(),
            finish_reason: String::new(),
            input_tokens: json!(0),
            output_tokens: json!(0),
        }
    }

    fn usage(&self) -> Value {
        json!({ "input_tokens": self.input_tokens, "output_tokens": self.output_tokens })
    }

    fn start(&mut self, chunk: &Json) -> String {
        if self.started {
            return String::new();
        }
        self.started = true;
        let model = match text(chunk.get("model")) {
            "" => self.model.as_str(),
            other => other,
        };
        sse(
            "message_start",
            json!({
                "message": {
                    "id": message_id(chunk.get("id")),
                    "type": "message",
                    "role": "assistant",
                    "model": model,
                    "content": [],
                    "stop_reason": null,
                    "stop_sequence": null,
                    "usage": self.usage()
                }
            }),
        )
    }

    fn close_text(&mut self) -> String {
        if !self.text_open {
            return String::new();
        }
        self.text_open = false;
        let index = self.index;
        self.index += 1;
        sse("content_block_stop", json!({ "index": index }))
    }

    /// The events for one line of the Chat Completions stream.
    pub fn line(&mut self, line: &str) -> String {
        let Some(rest) = line.strip_prefix("data:") else {
            return String::new();
        };
        let data = rest.trim();
        if data.is_empty() || data == "[DONE]" {
            return String::new();
        }
        match serde_json::from_str::<Value>(data) {
            Ok(parsed) => self.push(&record(Some(&parsed))),
            Err(_) => String::new(),
        }
    }

    /// The events for one Chat Completions chunk.
    pub fn push(&mut self, chunk: &Json) -> String {
        let mut out = self.start(chunk);
        let error = record(chunk.get("error"));
        if !text(error.get("message")).is_empty() {
            out.push_str(&sse(
                "error",
                json!({ "error": { "type": "api_error", "message": text(error.get("message")) } }),
            ));
            return out;
        }
        let usage = record(chunk.get("usage"));
        if usage.contains_key("prompt_tokens") {
            self.input_tokens = count(usage.get("prompt_tokens"));
        }
        if usage.contains_key("completion_tokens") {
            self.output_tokens = count(usage.get("completion_tokens"));
        }
        let choice = record(list(chunk.get("choices")).first());
        let delta = record(choice.get("delta"));
        if !text(delta.get("content")).is_empty() {
            if !self.text_open {
                out.push_str(&sse(
                    "content_block_start",
                    json!({ "index": self.index, "content_block": { "type": "text", "text": "" } }),
                ));
                self.text_open = true;
            }
            out.push_str(&sse(
                "content_block_delta",
                json!({
                    "index": self.index,
                    "delta": { "type": "text_delta", "text": text(delta.get("content")) }
                }),
            ));
        }
        for call in list(delta.get("tool_calls"))
            .iter()
            .map(|call| record(Some(call)))
        {
            let key = match call.get("index") {
                Some(Value::Number(number)) => number
                    .as_i64()
                    .unwrap_or_else(|| number.as_f64().unwrap_or(0.0) as i64),
                _ => self.calls.len() as i64,
            };
            let at = match self.calls.iter().position(|(known, _)| *known == key) {
                Some(at) => at,
                None => {
                    self.calls.push((
                        key,
                        PendingCall {
                            arguments: json!(""),
                            ..PendingCall::default()
                        },
                    ));
                    self.calls.len() - 1
                }
            };
            let entry = &mut self.calls[at].1;
            let function = record(call.get("function"));
            if entry.id.is_empty() {
                entry.id = text(call.get("id")).to_owned();
            }
            if entry.name.is_empty() {
                entry.name = text(function.get("name")).to_owned();
            }
            match (function.get("arguments"), &mut entry.arguments) {
                (Some(Value::String(more)), Value::String(so_far)) => so_far.push_str(more),
                (Some(object @ Value::Object(_)), slot) => *slot = object.clone(),
                _ => {}
            }
        }
        if !text(choice.get("finish_reason")).is_empty() {
            self.finish_reason = text(choice.get("finish_reason")).to_owned();
        }
        out
    }

    /// The closing events, after the last chunk.
    pub fn end(&mut self) -> String {
        let mut out = self.start(&Map::new());
        out.push_str(&self.close_text());
        let calls = std::mem::take(&mut self.calls);
        let called = !calls.is_empty();
        for (_, call) in calls {
            let id = if call.id.is_empty() {
                format!("toolu_{}", random_id())
            } else {
                call.id
            };
            out.push_str(&sse(
                "content_block_start",
                json!({
                    "index": self.index,
                    "content_block": { "type": "tool_use", "id": id, "name": call.name, "input": {} }
                }),
            ));
            out.push_str(&sse(
                "content_block_delta",
                json!({
                    "index": self.index,
                    "delta": { "type": "input_json_delta", "partial_json": arguments_json(&call.arguments) }
                }),
            ));
            out.push_str(&sse("content_block_stop", json!({ "index": self.index })));
            self.index += 1;
        }
        out.push_str(&sse(
            "message_delta",
            json!({
                "delta": { "stop_reason": stop_reason(&self.finish_reason, called), "stop_sequence": null },
                "usage": self.usage()
            }),
        ));
        out.push_str(&sse("message_stop", json!({})));
        out
    }
}

fn error_type(status: u16) -> &'static str {
    match status {
        400 => "invalid_request_error",
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        529 => "overloaded_error",
        s if s >= 500 => "api_error",
        _ => "invalid_request_error",
    }
}

/// A Messages error body for a failed Chat Completions request, keeping the server's message.
pub fn to_messages_error(status: u16, body: &str) -> Value {
    let mut message: String = body.trim().chars().take(4000).collect();
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        let json = record(Some(&parsed));
        let error = json.get("error");
        let first = text(record(error).get("message")).to_owned();
        let second = text(error).to_owned();
        let third = text(json.get("message")).to_owned();
        if let Some(found) = [first, second, third].into_iter().find(|m| !m.is_empty()) {
            message = found;
        }
    }
    if message.is_empty() {
        message = format!("HTTP {status}");
    }
    json!({ "type": "error", "error": { "type": error_type(status), "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Json {
        value.as_object().cloned().expect("an object")
    }

    fn png() -> Value {
        json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw0K" } })
    }

    /// The parsed events of an SSE text.
    fn events(sse: &str) -> Vec<Value> {
        sse.split("\n\n")
            .filter(|frame| !frame.is_empty())
            .map(|frame| {
                let (event_line, data_line) = frame.split_once('\n').unwrap();
                let data: Value =
                    serde_json::from_str(data_line.strip_prefix("data: ").unwrap()).unwrap();
                assert_eq!(
                    event_line,
                    format!("event: {}", data["type"].as_str().unwrap())
                );
                data
            })
            .collect()
    }

    fn kinds(events: &[Value]) -> Vec<&str> {
        events.iter().map(|e| e["type"].as_str().unwrap()).collect()
    }

    #[test]
    fn finds_images_in_a_message_and_inside_a_tool_result_and_nothing_in_text() {
        let with_image = object(
            json!({ "messages": [{ "role": "user", "content": [{ "type": "text", "text": "hi" }, png()] }] }),
        );
        assert!(has_image(&with_image));
        let in_result = object(
            json!({ "messages": [{ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": [png()] }] }] }),
        );
        assert!(has_image(&in_result));
        let text_only = object(json!({ "messages": [
            { "role": "user", "content": "hi" },
            { "role": "assistant", "content": [{ "type": "text", "text": "yo" }] }
        ] }));
        assert!(!has_image(&text_only));
        assert!(!has_image(&Map::new()));
    }

    #[test]
    fn translates_a_whole_tool_using_conversation_with_images() {
        let request = to_chat_completions_request(&object(json!({
            "model": "GLM-5.3-Flash",
            "max_tokens": 32000,
            "temperature": 1,
            "stream": true,
            "stop_sequences": ["END"],
            "thinking": { "type": "enabled", "budget_tokens": 1024 },
            "metadata": { "user_id": "u" },
            "system": [
                { "type": "text", "text": "You are Claude Code." },
                { "type": "text", "text": "Be brief.", "cache_control": { "type": "ephemeral" } }
            ],
            "tools": [
                { "name": "Read", "description": "Read a file", "input_schema": { "type": "object", "properties": { "file_path": { "type": "string" } } } },
                { "type": "web_search_20250305", "name": "web_search" }
            ],
            "tool_choice": { "type": "any", "disable_parallel_tool_use": true },
            "messages": [
                { "role": "user", "content": [{ "type": "text", "text": "What is in this picture?" }, png()] },
                { "role": "assistant", "content": [
                    { "type": "thinking", "thinking": "hmm", "signature": "sig" },
                    { "type": "text", "text": "Let me read the screenshot." },
                    { "type": "tool_use", "id": "call_1", "name": "Read", "input": { "file_path": "a.png" } }
                ] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "call_1", "content": [{ "type": "image", "source": { "type": "url", "url": "https://example.com/a.png" } }] },
                    { "type": "text", "text": "<system-reminder>ok</system-reminder>" }
                ] }
            ]
        })));
        assert_eq!(
            Value::Object(request),
            json!({
                "model": "GLM-5.3-Flash",
                "max_tokens": 32000,
                "temperature": 1,
                "stop": ["END"],
                "stream": true,
                "stream_options": { "include_usage": true },
                "tools": [{ "type": "function", "function": { "name": "Read", "description": "Read a file", "parameters": { "type": "object", "properties": { "file_path": { "type": "string" } } } } }],
                "tool_choice": "required",
                "parallel_tool_calls": false,
                "messages": [
                    { "role": "system", "content": "You are Claude Code.\n\nBe brief." },
                    { "role": "user", "content": [{ "type": "text", "text": "What is in this picture?" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0K" } }] },
                    { "role": "assistant", "content": "Let me read the screenshot.", "tool_calls": [{ "id": "call_1", "type": "function", "function": { "name": "Read", "arguments": "{\"file_path\":\"a.png\"}" } }] },
                    { "role": "tool", "tool_call_id": "call_1", "content": "(an image, attached below)" },
                    { "role": "user", "content": [
                        { "type": "text", "text": "Images from the tool results above:" },
                        { "type": "image_url", "image_url": { "url": "https://example.com/a.png" } },
                        { "type": "text", "text": "<system-reminder>ok</system-reminder>" }
                    ] }
                ]
            })
        );
    }

    #[test]
    fn keeps_string_contents_text_tool_results_and_tool_calls_without_text() {
        let request = to_chat_completions_request(&object(json!({
            "model": "m", "system": "Be brief.",
            "tools": [{ "name": "Bash", "input_schema": { "type": "object" } }],
            "tool_choice": { "type": "tool", "name": "Bash" },
            "messages": [
                { "role": "user", "content": "run ls" },
                { "role": "assistant", "content": [{ "type": "tool_use", "id": "t", "name": "Bash", "input": { "command": "ls" } }] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "t", "content": "a.txt" },
                    { "type": "tool_result", "tool_use_id": "u", "content": [{ "type": "text", "text": "x" }, { "type": "text", "text": "y" }] }
                ] }
            ]
        })));
        assert_eq!(
            request["messages"],
            json!([
                { "role": "system", "content": "Be brief." },
                { "role": "user", "content": "run ls" },
                { "role": "assistant", "content": null, "tool_calls": [{ "id": "t", "type": "function", "function": { "name": "Bash", "arguments": "{\"command\":\"ls\"}" } }] },
                { "role": "tool", "tool_call_id": "t", "content": "a.txt" },
                { "role": "tool", "tool_call_id": "u", "content": "x\ny" }
            ])
        );
        assert_eq!(
            request["tool_choice"],
            json!({ "type": "function", "function": { "name": "Bash" } })
        );
        assert!(!request.contains_key("stream"));
    }

    #[test]
    fn a_document_block_is_its_text_or_a_note_that_it_could_not_be_read() {
        let request = to_chat_completions_request(&object(json!({
            "model": "m",
            "messages": [{ "role": "user", "content": [
                { "type": "document", "source": { "type": "text", "data": "plain text" } },
                { "type": "document", "title": "report.pdf", "source": { "type": "base64", "data": "AAAA" } },
                { "type": "document", "source": { "type": "base64", "data": "AAAA" } }
            ] }]
        })));
        assert_eq!(
            request["messages"][0]["content"],
            json!([
                { "type": "text", "text": "plain text" },
                { "type": "text", "text": "[A document (report.pdf) was attached here, in a form this endpoint cannot read.]" },
                { "type": "text", "text": "[A document was attached here, in a form this endpoint cannot read.]" }
            ])
        );
    }

    #[test]
    fn turns_text_tool_calls_and_usage_into_a_messages_answer() {
        let answer = to_messages_response(
            &object(json!({
                "id": "chatcmpl-1", "model": "GLM-5.3-Flash",
                "choices": [{ "finish_reason": "tool_calls", "message": {
                    "role": "assistant", "content": "Reading.", "reasoning_content": "private",
                    "tool_calls": [
                        { "id": "call_9", "type": "function", "function": { "name": "Read", "arguments": "{\"file_path\":\"b.ts\"}" } },
                        { "id": "call_10", "type": "function", "function": { "name": "Glob", "arguments": "not json" } }
                    ] } }],
                "usage": { "prompt_tokens": 120, "completion_tokens": 7 }
            })),
            "fallback",
        );
        assert_eq!(
            Value::Object(answer),
            json!({
                "id": "msg_chatcmpl-1", "type": "message", "role": "assistant", "model": "GLM-5.3-Flash",
                "content": [
                    { "type": "text", "text": "Reading." },
                    { "type": "tool_use", "id": "call_9", "name": "Read", "input": { "file_path": "b.ts" } },
                    { "type": "tool_use", "id": "call_10", "name": "Glob", "input": {} }
                ],
                "stop_reason": "tool_use", "stop_sequence": null,
                "usage": { "input_tokens": 120, "output_tokens": 7 }
            })
        );
    }

    #[test]
    fn maps_the_finish_reason_to_a_stop_reason() {
        for (finish, stop) in [
            ("stop", "end_turn"),
            ("length", "max_tokens"),
            ("content_filter", "end_turn"),
        ] {
            let answer = to_messages_response(
                &object(
                    json!({ "choices": [{ "finish_reason": finish, "message": { "content": "x" } }] }),
                ),
                "m",
            );
            assert_eq!(answer["stop_reason"], stop, "{finish}");
        }
    }

    #[test]
    fn streams_text_as_it_comes_and_sends_interleaved_tool_calls_whole_at_the_end() {
        let mut stream = MessagesEventStream::new("GLM-5.3-Flash");
        let lines = [
            r#"data: {"id":"chatcmpl-7","model":"GLM-5.3-Flash","choices":[{"delta":{"role":"assistant","content":""}}]}"#,
            r#"data: {"choices":[{"delta":{"reasoning_content":"thinking..."}}]}"#,
            r#"data: {"choices":[{"delta":{"content":"Gr"}}]}"#,
            ": keep-alive",
            r#"data: {"choices":[{"delta":{"content":"een"}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","function":{"name":"Read","arguments":"{\"file_"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"call_b","function":{"name":"Glob","arguments":"{\"pattern\":\"*.ts\"}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"path\":\"a.png\"}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"data: {"choices":[],"usage":{"prompt_tokens":128,"completion_tokens":12}}"#,
            "data: [DONE]",
        ];
        let mut text = String::new();
        for line in lines {
            text.push_str(&stream.line(line));
        }
        text.push_str(&stream.end());
        let out = events(&text);

        assert_eq!(
            kinds(&out),
            [
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_delta",
                "content_block_stop",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop",
            ]
        );
        assert_eq!(out[0]["message"]["id"], "msg_chatcmpl-7");
        assert_eq!(out[0]["message"]["model"], "GLM-5.3-Flash");
        assert_eq!(out[0]["message"]["content"], json!([]));
        let streamed: String = out
            .iter()
            .filter(|e| e["delta"]["type"] == "text_delta")
            .map(|e| e["delta"]["text"].as_str().unwrap())
            .collect();
        assert_eq!(streamed, "Green");
        assert_eq!(
            out[5],
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "tool_use", "id": "call_a", "name": "Read", "input": {} } })
        );
        let partial: Value =
            serde_json::from_str(out[6]["delta"]["partial_json"].as_str().unwrap()).unwrap();
        assert_eq!(partial, json!({ "file_path": "a.png" }));
        assert_eq!(out[8]["content_block"]["id"], "call_b");
        assert_eq!(out[8]["content_block"]["name"], "Glob");
        assert_eq!(out[9]["index"], 2);
        assert_eq!(
            out[11],
            json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use", "stop_sequence": null }, "usage": { "input_tokens": 128, "output_tokens": 12 } })
        );
    }

    #[test]
    fn closes_an_empty_stream_as_a_valid_empty_message_and_passes_a_stream_error_on() {
        let mut empty = MessagesEventStream::new("m");
        assert_eq!(
            kinds(&events(&empty.end())),
            ["message_start", "message_delta", "message_stop"]
        );
        let mut failing = MessagesEventStream::new("m");
        let out = events(&failing.line(r#"data: {"error":{"message":"engine died","code":500}}"#));
        assert_eq!(
            out[1],
            json!({ "type": "error", "error": { "type": "api_error", "message": "engine died" } })
        );
    }

    #[test]
    fn a_server_that_sends_arguments_as_an_object_is_understood() {
        let mut stream = MessagesEventStream::new("m");
        let mut text = stream.line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"id":"c","function":{"name":"Read","arguments":{"file_path":"x"}}}]}}]}"#,
        );
        text.push_str(&stream.end());
        let out = events(&text);
        let partial = out
            .iter()
            .find(|e| e["delta"]["type"] == "input_json_delta")
            .unwrap();
        assert_eq!(partial["delta"]["partial_json"], r#"{"file_path":"x"}"#);
    }

    #[test]
    fn keeps_the_server_message_and_maps_the_status_to_a_messages_error_type() {
        assert_eq!(
            to_messages_error(
                429,
                r#"{"error":{"message":"Per-minute rate limit exceeded. Retry after 20 seconds."}}"#
            ),
            json!({ "type": "error", "error": { "type": "rate_limit_error", "message": "Per-minute rate limit exceeded. Retry after 20 seconds." } })
        );
        assert_eq!(
            to_messages_error(502, "Bad Gateway"),
            json!({ "type": "error", "error": { "type": "api_error", "message": "Bad Gateway" } })
        );
        assert_eq!(
            to_messages_error(422, r#"{"detail":"x"}"#)["error"],
            json!({ "type": "invalid_request_error", "message": "{\"detail\":\"x\"}" })
        );
        assert_eq!(to_messages_error(500, "")["error"]["message"], "HTTP 500");
    }
}
