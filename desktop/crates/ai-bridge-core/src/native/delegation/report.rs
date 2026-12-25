//! What a child says about its work. While it works it can leave a short note with
//! `report_progress`: what it is doing now and why, shown on its card of the task board. When it
//! ends, its answer is a report in four sections. A report that lacks one is sent back once, at
//! most twice, with the missing sections named; after that it is taken as it is, so a child that
//! cannot follow the shape still ends. Notes and reports are shown as the child wrote them and grant
//! nothing: the parent reads them as data.

use serde_json::{json, Value};

/// The sections of a final report, in order, with what each one holds.
pub const SECTIONS: [(&str, &str); 4] = [
    (
        "What changed",
        "each file you changed, what you changed in it and why; say so when you changed nothing",
    ),
    (
        "Why this approach",
        "why you chose this way over the others you considered",
    ),
    (
        "How it was verified",
        "every command you ran to check it and its result, copied as it came out; say so when you could not check it",
    ),
    (
        "Risks and open questions",
        "what could still be wrong, what you did not do and what needs a decision",
    ),
];

/// How many times a report with a missing section is sent back.
pub const MAX_REMINDERS: u32 = 2;
pub const MAX_DOING: usize = 300;
pub const MAX_WHY: usize = 600;

/// The tool a child leaves its progress notes with.
pub fn definition() -> Value {
    json!({"type":"function","function":{"name":"report_progress","description":"Tell the user what you are doing now and why, in one short sentence each. It is shown on your card in the Subtasks panel while you work and replaces your previous note. Use it when you start a new part of the task, not after every step. It changes nothing and grants nothing.","parameters":{"type":"object","properties":{"doing":{"type":"string","minLength":1,"maxLength":MAX_DOING},"why":{"type":"string","maxLength":MAX_WHY}},"required":["doing"],"additionalProperties":false}}})
}

/// The note in a `report_progress` call: what the child does, and why when it said so.
pub fn progress(args: &Value) -> Result<(String, Option<String>), String> {
    let doing = args["doing"].as_str().map(str::trim).unwrap_or("");
    let why = args["why"]
        .as_str()
        .map(str::trim)
        .filter(|why| !why.is_empty());
    let length = |text: &str| text.chars().count();
    if doing.is_empty() || length(doing) > MAX_DOING || why.is_some_and(|why| length(why) > MAX_WHY)
    {
        return Err(format!(
            "report_progress needs doing (1 to {MAX_DOING} characters) and an optional why (at most {MAX_WHY})"
        ));
    }
    Ok((doing.to_owned(), why.map(str::to_owned)))
}

/// The part of a child's first message that asks for progress notes and the report's shape.
pub fn instructions() -> String {
    let sections = SECTIONS
        .iter()
        .map(|(name, holds)| format!("## {name}\n{holds}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("\nWhile you work, call report_progress when you start a new part of the task. End with a report under exactly these four headings, in English, in this order:\n{sections}")
}

/// The sections a report does not have. A section is a line that names it, as a Markdown heading,
/// in bold or on its own, in any case and with or without a colon.
pub fn missing(text: &str) -> Vec<&'static str> {
    let headings: Vec<String> = text.lines().map(heading).collect();
    SECTIONS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| {
            let name = name.to_lowercase();
            !headings.iter().any(|line| line.starts_with(&name))
        })
        .collect()
}

fn heading(line: &str) -> String {
    line.trim()
        .trim_start_matches('#')
        .trim()
        .trim_matches('*')
        .trim_matches('_')
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_lowercase()
}

/// The app's request for the sections a report left out.
pub fn reminder(missing: &[&str]) -> String {
    format!(
        "Your report is missing these sections: {}. Reply with the complete report under all four headings ({}), keeping what you already wrote.",
        missing.join(", "),
        SECTIONS.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ")
    )
}

/// The assistant text of a model message, whether it came as one string or as text parts.
pub fn text_of(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = "## What changed\n- a.rs: fixed\n\n**Why this approach:** smallest\n### HOW IT WAS VERIFIED\n`cargo test` ok\nRisks and open questions\nnone";

    #[test]
    fn a_report_has_four_sections_in_any_heading_style() {
        assert!(missing(FULL).is_empty());
        assert_eq!(
            missing("## What changed\nnothing\n## Why this approach\nsimple"),
            ["How it was verified", "Risks and open questions"]
        );
        assert_eq!(missing("").len(), 4);
        // A sentence that only mentions a section is not one.
        assert_eq!(
            missing("I will explain what changed later.").len(),
            4,
            "the name has to open the line"
        );
        let reminder = reminder(&missing("## What changed\nx"));
        assert!(
            reminder.contains("Why this approach, How it was verified, Risks and open questions")
        );
        for (name, _) in SECTIONS {
            assert!(instructions().contains(&format!("## {name}")));
        }
    }

    #[test]
    fn a_progress_note_is_short_and_says_what_and_why() {
        assert_eq!(
            progress(&json!({"doing":" Reading the schema ","why":"The index names come from it"}))
                .unwrap(),
            (
                "Reading the schema".into(),
                Some("The index names come from it".into())
            )
        );
        assert_eq!(
            progress(&json!({"doing":"Testing","why":"  "})).unwrap().1,
            None
        );
        assert!(progress(&json!({"doing":""})).is_err());
        assert!(progress(&json!({"why":"no doing"})).is_err());
        assert!(progress(&json!({"doing":"x".repeat(MAX_DOING + 1)})).is_err());
        assert!(progress(&json!({"doing":"ok","why":"y".repeat(MAX_WHY + 1)})).is_err());
        assert_eq!(definition()["function"]["name"], "report_progress");
    }

    #[test]
    fn the_text_of_a_message_is_read_from_a_string_or_parts() {
        assert_eq!(text_of(&json!({"content":"plain"})), "plain");
        assert_eq!(
            text_of(
                &json!({"content":[{"type":"text","text":"a"},{"type":"image"},{"type":"text","text":"b"}]})
            ),
            "a\nb"
        );
        assert_eq!(text_of(&json!({"content":null})), "");
    }
}
