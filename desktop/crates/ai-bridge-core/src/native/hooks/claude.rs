//! A tool call as Claude Code shows it to a hook, for hooks written for Claude Code (the app's own
//! Context Mode plugin): Claude Code's tool names, the inputs those tools take and the results they
//! return. Only the tools with a counterpart are renamed; every other name, an MCP tool's
//! `mcp__<server>__<tool>` included, reaches the hook as it is.
//!
//! The mapping goes one way, into the hook. What comes back is read with [`replacement_text`]: a
//! `PostToolUse` hook's `updatedToolOutput`, in whichever of Claude Code's result shapes it wrote, as
//! the text the model reads in place of the result. The journal keeps the original result.
use serde_json::{json, Map, Value};
use std::path::Path;

fn shell_of(arguments: &Value) -> String {
    arguments["shell"]
        .as_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| super::config::default_shell().to_owned())
}

/// The name Claude Code gives the tool this app calls `name`.
pub fn tool_name(name: &str, arguments: &Value) -> String {
    match name {
        "run_command" => {
            if matches!(shell_of(arguments).as_str(), "powershell" | "pwsh") {
                "PowerShell"
            } else {
                "Bash"
            }
        }
        "read_file" => "Read",
        "search_files" => "Grep",
        "web_fetch" => "WebFetch",
        "web_search" => "WebSearch",
        "write_file" => "Write",
        "edit_file" => "Edit",
        "ask_user" => "AskUserQuestion",
        "update_plan" => "TodoWrite",
        other => other,
    }
    .to_owned()
}

fn absolute(path: Option<&str>, workspace: &Path) -> Value {
    match path {
        Some(path) if Path::new(path).is_absolute() => json!(path),
        Some(path) => json!(workspace.join(path)),
        None => json!(workspace),
    }
}

fn put(object: &mut Map<String, Value>, key: &str, value: &Value) {
    if !value.is_null() {
        object.insert(key.to_owned(), value.clone());
    }
}

/// The input Claude Code's tool of [`tool_name`] would have been given for this call. A path is
/// absolute, as Claude Code's always are.
pub fn tool_input(name: &str, arguments: &Value, workspace: &Path) -> Value {
    let mut input = Map::new();
    match name {
        "run_command" => {
            put(&mut input, "command", &arguments["command"]);
            put(&mut input, "timeout", &arguments["timeout_ms"]);
            input.insert("description".into(), json!(""));
        }
        "read_file" => {
            input.insert(
                "file_path".into(),
                absolute(arguments["path"].as_str(), workspace),
            );
            put(&mut input, "offset", &arguments["offset"]);
            put(&mut input, "limit", &arguments["limit"]);
        }
        "search_files" => {
            put(&mut input, "pattern", &arguments["query"]);
            input.insert(
                "path".into(),
                absolute(arguments["path"].as_str(), workspace),
            );
            put(&mut input, "glob", &arguments["glob"]);
            put(&mut input, "output_mode", &arguments["output_mode"]);
            put(&mut input, "-i", &arguments["case_insensitive"]);
            put(&mut input, "-C", &arguments["context_lines"]);
            put(&mut input, "head_limit", &arguments["limit"]);
            put(&mut input, "offset", &arguments["offset"]);
        }
        "web_fetch" => {
            put(&mut input, "url", &arguments["url"]);
            input.insert("prompt".into(), json!(""));
        }
        "web_search" => put(&mut input, "query", &arguments["query"]),
        "write_file" => {
            input.insert(
                "file_path".into(),
                absolute(arguments["path"].as_str(), workspace),
            );
            put(&mut input, "content", &arguments["content"]);
        }
        "edit_file" => {
            input.insert(
                "file_path".into(),
                absolute(arguments["path"].as_str(), workspace),
            );
            put(&mut input, "old_string", &arguments["old_string"]);
            put(&mut input, "new_string", &arguments["new_string"]);
            put(&mut input, "replace_all", &arguments["replace_all"]);
        }
        "update_plan" => {
            let todos = arguments["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|step| {
                    let status = match step["status"].as_str() {
                        Some("done") => "completed",
                        Some("in_progress") => "in_progress",
                        _ => "pending",
                    };
                    json!({"content": step["step"], "activeForm": step["step"], "status": status})
                })
                .collect::<Vec<_>>();
            input.insert("todos".into(), json!(todos));
        }
        _ => return arguments.clone(),
    }
    Value::Object(input)
}

/// The result Claude Code's tool would have returned, as far as this result says it. A command's
/// output that was cut names its saved file, so a hook can read all of it.
pub fn tool_response(name: &str, response: &Value) -> Value {
    if let Some(error) = response.get("error").and_then(Value::as_str) {
        return json!({"is_error": true, "error": error});
    }
    match name {
        "run_command" if response.get("stdout").is_some() => {
            let mut shaped = json!({
                "stdout": response["stdout"].as_str().unwrap_or(""),
                "stderr": response["stderr"].as_str().unwrap_or(""),
                "interrupted": !response["termination"].is_null(),
                "isImage": false,
            });
            if response["truncated"] == true {
                if let (Some(path), Some(bytes)) = (
                    response["stdoutPath"].as_str(),
                    response["stdoutBytes"].as_u64(),
                ) {
                    shaped["persistedOutputPath"] = json!(path);
                    shaped["persistedOutputSize"] = json!(bytes);
                }
            }
            shaped
        }
        "read_file" if response.get("content").is_some_and(Value::is_string) => json!({
            "type": "text",
            "file": {
                "filePath": response["path"],
                "content": response["content"],
                "numLines": response["lines"],
                "startLine": response["offset"],
                "totalLines": response["totalLines"],
            }
        }),
        _ => json!(crate::native::tools::tool_text(response)),
    }
}

/// The text a hook's `updatedToolOutput` stands for, in any of Claude Code's result shapes: plain
/// text, a command's streams, a read file's content, a list of file names, a `result`, or content
/// blocks. `None` for an empty answer, which replaces nothing.
pub fn replacement_text(value: &Value) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|block| match block["text"].as_str() {
                Some(text) => text.to_owned(),
                None => block.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(object) => {
            if object.contains_key("stdout") || object.contains_key("stderr") {
                let out = object.get("stdout").and_then(Value::as_str).unwrap_or("");
                let err = object.get("stderr").and_then(Value::as_str).unwrap_or("");
                match (out.is_empty(), err.is_empty()) {
                    (_, true) => out.to_owned(),
                    (true, false) => err.to_owned(),
                    (false, false) => format!("{out}\n{err}"),
                }
            } else if let Some(content) = value["file"]["content"].as_str() {
                content.to_owned()
            } else if let Some(content) = object.get("content").and_then(Value::as_str) {
                content.to_owned()
            } else if let Some(names) = object.get("filenames").and_then(Value::as_array) {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else if let Some(result) = object.get("result").and_then(Value::as_str) {
                result.to_owned()
            } else {
                value.to_string()
            }
        }
        other => other.to_string(),
    };
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_claude_code() {
        assert_eq!(tool_name("run_command", &json!({"shell": "bash"})), "Bash");
        assert_eq!(
            tool_name("run_command", &json!({"shell": "pwsh"})),
            "PowerShell"
        );
        assert_eq!(tool_name("read_file", &Value::Null), "Read");
        assert_eq!(tool_name("mcp__srv__x", &Value::Null), "mcp__srv__x");
        assert_eq!(tool_name("git_status", &Value::Null), "git_status");
    }

    #[test]
    fn inputs_and_results_take_claude_code_shapes() {
        let workspace = Path::new(if cfg!(windows) { "C:\\w" } else { "/w" });
        let read = tool_input(
            "read_file",
            &json!({"path": "src/a.rs", "offset": 3}),
            workspace,
        );
        assert_eq!(read["file_path"], json!(workspace.join("src/a.rs")));
        assert_eq!(read["offset"], 3);
        assert!(read.get("limit").is_none());
        let run = tool_input("run_command", &json!({"command": "ls"}), workspace);
        assert_eq!(run["command"], "ls");
        let output = tool_response(
            "run_command",
            &json!({"exitCode": 0, "stdout": "a", "stderr": "", "termination": null, "truncated": true, "stdoutPath": "/o", "stdoutBytes": 99}),
        );
        assert_eq!(output["stdout"], "a");
        assert_eq!(output["persistedOutputPath"], "/o");
        assert_eq!(output["interrupted"], false);
        let file = tool_response(
            "read_file",
            &json!({"content": "1: x", "path": "/w/a", "lines": 1, "offset": 1, "totalLines": 1}),
        );
        assert_eq!(file["file"]["content"], "1: x");
        assert_eq!(
            tool_response("read_file", &json!({"error": "gone"}))["is_error"],
            true
        );
    }

    #[test]
    fn a_replacement_reads_as_text_in_every_shape() {
        assert_eq!(replacement_text(&json!("short")).as_deref(), Some("short"));
        assert_eq!(
            replacement_text(&json!({"stdout": "o", "stderr": "", "interrupted": false}))
                .as_deref(),
            Some("o")
        );
        assert_eq!(
            replacement_text(&json!({"type": "text", "file": {"content": "f"}})).as_deref(),
            Some("f")
        );
        assert_eq!(
            replacement_text(
                &json!([{"type": "text", "text": "a"}, {"type": "text", "text": "b"}])
            )
            .as_deref(),
            Some("a\nb")
        );
        assert_eq!(
            replacement_text(&json!({"filenames": ["x", "y"]})).as_deref(),
            Some("x\ny")
        );
        assert_eq!(replacement_text(&json!("  ")), None);
        assert_eq!(replacement_text(&Value::Null), None);
    }
}
