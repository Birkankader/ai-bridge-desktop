//! Complete originals live in the journal; only a bounded text projection reaches the model.
use super::super::tools::{result_text, ToolContext};
use serde_json::{json, Value};
pub fn project(context: &ToolContext, raw: &Value) -> Result<(Value, bool), String> {
    validate(raw)?;
    if raw.get("error").is_some() {
        let text = json!({"protocolError":raw["error"]}).to_string();
        return Ok((result_text(context, &text)?, true));
    }
    let r = &raw["result"];
    let mut text = Vec::new();
    let mut unsupported = std::collections::BTreeMap::<String, usize>::new();
    if let Some(content) = r["content"].as_array() {
        for b in content {
            if b["type"] == "text" {
                if let Some(t) = b["text"].as_str() {
                    text.push(t.to_owned());
                }
            } else {
                *unsupported
                    .entry(b["type"].as_str().unwrap_or("unknown").into())
                    .or_default() += 1;
            }
        }
    }
    // structuredContent may itself hold binary-looking strings; it is JSON data, not a modality.
    let mut value = json!({"text":text,"isError":r["isError"].as_bool().unwrap_or(false),"unsupportedContentNotSentToModel":unsupported});
    if let Some(structured) = r.get("structuredContent") {
        value["structuredContent"] = structured.clone();
    }
    Ok((
        result_text(context, &value.to_string())?,
        r["isError"] == true,
    ))
}

fn malformed_resource() -> String {
    "MCP returned a malformed ReadResourceResult; external outcome is unknown".into()
}
/// Text reaches the model; blobs are described by size and MIME type only. The raw original stays in the journal.
pub fn project_resource(context: &ToolContext, raw: &Value) -> Result<(Value, bool), String> {
    validate_resource(raw)?;
    if raw.get("error").is_some() {
        let text = json!({"protocolError":raw["error"]}).to_string();
        return Ok((result_text(context, &text)?, true));
    }
    let contents = raw["result"]["contents"]
        .as_array()
        .ok_or_else(malformed_resource)?;
    let mut text = Vec::new();
    let mut binary = Vec::new();
    let mut bytes = 0usize;
    for item in contents {
        if let Some(value) = item["text"].as_str() {
            bytes = bytes.saturating_add(value.len());
            text.push(json!({"uri":item["uri"],"mimeType":item["mimeType"],"text":value}));
        } else if let Some(blob) = item["blob"].as_str() {
            binary.push(
                json!({"uri":item["uri"],"mimeType":item["mimeType"],"base64Bytes":blob.len()}),
            );
        }
    }
    let value = json!({"contents":text,"binaryNotSentToModel":binary,"textBytes":bytes});
    Ok((result_text(context, &value.to_string())?, false))
}
fn validate_resource(raw: &Value) -> Result<(), String> {
    if let Some(error) = raw.get("error") {
        if !error.is_object() || error["code"].as_i64().is_none() || !error["message"].is_string() {
            return Err(malformed_resource());
        }
        return Ok(());
    }
    let result = &raw["result"];
    if !result.is_object() {
        return Err(malformed_resource());
    }
    let contents = result["contents"]
        .as_array()
        .ok_or_else(malformed_resource)?;
    for item in contents {
        if !item.is_object() || item["uri"].as_str().is_none_or(str::is_empty) {
            return Err(malformed_resource());
        }
        let text = item["text"].is_string();
        let blob = item["blob"].is_string();
        if text == blob {
            return Err(malformed_resource());
        }
        if item
            .get("mimeType")
            .is_some_and(|mime| mime.as_str().is_none_or(str::is_empty))
        {
            return Err(malformed_resource());
        }
    }
    Ok(())
}
fn validate(raw: &Value) -> Result<(), String> {
    let malformed =
        || "MCP returned a malformed CallToolResult; external outcome is unknown".to_owned();
    if let Some(e) = raw.get("error") {
        if !e.is_object() || e["code"].as_i64().is_none() || !e["message"].is_string() {
            return Err(malformed());
        }
        return Ok(());
    }
    let r = &raw["result"];
    if !r.is_object()
        || r.get("isError").is_some_and(|v| !v.is_boolean())
        || r.get("structuredContent").is_some_and(|v| !v.is_object())
    {
        return Err(malformed());
    }
    let content = r["content"].as_array().ok_or_else(malformed)?;
    for b in content {
        let kind = b["type"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(malformed)?;
        let valid = match kind {
            "text" => b["text"].is_string(),
            "image" | "audio" => b["data"].is_string() && b["mimeType"].is_string(),
            "resource_link" => b["uri"].is_string() && b["name"].is_string(),
            "resource" => {
                let r = &b["resource"];
                r.is_object()
                    && r["uri"].is_string()
                    && (r["text"].is_string() || r["blob"].is_string())
            }
            _ => true,
        };
        if !valid {
            return Err(malformed());
        }
    }
    Ok(())
}
