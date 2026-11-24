//! A note when the model keeps making the same tool calls and getting the same answers.
//!
//! A model that has lost its way can call one tool with the same arguments again and again, or go
//! round two or three calls, and get the same results every time. A turn runs until the user stops
//! it, so nothing else ends that. When a call, or a cycle of up to three calls, has come back three
//! times in a row with the same arguments and the same results, the app writes one `repeated_calls`
//! record before the next request. The provider view turns it into a note at that place, so every
//! later request carries the same note at the same place and the provider's cache holds; the
//! transcript shows it as one quiet line. The turn is never stopped or paused: the note says what
//! happened and what to do instead. Another note is due only after three more repetitions since the
//! last one, and a message the user sent into the running turn starts the count again.
//!
//! What counts as the same: the tool's name, its arguments as the model sent them (with the keys of
//! a JSON object sorted), and the result as the model reads it (`tools::tool_text`), so the saved
//! output path a command gets every time does not hide a repeat.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub(super) const KIND: &str = "repeated_calls";
/// How many times in a row a call or a cycle comes back before the note.
const TIMES: usize = 3;
/// The longest cycle looked for: one call, two calls in turn, or three.
const LONGEST_CYCLE: usize = 3;

struct Step<'a> {
    id: &'a str,
    name: &'a str,
    arguments: &'a Value,
    content: &'a Value,
}

impl Step<'_> {
    /// What makes two steps the same: the name, the arguments and the result the model read.
    fn key(&self) -> [u8; 32] {
        let arguments = arguments(self.arguments);
        let result = super::tools::tool_text(self.content);
        let mut hasher = Sha256::new();
        for part in [
            self.name.as_bytes(),
            arguments.as_bytes(),
            result.as_bytes(),
        ] {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
        hasher.finalize().into()
    }
}

/// What this run did, in order, and from where it may count.
struct Seen<'a> {
    steps: Vec<Step<'a>>,
    /// Where the steps that may count start: after the last note or the last steer message.
    floor: usize,
    notices: u64,
}

/// The value with the keys of every object sorted, so the same arguments in another order are the
/// same arguments.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut keys = object.keys().collect::<Vec<_>>();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|key| (key.clone(), canonical(&object[key])))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// The arguments of a call as one string, the same for the same arguments sent in another order.
pub(super) fn arguments(raw: &Value) -> String {
    match raw.as_str() {
        Some(text) => serde_json::from_str::<Value>(text)
            .map(|value| canonical(&value).to_string())
            .unwrap_or_else(|_| text.to_owned()),
        None => canonical(raw).to_string(),
    }
}

fn seen<'a>(records: &'a [Value], run: &str) -> Seen<'a> {
    // The run's own records start at its `turn_started`; a chat that ran for days is not read
    // from its first record on every request.
    let start = records
        .iter()
        .rposition(|record| record["runId"] == run && record["event"]["type"] == "turn_started")
        .unwrap_or(0);
    let mut calls: HashMap<&'a str, (&'a str, &'a Value)> = HashMap::new();
    let mut seen = Seen {
        steps: vec![],
        floor: 0,
        notices: 0,
    };
    for record in records[start..]
        .iter()
        .filter(|record| record["runId"] == run)
    {
        let event = &record["event"];
        match event["type"].as_str() {
            Some("provider_message") => {
                for call in event["message"]["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let (Some(id), Some(name)) =
                        (call["id"].as_str(), call["function"]["name"].as_str())
                    {
                        calls.insert(id, (name, &call["function"]["arguments"]));
                    }
                }
            }
            Some("tool_result") => {
                let Some((id, &(name, arguments))) = event["toolCallId"]
                    .as_str()
                    .and_then(|id| calls.get(id).map(|call| (id, call)))
                else {
                    continue;
                };
                seen.steps.push(Step {
                    id,
                    name,
                    arguments,
                    content: &event["content"],
                });
            }
            Some(KIND) => {
                seen.floor = seen.steps.len();
                seen.notices += 1;
            }
            // The user said something into the running turn: what comes after answers that.
            Some("steer_message") => seen.floor = seen.steps.len(),
            _ => {}
        }
    }
    seen
}

/// The `repeated_calls` event due before this run's next request, or `None`.
pub(super) fn due(records: &[Value], run: &str) -> Option<Value> {
    let seen = seen(records, run);
    let tail = &seen.steps[seen.floor..];
    // Only the steps the longest cycle reaches are compared, so a turn that ran for days hashes
    // nine results before a request, not every result it ever had.
    let tail = &tail[tail.len().saturating_sub(LONGEST_CYCLE * TIMES)..];
    let keys = tail.iter().map(Step::key).collect::<Vec<_>>();
    (1..=LONGEST_CYCLE).find_map(|cycle| {
        let from = keys.len().checked_sub(cycle * TIMES)?;
        let window = &keys[from..];
        window
            .iter()
            .enumerate()
            .all(|(index, key)| *key == window[index % cycle])
            .then(|| {
                let steps = &tail[from..];
                json!({
                    "type": KIND,
                    "names": steps[..cycle].iter().map(|step| step.name).collect::<Vec<_>>(),
                    "times": TIMES,
                    "toolCallIds": steps.iter().map(|step| step.id).collect::<Vec<_>>(),
                    "notice": seen.notices + 1,
                })
            })
    })
}

/// The note the model reads at the place of a `repeated_calls` record.
pub(super) fn text(event: &Value) -> String {
    let names = event["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    let times = event["times"].as_u64().unwrap_or(TIMES as u64);
    let what = match names.as_slice() {
        [name] => format!("the same {name} call"),
        _ => format!(
            "the same cycle of {} calls ({})",
            names.len(),
            names.join(", then ")
        ),
    };
    let again = match event["notice"].as_u64() {
        Some(notice) if notice > 1 => {
            format!(" This is note {notice} about repeated calls in this turn.")
        }
        _ => String::new(),
    };
    format!(
        "A note from the app, not the user's words: your last tool calls repeated {what} {times} times in a row, with the same arguments and the same results each time. Calling them again unchanged will return the same thing. Work with what they returned, change the arguments or the approach, or, if you are blocked, stop and say what blocks you.{again}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run's records for calls answered in order: each item is (name, arguments, result).
    fn run(calls: &[(&str, &str, &str)]) -> Vec<Value> {
        let mut records = vec![json!({"runId":"r","event":{"type":"turn_started","content":"go"}})];
        for (index, (name, args, result)) in calls.iter().enumerate() {
            let id = format!("c{index}");
            records.push(json!({"runId":"r","event":{"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":args}}]}}}));
            records.push(json!({"runId":"r","event":{"type":"tool_result","toolCallId":id,"name":name,"content":{"content":result}}}));
        }
        records
    }

    const READ: (&str, &str, &str) = ("read_file", r#"{"path":"a.rs"}"#, "fn a() {}");

    #[test]
    fn the_same_call_with_the_same_result_three_times_is_noted() {
        assert!(due(&run(&[READ, READ]), "r").is_none());
        let event = due(&run(&[READ, READ, READ]), "r").unwrap();
        assert_eq!(event["type"], KIND);
        assert_eq!(event["names"], json!(["read_file"]));
        assert_eq!(event["toolCallIds"], json!(["c0", "c1", "c2"]));
        assert_eq!(event["notice"], 1);
        let note = text(&event);
        assert!(
            note.contains("the same read_file call 3 times in a row"),
            "{note}"
        );
        // Another chat's run is not this one.
        assert!(due(&run(&[READ, READ, READ]), "other").is_none());
    }

    #[test]
    fn arguments_in_another_order_are_the_same_and_another_result_is_not() {
        let reordered = ("read_file", r#"{"offset":1,"path":"a.rs"}"#, "x");
        let same = ("read_file", r#"{ "path": "a.rs", "offset": 1 }"#, "x");
        assert!(due(&run(&[reordered, same, reordered]), "r").is_some());
        // The file changed between reads: that is not a loop.
        let changed = ("read_file", r#"{"path":"a.rs"}"#, "fn a() { 1 }");
        assert!(due(&run(&[READ, changed, READ]), "r").is_none());
        // Different arguments are different calls.
        let other = ("read_file", r#"{"path":"b.rs"}"#, "fn a() {}");
        assert!(due(&run(&[READ, other, READ]), "r").is_none());
    }

    #[test]
    fn a_cycle_of_two_or_three_calls_is_noted_once_it_came_round_three_times() {
        let test = ("run_command", r#"{"command":"cargo test"}"#, "failed");
        let edit = (
            "edit_file",
            r#"{"path":"a.rs","old":"x","new":"y"}"#,
            "no match",
        );
        assert!(due(&run(&[READ, test, READ, test, READ]), "r").is_none());
        let event = due(&run(&[READ, test, READ, test, READ, test]), "r").unwrap();
        assert_eq!(event["names"], json!(["read_file", "run_command"]));
        assert!(text(&event).contains("the same cycle of 2 calls (read_file, then run_command)"));
        let three = [READ, edit, test, READ, edit, test, READ, edit, test];
        assert_eq!(
            due(&run(&three), "r").unwrap()["names"],
            json!(["read_file", "edit_file", "run_command"])
        );
    }

    #[test]
    fn after_a_note_three_more_repetitions_are_needed_and_the_user_starts_the_count_again() {
        let mut records = run(&[READ, READ, READ]);
        records.push(json!({"runId":"r","event":due(&records, "r").unwrap()}));
        assert!(due(&records, "r").is_none());
        let more = |records: &mut Vec<Value>, from: usize, count: usize| {
            for index in from..from + count {
                let id = format!("m{index}");
                records.push(json!({"runId":"r","event":{"type":"provider_message","message":{"tool_calls":[{"id":id,"function":{"name":READ.0,"arguments":READ.1}}]}}}));
                records.push(json!({"runId":"r","event":{"type":"tool_result","toolCallId":id,"content":{"content":READ.2}}}));
            }
        };
        more(&mut records, 0, 2);
        assert!(due(&records, "r").is_none());
        more(&mut records, 2, 1);
        let second = due(&records, "r").unwrap();
        assert_eq!(second["notice"], 2);
        assert!(text(&second).contains("This is note 2"));

        records.push(json!({"runId":"r","event":second}));
        more(&mut records, 3, 2);
        records.push(
            json!({"runId":"r","event":{"type":"steer_message","content":"try the other file"}}),
        );
        more(&mut records, 5, 2);
        assert!(
            due(&records, "r").is_none(),
            "the user's word starts the count again"
        );
    }

    #[test]
    fn a_new_turn_starts_with_nothing_counted() {
        let mut records = run(&[READ, READ]);
        records.push(json!({"runId":"r","event":{"type":"turn_ended","status":"completed"}}));
        let mut next = run(&[READ]);
        for record in &mut next {
            record["runId"] = json!("r2");
        }
        records.extend(next);
        assert!(due(&records, "r2").is_none());
    }
}
