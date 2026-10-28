//! Reading the text the CLI wraps its task results in.
//!
//! Ports the parsing helpers of `backend/src/core/features/workflow-tracker.ts`. The patterns are
//! the JavaScript ones: `\d` is `[0-9]`, and `.` does not cross a line break (a lone `.` in the
//! Rust `regex` crate would cross `\r`).

use super::types::WorkflowPhase;
use crate::sessions::js::js_trim;
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// A compiled pattern, built once per call site.
macro_rules! pattern {
    ($source:expr) => {{
        static PATTERN: OnceLock<Regex> = OnceLock::new();
        PATTERN.get_or_init(|| Regex::new($source).expect("a valid pattern"))
    }};
}

/// `.` of JavaScript: anything but a line terminator.
macro_rules! dot {
    () => {
        r"[^\n\r\x{2028}\x{2029}]"
    };
}

/// `event.message.content` when it is an array (`getContentBlocks`).
pub(super) fn content_blocks(event: &Value) -> &[Value] {
    event
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The plain text of a user event whose content is a string or an array of text blocks
/// (`getEventText`).
pub(super) fn event_text(event: &Value) -> String {
    match event
        .get("message")
        .and_then(|message| message.get("content"))
    {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .map(|block| match (block.get("type"), block.get("text")) {
                (Some(Value::String(kind)), Some(Value::String(text))) if kind == "text" => {
                    text.as_str()
                }
                _ => "",
            })
            .collect(),
        _ => String::new(),
    }
}

/// The text of a `tool_result` block: its content when that is a string, else the event's text.
pub(super) fn tool_result_text(block: &Value, event: &Value) -> String {
    match block.get("content") {
        Some(Value::String(text)) => text.clone(),
        _ => event_text(event),
    }
}

/// `parseXmlTag`: the trimmed text of the first `<tag>...</tag>`.
pub(super) fn xml_tag(text: &str, tag: &str) -> Option<String> {
    let tag = regex::escape(tag);
    let pattern = Regex::new(&format!("(?s)<{tag}>(.*?)</{tag}>")).ok()?;
    let found = pattern.captures(text)?.get(1)?;
    Some(js_trim(found.as_str()).to_owned())
}

/// `parseInt(value, 10)`: the leading integer of the text, if there is one.
pub(super) fn to_int(value: Option<&str>) -> Option<i64> {
    let text = crate::sessions::js::js_trim_start(value?);
    let (negative, digits) = match *text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let end = digits
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let magnitude = digits[..end].parse::<i64>().unwrap_or(i64::MAX);
    Some(if negative { -magnitude } else { magnitude })
}

/// `meta.name` of a workflow script.
pub(super) fn meta_name(script: Option<&str>) -> Option<String> {
    let pattern = pattern!(r#"name\s*:\s*['"]([^'"]+)['"]"#);
    Some(pattern.captures(script?)?.get(1)?.as_str().to_owned())
}

/// Best-effort parse of `meta.phases: [{ title, detail }]` from the script.
pub(super) fn meta_phases(script: Option<&str>) -> Vec<WorkflowPhase> {
    let Some(script) = script else {
        return Vec::new();
    };
    let list = pattern!(r"phases\s*:\s*\[([\s\S]*?)\]");
    let object = pattern!(r"\{[^}]*\}");
    let title = pattern!(r#"title\s*:\s*['"]([^'"]+)['"]"#);
    let detail = pattern!(r#"detail\s*:\s*['"]([^'"]+)['"]"#);
    let Some(block) = list.captures(script).and_then(|c| c.get(1)) else {
        return Vec::new();
    };
    object
        .find_iter(block.as_str())
        .filter_map(|found| {
            let found = found.as_str();
            let title = title.captures(found)?.get(1)?.as_str().to_owned();
            let detail = detail
                .captures(found)
                .and_then(|c| c.get(1))
                .map(|d| d.as_str().to_owned());
            Some(WorkflowPhase { title, detail })
        })
        .collect()
}

/// The script file's name without its `.js`/`.ts` (and `.mjs`, `.cts`, ...) extension.
pub(super) fn script_path_name(script_path: Option<&str>) -> Option<String> {
    let path = script_path.filter(|path| !path.is_empty())?;
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let extension = pattern!(r"(?i)\.[cm]?[jt]s$");
    Some(extension.replace(base, "").into_owned())
}

/// The immediate "launched in background" tool_result of a Workflow run.
pub(super) fn immediate_result(text: &str) -> (Option<String>, Option<String>) {
    let task = pattern!(r"Task ID:\s*(\S+)");
    let dir = pattern!(concat!(r"Transcript dir:\s*(", dot!(), r"+)"));
    (
        task.captures(text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned()),
        dir.captures(text)
            .and_then(|c| c.get(1))
            .map(|m| js_trim(m.as_str()).to_owned()),
    )
}

/// The immediate "Command running in background" tool_result of a plain Bash background task - a
/// different shape from the Workflow tool's: `Command running in background with ID: b0i10sn6r.
/// Output is being written to: /tmp/.../b0i10sn6r.output. ...`. Read live rather than waiting
/// for the terminal notification, so the output log is fetchable immediately (#347).
pub(super) fn immediate_bash_result(text: &str) -> (Option<String>, Option<String>) {
    let task = pattern!(r"Command running in background with ID:\s*(\S+?)\.?\s");
    let file = pattern!(concat!(
        r"Output is being written to:\s*(",
        dot!(),
        r"+?)\.\s"
    ));
    (
        task.captures(text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned()),
        file.captures(text)
            .and_then(|c| c.get(1))
            .map(|m| js_trim(m.as_str()).to_owned()),
    )
}

/// The immediate "Async agent launched successfully" tool_result of a backgrounded Agent/Task
/// call: a third shape. Its `output_file` is the agent's own JSONL transcript, available at once
/// rather than only at the terminal notification (#383).
pub(super) fn immediate_agent_result(text: &str) -> Option<String> {
    let file = pattern!(concat!(r"output_file:\s*(", dot!(), r"+)"));
    Some(js_trim(file.captures(text)?.get(1)?.as_str()).to_owned())
}

/// `<tool_use_error>No task found with ID: <id></tool_use_error>`: the CLI's answer when a tool
/// targets a task id it no longer has any record of (a backgrounded agent whose owning CLI session
/// already exited, #383). Unlike the absence of a terminal notification - which just as easily
/// means "still running" - this is definitive: whatever the tracker still believes, the CLI does
/// not.
pub(super) fn task_not_found_id(text: &str) -> Option<String> {
    let pattern = pattern!(r"No task found with ID:\s*([a-zA-Z0-9_-]+)");
    Some(pattern.captures(text)?.get(1)?.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_first_tag_and_trims_it() {
        let text = "<a> one </a><a>two</a><b>\n x\n</b>";
        assert_eq!(xml_tag(text, "a").as_deref(), Some("one"));
        assert_eq!(xml_tag(text, "b").as_deref(), Some("x"));
        assert_eq!(xml_tag(text, "c"), None);
        assert_eq!(xml_tag("<a></a>", "a").as_deref(), Some(""));
        // `.` crosses lines inside a tag (the `s` flag), and a tag name is literal.
        assert_eq!(
            xml_tag("<tool-use-id>t\nu</tool-use-id>", "tool-use-id").as_deref(),
            Some("t\nu")
        );
        assert_eq!(xml_tag("<a.b>x</a.b>", "a.b").as_deref(), Some("x"));
        assert_eq!(xml_tag("<axb>x</axb>", "a.b"), None);
    }

    #[test]
    fn parse_int_reads_a_leading_integer_like_javascript() {
        assert_eq!(to_int(Some("68760")), Some(68_760));
        assert_eq!(to_int(Some("  12abc")), Some(12));
        assert_eq!(to_int(Some("-5")), Some(-5));
        assert_eq!(to_int(Some("+5")), Some(5));
        assert_eq!(to_int(Some("1e3")), Some(1));
        assert_eq!(to_int(Some("abc")), None);
        assert_eq!(to_int(Some("")), None);
        assert_eq!(to_int(Some("-")), None);
        assert_eq!(to_int(None), None);
    }

    #[test]
    fn reads_the_script_meta() {
        let script = "export const meta = { name: 'demo-flow', phases: [{ title: 'Phase 1', detail: \"first\" }, { detail: 'orphan' }, { title: 'Phase 2' }] }";
        assert_eq!(meta_name(Some(script)).as_deref(), Some("demo-flow"));
        assert_eq!(
            meta_phases(Some(script)),
            vec![
                WorkflowPhase {
                    title: "Phase 1".into(),
                    detail: Some("first".into())
                },
                WorkflowPhase {
                    title: "Phase 2".into(),
                    detail: None
                },
            ]
        );
        assert_eq!(meta_name(None), None);
        assert_eq!(meta_name(Some("no meta")), None);
        assert!(meta_phases(None).is_empty());
        assert!(meta_phases(Some("phases: nothing")).is_empty());
    }

    #[test]
    fn names_a_script_from_its_path() {
        assert_eq!(
            script_path_name(Some("/a/b/flow.js")).as_deref(),
            Some("flow")
        );
        assert_eq!(
            script_path_name(Some("C:\\a\\flow.MTS")).as_deref(),
            Some("flow")
        );
        assert_eq!(
            script_path_name(Some("C:\\a\\flow.mdx")).as_deref(),
            Some("flow.mdx")
        );
        assert_eq!(
            script_path_name(Some("C:\\a\\flow.cjs")).as_deref(),
            Some("flow")
        );
        assert_eq!(script_path_name(Some("plain")).as_deref(), Some("plain"));
        assert_eq!(script_path_name(Some("/a/.js")).as_deref(), Some(""));
        assert_eq!(script_path_name(Some("")), None);
        assert_eq!(script_path_name(None), None);
    }

    #[test]
    fn reads_the_workflow_launch_result() {
        let text = "Workflow launched in background. Task ID: w1\r\nSummary: demo\r\nTranscript dir: /t/wf_1  \r\nScript file: /t/script.js";
        assert_eq!(
            immediate_result(text),
            (Some("w1".into()), Some("/t/wf_1".into()))
        );
        assert_eq!(immediate_result("nothing"), (None, None));
    }

    #[test]
    fn reads_the_bash_background_result() {
        let text = "Command running in background with ID: b0i10sn6r. Output is being written to: /tmp/x/tasks/b0i10sn6r.output. You will be notified when it completes.";
        assert_eq!(
            immediate_bash_result(text),
            (
                Some("b0i10sn6r".into()),
                Some("/tmp/x/tasks/b0i10sn6r.output".into())
            )
        );
    }

    #[test]
    fn reads_the_async_agent_result() {
        let text =
            "Async agent launched successfully.\nagentId: a1\noutput_file: /tmp/agent.jsonl\nmore";
        assert_eq!(
            immediate_agent_result(text).as_deref(),
            Some("/tmp/agent.jsonl")
        );
        assert_eq!(immediate_agent_result("none"), None);
    }

    #[test]
    fn reads_the_unknown_task_error() {
        assert_eq!(
            task_not_found_id(
                "<tool_use_error>No task found with ID: ac1d41ea-66_0</tool_use_error>"
            )
            .as_deref(),
            Some("ac1d41ea-66_0")
        );
        assert_eq!(task_not_found_id("fine"), None);
    }

    #[test]
    fn event_text_joins_text_blocks_and_skips_the_rest() {
        let event = json!({ "message": { "content": [
            { "type": "text", "text": "a" },
            { "type": "tool_result", "text": "x" },
            { "type": "text", "text": "b" },
            null,
        ] } });
        assert_eq!(event_text(&event), "ab");
        assert_eq!(
            event_text(&json!({ "message": { "content": "plain" } })),
            "plain"
        );
        assert_eq!(event_text(&json!({ "message": {} })), "");
        assert_eq!(
            content_blocks(&json!({ "message": { "content": "plain" } })).len(),
            0
        );
        assert_eq!(content_blocks(&event).len(), 4);
    }
}
