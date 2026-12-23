//! The Messages API wire: its request shape, its auth and the meaning of its frames.
use super::{Frame, ToolDelta, Wire, LATER_SYSTEM};
use crate::native::config::Profile;
use serde_json::{json, Value};

/// The Messages API requires a bound on the answer; a chat request without one uses this.
pub(super) const ANTHROPIC_DEFAULT_MAX_TOKENS: u64 = 8192;

/// The most a chat reply may use when the gateway said what the model allows: room for long
/// thinking. A reply cut off while thinking is asked again from the start, so 8,192 could loop.
pub(super) const ANTHROPIC_CHAT_MAX_TOKENS: u64 = 32_000;

pub(super) struct Anthropic;

impl Wire for Anthropic {
    fn authorize(
        &self,
        request: reqwest::RequestBuilder,
        api_key: &str,
    ) -> reqwest::RequestBuilder {
        request
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
    }
    fn fill_body(
        &self,
        body: &mut Value,
        profile: &Profile,
        messages: &[Value],
        tools: &[Value],
        max_tokens: Option<u64>,
    ) {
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
        // What the user added for this endpoint beyond the protocol, such as `output_config.effort`.
        // The conversation, its tools, the model and the bound on the answer are the app's to send.
        if let Some(extra) = profile.public["extraBody"].as_object() {
            for (key, value) in extra {
                if ![
                    "messages",
                    "tools",
                    "model",
                    "stream",
                    "system",
                    "max_tokens",
                ]
                .contains(&key.as_str())
                {
                    body[key.as_str()] = value.clone();
                }
            }
        }
    }
    fn marks_cache(&self, _profile: &Profile) -> bool {
        true
    }
    fn mark_cache(&self, body: &mut Value) {
        mark_cache(body);
    }
    /// The model has a default of its own here, which the profile cannot name, so the field is set
    /// whether the user set it or not; a model without it refuses, and is asked again without.
    fn low_effort(&self, profile: &Profile) -> Option<(&'static str, Value)> {
        const FIELD: &str = "output_config";
        let mut config = profile.public["extraBody"][FIELD].clone();
        if !config.is_object() {
            config = json!({});
        }
        if config["effort"] == "low" {
            return None;
        }
        config["effort"] = json!("low");
        Some((FIELD, config))
    }
    fn frame(&self, raw: &Value) -> Frame {
        anthropic_frame(raw)
    }
    /// The Messages API reports usage in more than one frame, so its events carry the merged view.
    fn usage(&self, total: &mut Option<Value>, usage: Value) -> Value {
        let merged = match total.take() {
            Some(mut total) => {
                if let (Some(total), Some(next)) = (total.as_object_mut(), usage.as_object()) {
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
        *total = Some(merged.clone());
        merged
    }
}

/// The Messages API requires alternating roles and one `system` field, so the OpenAI-shaped
/// projection is translated here rather than by changing the shared context builder. Only the system
/// messages before the conversation go to that field: it comes before every message, so one added
/// later would change the prefix of the whole history. A later one stays where it happened, as text.
pub(super) fn anthropic_messages(messages: &[Value]) -> (Option<String>, Vec<Value>) {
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

pub(super) fn anthropic_frame(raw: &Value) -> Frame {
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
                    index: Some(index),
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
                Some("thinking_delta") => {
                    frame.reasoning = raw["delta"]["thinking"].as_str().map(str::to_owned);
                }
                Some("input_json_delta") => frame.tool_use.push(ToolDelta {
                    index: Some(index),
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

/// The Messages API caches only up to a marker. The tools and the system prompt each get one, so a
/// change to the system prompt keeps the tools, and the end of the conversation gets the one that
/// moves forward with every request. Each request reads what the one before it wrote. The notices behind
/// the conversation (the mode, the date) move on with each request, so the marker stays in front of them.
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
        .into_iter()
        .flatten()
        .rev()
        .filter_map(|message| message["content"].as_array_mut())
        .flat_map(|blocks| blocks.iter_mut().rev())
        // An empty text block cannot carry a marker.
        .find(|block| {
            block["type"] != "text"
                || !block["text"]
                    .as_str()
                    .is_none_or(|text| text.is_empty() || text.starts_with(LATER_SYSTEM))
        });
    if let Some(block) = last {
        block["cache_control"] = marker;
    }
}
