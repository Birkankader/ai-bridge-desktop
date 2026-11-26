//! A reply that would end the turn too early.
//!
//! A reply without tool calls ends the turn. Three kinds of such reply did not mean to:
//!
//! - **A tool call written as text.** A model sometimes writes its call in its own markup
//!   (`<tool_call>`, `<function=…>`, a bare `{"name": …, "arguments": …}`) and the gateway does not
//!   turn it into a call. Nothing runs, the markup is shown as the answer, and the turn ends
//!   quietly. The model is told so and asked again, at most [`MAX_TOOL_TEXT_NUDGES`] times a turn.
//! - **Open steps of the turn's own plan.** A model that recorded a plan with `update_plan` in this
//!   turn and stops while steps are still open has usually said what it will do and not done it.
//!   It is shown the open steps once a turn and asked to go on, or to say why not. Never in plan
//!   mode, where a plan's steps are all open by design, never for a delegated task, whose report has
//!   its own reminder, and never when the reply ends with a question to the user.
//! - **Files changed and nothing run after them.** A turn that wrote files (`write_file`,
//!   `edit_file`, `apply_patch`) and ran no `run_command` after its last write has not checked its
//!   change. It is asked once a turn to run the project's build or tests, or to say in a sentence
//!   that none applies ([`unverified_writes`], [`verify_note`]). Not in plan mode, not for a
//!   delegated task (its report says how it was verified), not in a chat without a project, not
//!   when the reply ends with a question, and not when only documentation (`.md`, `.mdx`, `.txt`,
//!   `.rst`, `.adoc`) changed. A goal's turns are asked too: nobody watches them.
//!
//! Markup inside code (fenced blocks and inline code) is an example, not a call, and is not
//! counted. Each nudge is an `auto_continue` record, shown in the chat like the other ones.
use serde_json::Value;

/// How many times one turn is asked again about a tool call written as text.
pub const MAX_TOOL_TEXT_NUDGES: u32 = 2;

/// The markup of tool calls as models write them in text. The first one found is named.
const MARKERS: [&str; 11] = [
    "<tool_call>",
    "</tool_call>",
    "<arg_key>",
    "<|tool_call_begin|>",
    "<|tool_calls_section_begin|>",
    "<｜tool▁calls▁begin｜>",
    "<｜tool▁call▁begin｜>",
    "[TOOL_CALLS]",
    "<function=",
    "<invoke name=",
    "<|python_tag|>",
];

/// The text of a reply without its code: fenced blocks and inline code spans.
fn outside_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut inline = false;
        for piece in line.split('`') {
            if !inline {
                out.push_str(piece);
            }
            inline = !inline;
        }
        out.push('\n');
    }
    out
}

/// A call written as JSON: an object naming one of the request's tools with its arguments, as the
/// whole reply, bare or in one fenced block.
fn json_call(text: &str, is_tool: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut body = text.trim();
    if let Some(fenced) = body.strip_prefix("```") {
        let fenced = fenced.strip_suffix("```")?;
        // The info string, such as `json`, ends at the first line.
        body = fenced.split_once('\n').map_or("", |(_, rest)| rest).trim();
    }
    if !body.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(body).ok()?;
    let name = value["name"].as_str().filter(|name| is_tool(name))?;
    (value.get("arguments").is_some() || value.get("parameters").is_some())
        .then(|| format!("a JSON call of {name}"))
}

/// What in a reply's text looks like a tool call the gateway did not turn into one, named for the
/// note; `None` for an ordinary answer.
pub fn tool_call_text(text: &str, is_tool: &dyn Fn(&str) -> bool) -> Option<String> {
    let prose = outside_code(text);
    if let Some(marker) = MARKERS.iter().find(|marker| prose.contains(**marker)) {
        return Some(format!("`{marker}`"));
    }
    json_call(text, is_tool)
}

/// The note that asks again after a tool call written as text.
pub fn tool_text_note(what: &str) -> String {
    format!(
        "Your last reply wrote a tool call as text ({what}), so no tool ran and nothing was done. If you meant to call a tool, call it through the tools you were given, not in your reply's text. If you are done, answer in plain words."
    )
}

/// The steps the newest plan of this run leaves open; empty when the run recorded no plan.
pub fn open_steps<'a>(
    records: impl DoubleEndedIterator<Item = &'a Value>,
    run_id: &str,
) -> Vec<String> {
    let Some(plan) = records.rev().find(|record| {
        record["event"]["type"] == "plan_updated" && record["runId"].as_str() == Some(run_id)
    }) else {
        return vec![];
    };
    plan["event"]["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|step| step["status"] != "done")
        .filter_map(|step| step["step"].as_str().map(str::to_owned))
        .collect()
}

/// Whether a reply ends by asking the user something, which an open plan may well wait for.
pub fn asks_the_user(text: &str) -> bool {
    text.trim_end().ends_with(['?', '？'])
}

/// Files that only document: a change of them needs no build or test.
fn documentation(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| {
        ["md", "mdx", "txt", "rst", "adoc"]
            .iter()
            .any(|doc| extension.eq_ignore_ascii_case(doc))
    })
}

/// The files this run wrote after its last `run_command` (whatever that command's exit code), in
/// the order they were first written, documentation left out. Empty when every write was checked
/// by a later command, or when the run wrote nothing.
pub fn unverified_writes<'a>(
    records: impl Iterator<Item = &'a Value>,
    run_id: &str,
) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for record in records.filter(|record| record["runId"].as_str() == Some(run_id)) {
        let event = &record["event"];
        if event["type"] != "tool_result" {
            continue;
        }
        let name = event["name"].as_str().unwrap_or_default();
        // A command that ran, whatever its exit code, or one the user declined, is the turn's
        // answer; one that never started (bad arguments, a deny rule, a hook) checked nothing.
        if name == "run_command" {
            let declined = event["content"]["error"]
                .as_str()
                .is_some_and(|error| error.starts_with("The user declined"));
            if event["outcome"] != "not_started" || declined {
                paths.clear();
            }
            continue;
        }
        if event["isError"] == true {
            continue;
        }
        for path in super::tools::read_first::written(name, &event["content"]) {
            if !documentation(path) && !paths.iter().any(|known| known == path) {
                paths.push(path.to_owned());
            }
        }
    }
    paths
}

/// The note that asks a turn to check what it changed before it ends.
pub fn verify_note(paths: &[String]) -> String {
    const LISTED: usize = 5;
    let mut list = paths
        .iter()
        .take(LISTED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > LISTED {
        list.push_str(&format!(", and {} more", paths.len() - LISTED));
    }
    format!(
        "You changed files in this turn and ran no command after your last change ({list}). Run the project's build or tests now: the command the project instructions name, or the one for the build files listed in the environment facts. Fix what fails. If no command can check this change, say so in one sentence and finish."
    )
}

/// The note that asks a turn to go on with its open plan steps.
pub fn open_plan_note(steps: &[String]) -> String {
    let list = steps
        .iter()
        .map(|step| format!("- {step}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Your plan for this turn still has open steps:\n{list}\nGo on with them now. If one waits for the user or is no longer needed, say so in your answer and send update_plan with the steps as they stand."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools(name: &str) -> bool {
        matches!(name, "read_file" | "run_command")
    }

    #[test]
    fn markup_outside_code_is_a_call_written_as_text() {
        let glm = "I'll read it.\n<tool_call>read_file\n<arg_key>path</arg_key>\n<arg_value>a.rs</arg_value>\n</tool_call>";
        assert_eq!(
            tool_call_text(glm, &tools).as_deref(),
            Some("`<tool_call>`")
        );
        assert_eq!(
            tool_call_text(
                "<function=run_command>{\"command\":\"ls\"}</function>",
                &tools
            )
            .as_deref(),
            Some("`<function=`")
        );
        assert!(tool_call_text("<｜tool▁calls▁begin｜><｜tool▁call▁begin｜>x", &tools).is_some());
    }

    #[test]
    fn markup_in_code_and_ordinary_answers_are_not() {
        assert_eq!(
            tool_call_text("GLM writes `<tool_call>` around a call.", &tools),
            None
        );
        assert_eq!(
            tool_call_text(
                "Its format:\n```xml\n<tool_call>read_file</tool_call>\n```\nThat is all.",
                &tools
            ),
            None
        );
        assert_eq!(tool_call_text("Done: the tests pass.", &tools), None);
        assert_eq!(tool_call_text("Use a <div> here.", &tools), None);
    }

    #[test]
    fn a_whole_reply_of_json_naming_a_tool_is_a_call() {
        let bare = r#"{"name": "read_file", "arguments": {"path": "a.rs"}}"#;
        assert_eq!(
            tool_call_text(bare, &tools).as_deref(),
            Some("a JSON call of read_file")
        );
        let fenced = "```json\n{\"name\":\"run_command\",\"parameters\":{\"command\":\"ls\"}}\n```";
        assert_eq!(
            tool_call_text(fenced, &tools).as_deref(),
            Some("a JSON call of run_command")
        );
        // Not a tool of this request, no arguments, or more than the object: an answer.
        assert_eq!(
            tool_call_text(r#"{"name": "deploy", "arguments": {}}"#, &tools),
            None
        );
        assert_eq!(tool_call_text(r#"{"name": "read_file"}"#, &tools), None);
        assert_eq!(
            tool_call_text(
                "The result was {\"name\": \"read_file\", \"arguments\": {}} as sent.",
                &tools
            ),
            None
        );
    }

    #[test]
    fn open_steps_come_from_this_runs_newest_plan() {
        let plan = |run: &str, steps: Value| json!({"runId": run, "event": {"type": "plan_updated", "steps": steps}});
        let records = [
            plan("r1", json!([{"step": "old", "status": "pending"}])),
            plan(
                "r2",
                json!([{"step": "a", "status": "done"}, {"step": "b", "status": "pending"}]),
            ),
            plan(
                "r2",
                json!([{"step": "a", "status": "done"}, {"step": "b", "status": "in_progress"}, {"step": "c", "status": "pending"}]),
            ),
        ];
        assert_eq!(open_steps(records.iter(), "r2"), ["b", "c"]);
        assert_eq!(open_steps(records.iter(), "r1"), ["old"]);
        assert!(open_steps(records.iter(), "r3").is_empty());
        let done = [plan("r4", json!([{"step": "a", "status": "done"}]))];
        assert!(open_steps(done.iter(), "r4").is_empty());
    }

    #[test]
    fn writes_after_the_last_command_of_this_run_are_unverified() {
        let result = |run: &str, name: &str, content: Value, is_error: bool| json!({"runId": run, "event": {"type": "tool_result", "name": name, "content": content, "isError": is_error}});
        let edit = |run: &str, path: &str| {
            result(
                run,
                "edit_file",
                json!({"path": path, "writtenBytes": 3}),
                false,
            )
        };
        let command = |run: &str, exit: i64| {
            result(
                run,
                "run_command",
                json!({"exitCode": exit, "stdout": ""}),
                exit != 0,
            )
        };
        // A write and then a command, failed or not: checked.
        let checked = [edit("r", "/w/a.rs"), command("r", 1)];
        assert!(unverified_writes(checked.iter(), "r").is_empty());
        // A command that never started (bad arguments, a deny rule) checked nothing.
        let mut refused = command("r", 1);
        refused["event"]["outcome"] = json!("not_started");
        let unchecked = [edit("r", "/w/a.rs"), refused];
        assert_eq!(unverified_writes(unchecked.iter(), "r"), ["/w/a.rs"]);
        // One the user declined is the turn's answer: it is not asked to run another.
        let mut declined = command("r", 1);
        declined["event"]["outcome"] = json!("not_started");
        declined["event"]["content"] = json!({"error": "The user declined this tool action."});
        let answered = [edit("r", "/w/a.rs"), declined];
        assert!(unverified_writes(answered.iter(), "r").is_empty());
        // A command and then writes: each file once, in order, a patch's files included.
        let late = [
            command("r", 0),
            edit("r", "/w/a.rs"),
            result(
                "r",
                "apply_patch",
                json!({"status": "applied", "files": [{"path": "/w/b.rs", "writtenBytes": 1}, {"path": "/w/a.rs", "writtenBytes": 1}]}),
                false,
            ),
        ];
        assert_eq!(unverified_writes(late.iter(), "r"), ["/w/a.rs", "/w/b.rs"]);
        // Documentation alone, a failed write and another run's writes need nothing.
        let docs = [
            edit("r", "/w/README.md"),
            edit("r", "C:\\w\\notes.TXT"),
            result("r", "edit_file", json!({"error": "no match"}), true),
            edit("other", "/w/c.rs"),
        ];
        assert!(unverified_writes(docs.iter(), "r").is_empty());
        let note = verify_note(&(1..=7).map(|n| format!("/w/{n}.rs")).collect::<Vec<_>>());
        assert!(
            note.contains("(/w/1.rs, /w/2.rs, /w/3.rs, /w/4.rs, /w/5.rs, and 2 more)"),
            "{note}"
        );
    }

    #[test]
    fn a_reply_that_asks_the_user_is_left_to_wait() {
        assert!(asks_the_user("Which database should I use?\n"));
        assert!(asks_the_user("Devam edeyim mi？"));
        assert!(!asks_the_user("I will now run the tests."));
    }
}
