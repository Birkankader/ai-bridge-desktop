//! The OpenAI chat completions wire: its request shape, its auth and the meaning of its frames.
use super::{finish_meaning, Frame, ToolDelta, Wire};
use crate::native::config::Profile;
use serde_json::{json, Value};

pub(super) struct OpenAi;

impl Wire for OpenAi {
    fn authorize(
        &self,
        request: reqwest::RequestBuilder,
        api_key: &str,
    ) -> reqwest::RequestBuilder {
        request.bearer_auth(api_key)
    }
    fn fill_body(
        &self,
        body: &mut Value,
        profile: &Profile,
        _messages: &[Value],
        _tools: &[Value],
        max_tokens: Option<u64>,
    ) {
        body["stream_options"] = json!({"include_usage":true});
        if let Some(max_tokens) = max_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        if let Some(effort) = profile.public["reasoningEffort"].as_str() {
            body["reasoning_effort"] = json!(effort);
        }
        // What this gateway documents beyond the protocol, such as `tool_stream`. The
        // conversation itself is the app's to send.
        if let Some(extra) = profile.public["extraBody"].as_object() {
            for (key, value) in extra {
                if !["messages", "tools", "model", "stream"].contains(&key.as_str()) {
                    body[key.as_str()] = value.clone();
                }
            }
        }
    }
    /// This wire caches by itself, and a gateway that declares `cache_control` reads markers as well,
    /// so every request carries them; one that refuses them gets the request without them from then
    /// on. A loopback test scripts every request of its gateway, so one that checks markers asks.
    fn marks_cache(&self, profile: &Profile) -> bool {
        !cfg!(test) || profile.public["cacheMarkers"] == true
    }
    fn mark_cache(&self, body: &mut Value) {
        mark_cache(body);
    }
    fn frame(&self, raw: &Value) -> Frame {
        openai_frame(raw)
    }
    /// A profile that sets no effort does not gain one: the gateway may refuse the field.
    fn low_effort(&self, profile: &Profile) -> Option<(&'static str, Value)> {
        const FIELD: &str = "reasoning_effort";
        let set = profile.public["extraBody"]
            .get(FIELD)
            .unwrap_or(&profile.public["reasoningEffort"]);
        set.as_str()
            .filter(|effort| !matches!(*effort, "low" | "minimal" | "none"))
            .map(|_| (FIELD, json!("low")))
    }
    fn cache_key_field(&self) -> Option<&'static str> {
        Some("prompt_cache_key")
    }
    fn moves_late_system(&self) -> bool {
        true
    }
    /// A chat completion that was not streamed holds under `message` what a frame holds under `delta`.
    fn whole_reply(&self, raw: &Value) -> Option<Value> {
        let mut frame = raw.clone();
        let choice = frame["choices"]
            .as_array_mut()?
            .iter_mut()
            .find(|choice| choice["index"].as_u64().unwrap_or(0) == 0)?
            .as_object_mut()?;
        let message = choice.remove("message").filter(Value::is_object)?;
        choice.insert("delta".into(), message);
        Some(frame)
    }
}

/// The places a gateway that takes `cache_control` reads best: the last tool, the first and the last
/// message of the prompt, and the end of the conversation. The notices behind the conversation move
/// on with each request, so that last marker stays in front of them.
fn mark_cache(body: &mut Value) {
    let marker = json!({"type":"ephemeral"});
    if let Some(tool) = body["tools"].as_array_mut().and_then(|t| t.last_mut()) {
        tool["cache_control"] = marker.clone();
    }
    let Some(messages) = body["messages"].as_array_mut() else {
        return;
    };
    let leading = messages
        .iter()
        .take_while(|message| message["role"] == "system")
        .count();
    if leading > 0 {
        mark_message(&mut messages[0], &marker);
    }
    if leading > 1 {
        mark_message(&mut messages[leading - 1], &marker);
    }
    for message in messages[leading..]
        .iter_mut()
        .rev()
        .filter(|message| message["role"] != "system")
    {
        if mark_message(message, &marker) {
            break;
        }
    }
}

/// A marker sits on a content block, so plain text becomes one. An empty text cannot carry it.
fn mark_message(message: &mut Value, marker: &Value) -> bool {
    match &mut message["content"] {
        Value::String(text) if !text.is_empty() => {
            let text = std::mem::take(text);
            message["content"] = json!([{"type":"text","text":text,"cache_control":marker}]);
            true
        }
        Value::Array(blocks) => {
            let last = blocks
                .iter_mut()
                .rev()
                .find(|block| block["type"] != "text" || block["text"] != "");
            match last {
                Some(block) => {
                    block["cache_control"] = marker.clone();
                    true
                }
                None => false,
            }
        }
        _ => false,
    }
}

pub(super) fn openai_frame(raw: &Value) -> Frame {
    let mut frame = Frame {
        // Some gateways put `"error": null` on every frame, and others report an error in a 200 as a
        // bare `code` and `message` with no choices.
        error: raw.get("error").is_some_and(|error| {
            !error.is_null() && error != &json!("") && error != &json!({}) && error != &json!(false)
        }) || (raw.get("choices").is_none()
            && raw["message"].is_string()
            && (raw.get("code").is_some() || raw.get("status").is_some())),
        ..Frame::default()
    };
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
    // Some gateways report usage on the choice.
    if let Some(usage) = choice.get("usage").filter(|usage| !usage.is_null()) {
        frame.usage = Some(usage.clone());
    }
    let delta = &choice["delta"];
    if let Some(tool_calls) = delta.get("tool_calls") {
        frame.tool_calls_present = true;
        frame.tool_calls_set =
            !tool_calls.is_null() && !tool_calls.as_array().is_some_and(Vec::is_empty);
        for part in tool_calls.as_array().into_iter().flatten() {
            frame.tool_use.push(ToolDelta {
                index: part["index"].as_u64(),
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
    // A refusal is the reply this request got, so it reads as one.
    if let Some(refusal) = delta["refusal"].as_str().filter(|text| !text.is_empty()) {
        frame.text.get_or_insert_with(String::new).push_str(refusal);
    }
    frame.reasoning = ["reasoning_content", "reasoning", "reasoning_text"]
        .iter()
        .find_map(|key| delta[*key].as_str())
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    match &choice["finish_reason"] {
        Value::Null => {}
        Value::String(reason) if reason.is_empty() => {}
        Value::String(reason) => match finish_meaning(reason) {
            Some(meaning) => frame.finish = Some(meaning.to_owned()),
            None => frame.finish_unknown = true,
        },
        _ => frame.finish_rejected = true,
    }
    frame
}
