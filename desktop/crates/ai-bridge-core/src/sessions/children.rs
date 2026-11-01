//! The child chats of a conversation on the external runtimes, for the session rail.
//!
//! Each runtime keeps them in its own place, so each row names how it opens (`kind`):
//!
//! - `claude`: the CLI writes every subagent to `<session id>/subagents/agent-<id>.jsonl` next to
//!   the session. The `agent-<id>.meta.json` beside it has a description and whether it finished;
//!   it is not a documented file, so a missing or changed one only costs the row its nicer title.
//! - `acp`: an ACP harness reports a subagent as a tool call of the parent and no session of its
//!   own, so its row is that call: what it was asked and what it answered.
//!
//! The built-in runtime's children are real sessions, listed by `NativeRuntime::child_sessions`.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

const MAX_TITLE: usize = 120;
/// How far into a subagent transcript its first prompt is looked for.
const HEAD_BYTES: u64 = 64 * 1024;
/// A row carries this much of an ACP subagent's answer.
const MAX_RESULT: usize = 16 * 1024;
/// A subagent whose transcript moved this recently, with no finished mark, counts as running.
const RUNNING_WINDOW: Duration = Duration::from_secs(30);

fn subagents_dir(sessions_path: &Path, session_id: &str) -> std::path::PathBuf {
    sessions_path.join(session_id).join("subagents")
}

fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    line.chars().take(MAX_TITLE).collect()
}

fn agent_id_of(file_name: &str) -> Option<&str> {
    file_name
        .strip_prefix("agent-")?
        .strip_suffix(".jsonl")
        .filter(|id| !id.is_empty())
}

/// How many subagents the CLI recorded for this session: one directory read, for the session list.
pub fn count_claude_children(sessions_path: &Path, session_id: &str) -> usize {
    std::fs::read_dir(subagents_dir(sessions_path, session_id))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| agent_id_of(&entry.file_name().to_string_lossy()).is_some())
                .count()
        })
        .unwrap_or(0)
}

/// The first thing the subagent was asked, from the head of its transcript.
fn first_prompt(file: &Path) -> Option<String> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(file)
        .ok()?
        .take(HEAD_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    let text = String::from_utf8_lossy(&head);
    for line in text.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let content = &entry["message"]["content"];
        if entry["message"]["role"] == "user" {
            if let Some(text) = content.as_str() {
                return Some(text.to_owned());
            }
            if let Some(text) = content
                .as_array()
                .and_then(|blocks| blocks.iter().find_map(|block| block["text"].as_str()))
            {
                return Some(text.to_owned());
            }
        }
        // A forked subagent starts from the call that launched it.
        if let Some(blocks) = content.as_array() {
            if let Some(description) = blocks
                .iter()
                .find_map(|block| block["input"]["description"].as_str())
            {
                return Some(description.to_owned());
            }
        }
    }
    None
}

fn iso(time: SystemTime) -> Option<String> {
    let millis = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some(crate::time::iso_from_millis(i64::try_from(millis).ok()?))
}

/// Every subagent the CLI recorded for this session, oldest first.
pub fn claude_children(sessions_path: &Path, session_id: &str) -> Vec<Value> {
    let dir = subagents_dir(sessions_path, session_id);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(agent_id) = agent_id_of(&name) else {
            continue;
        };
        let meta = std::fs::read(dir.join(format!("agent-{agent_id}.meta.json")))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .unwrap_or(Value::Null);
        let metadata = entry.metadata().ok();
        let modified = metadata.as_ref().and_then(|m| m.modified().ok());
        let created = metadata
            .as_ref()
            .and_then(|m| m.created().ok())
            .or(modified);
        let title = meta["description"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| first_prompt(&entry.path()))
            .map(|text| title_of(&text))
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| agent_id.to_owned());
        let moving = modified
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age < RUNNING_WINDOW);
        let running = meta["finished"] != true && moving;
        rows.push((
            created,
            json!({
                "id": agent_id,
                "kind": "claude",
                "parentSessionId": session_id,
                "title": title,
                "status": if running { "running" } else { "completed" },
                "agentId": agent_id,
                "agentType": meta["agentType"],
                "transcriptDir": dir,
                "createdAt": created.and_then(iso),
                "updatedAt": modified.and_then(iso),
            }),
        ));
    }
    rows.sort_by_key(|(created, _)| *created);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// Whether a harness tool call starts a subagent. Harnesses name the tool differently, and the
/// `subagent_type` argument is what the one tool that has it always takes.
fn starts_subagent(name: &str, input: &Value) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "task" | "agent" | "subagent" | "delegate" | "delegate_task" | "spawn_agent"
    ) || input.get("subagent_type").is_some()
}

fn result_text(content: &Value) -> String {
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    let mut end = text.len().min(MAX_RESULT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The subagent calls in one harness transcript, in the order they were made.
pub fn harness_children(transcript: &str, session_id: &str) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut index = HashMap::new();
    for line in transcript.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(blocks) = entry["message"]["content"].as_array() else {
            continue;
        };
        for block in blocks {
            match block["type"].as_str() {
                Some("tool_use")
                    if block["name"]
                        .as_str()
                        .is_some_and(|name| starts_subagent(name, &block["input"])) =>
                {
                    let Some(id) = block["id"].as_str() else {
                        continue;
                    };
                    let input = &block["input"];
                    let prompt = input["prompt"].as_str().unwrap_or("");
                    let title = input["description"]
                        .as_str()
                        .or_else(|| input["title"].as_str())
                        .unwrap_or(prompt);
                    index.insert(id.to_owned(), rows.len());
                    rows.push(json!({
                        "id": id,
                        "kind": "acp",
                        "parentSessionId": session_id,
                        "title": if title.trim().is_empty() { block["name"].as_str().unwrap_or("").to_owned() } else { title_of(title) },
                        "status": "running",
                        "prompt": prompt,
                        "createdAt": entry["timestamp"],
                        "updatedAt": entry["timestamp"],
                    }));
                }
                Some("tool_result") => {
                    let row = block["tool_use_id"]
                        .as_str()
                        .and_then(|id| index.get(id))
                        .and_then(|at| rows.get_mut(*at));
                    if let Some(row) = row {
                        row["status"] = json!(if block["is_error"] == true {
                            "failed"
                        } else {
                            "completed"
                        });
                        row["result"] = json!(result_text(&block["content"]));
                        row["updatedAt"] = entry["timestamp"].clone();
                    }
                }
                _ => {}
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jsonl(entries: &[Value]) -> String {
        entries
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_harness_subagent_is_its_tool_call_with_prompt_and_answer() {
        let transcript = jsonl(&[
            json!({"type":"assistant","timestamp":"t1","message":{"role":"assistant","content":[
                {"type":"tool_use","id":"read-1","name":"read","input":{"path":"a"}},
                {"type":"tool_use","id":"sub-1","name":"task","input":{"description":"Write tests\nfor it","prompt":"Write the tests"}},
                {"type":"tool_use","id":"sub-2","name":"mystery","input":{"subagent_type":"explore","prompt":"Look around"}},
                {"type":"tool_use","id":"sub-3","name":"Agent","input":{"prompt":"Still going"}}
            ]}}),
            json!({"type":"user","timestamp":"t2","message":{"role":"user","content":[
                {"type":"tool_result","tool_use_id":"read-1","content":"file"},
                {"type":"tool_result","tool_use_id":"sub-1","content":[{"type":"text","text":"Done"}]},
                {"type":"tool_result","tool_use_id":"sub-2","content":"Nope","is_error":true}
            ]}}),
            json!("not an entry"),
        ]);
        let rows = harness_children(&transcript, "parent");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["id"], "sub-1");
        assert_eq!(rows[0]["kind"], "acp");
        assert_eq!(rows[0]["title"], "Write tests");
        assert_eq!(rows[0]["status"], "completed");
        assert_eq!(rows[0]["result"], "Done");
        assert_eq!(rows[0]["updatedAt"], "t2");
        assert_eq!(rows[1]["title"], "Look around");
        assert_eq!(rows[1]["status"], "failed");
        assert_eq!(rows[2]["status"], "running");
        assert!(rows[2].get("result").is_none());
    }

    #[test]
    fn a_claude_subagent_is_named_by_its_meta_or_its_first_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let agents = dir.path().join("s1").join("subagents");
        std::fs::create_dir_all(agents.join("workflows")).unwrap();
        std::fs::write(
            agents.join("agent-a1.jsonl"),
            jsonl(&[json!({"message":{"role":"user","content":"Review the diff\nthoroughly"}})]),
        )
        .unwrap();
        std::fs::write(
            agents.join("agent-a2.jsonl"),
            jsonl(&[json!({"message":{"role":"user","content":"ignored"}})]),
        )
        .unwrap();
        std::fs::write(
            agents.join("agent-a2.meta.json"),
            json!({"description":"Run the tests","agentType":"tester","finished":true}).to_string(),
        )
        .unwrap();
        std::fs::write(agents.join("agent-a3.jsonl"), "{\"incomple").unwrap();
        std::fs::write(agents.join("agent-a3.meta.json"), "{broken").unwrap();
        std::fs::write(agents.join("agent-a3.prefix.json"), "{}").unwrap();
        assert_eq!(count_claude_children(dir.path(), "s1"), 3);
        assert_eq!(count_claude_children(dir.path(), "missing"), 0);
        let rows = claude_children(dir.path(), "s1");
        let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(row("a1")["title"], "Review the diff");
        assert_eq!(row("a1")["kind"], "claude");
        assert_eq!(row("a2")["title"], "Run the tests");
        assert_eq!(row("a2")["agentType"], "tester");
        assert_eq!(row("a2")["status"], "completed");
        // The agent's own transcript was written a moment ago and has no finished mark.
        assert_eq!(row("a1")["status"], "running");
        // Nothing readable: the row still exists, under its id.
        assert_eq!(row("a3")["title"], "a3");
        assert_eq!(row("a1")["transcriptDir"], json!(agents));
        assert!(claude_children(dir.path(), "missing").is_empty());
    }
}
