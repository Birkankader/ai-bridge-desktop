//! Which tool calls of a session's main chain the CLI has started and not yet answered.
//!
//! Ports `trackToolUses` / `hasOpenToolUse` of `backend/src/core/claude-process.ts`. The CLI hands
//! a steering message to the model when the next step begins: as a tool returns. While a tool
//! runs that is soon and the tool must not be killed; while none runs the model is thinking or
//! writing, and the message would wait for that whole response. "Send now" then interrupts the
//! response.

use crate::sessions::js::is_truthy;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

#[derive(Default)]
pub struct ToolUseTracker {
    open: Mutex<HashMap<String, HashSet<String>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl ToolUseTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Follow `tool_use` / `tool_result` pairs on the main chain; a turn's `result` closes them
    /// all. A subagent's own tool calls (`parent_tool_use_id`) and replayed messages do not count.
    pub fn track(&self, session_id: &str, event: &Value) {
        if is_truthy(event.get("parent_tool_use_id")) || is_truthy(event.get("parentToolUseID")) {
            return;
        }
        let kind = event.get("type").and_then(Value::as_str);
        if kind == Some("result") {
            lock(&self.open).remove(session_id);
            return;
        }
        if event.get("isReplay") == Some(&Value::Bool(true))
            || (kind != Some("assistant") && kind != Some("user"))
        {
            return;
        }
        let Some(blocks) = event
            .get("message")
            .and_then(|message| message.get("content"))
            .and_then(Value::as_array)
        else {
            return;
        };
        for block in blocks {
            let block_type = block.get("type").and_then(Value::as_str);
            if kind == Some("assistant") && block_type == Some("tool_use") {
                if let Some(id) = block.get("id").and_then(Value::as_str) {
                    lock(&self.open)
                        .entry(session_id.to_owned())
                        .or_default()
                        .insert(id.to_owned());
                }
            } else if kind == Some("user") && block_type == Some("tool_result") {
                if let Some(id) = block.get("tool_use_id").and_then(Value::as_str) {
                    if let Some(open) = lock(&self.open).get_mut(session_id) {
                        open.remove(id);
                    }
                }
            }
        }
    }

    /// Whether a main-chain tool call is running right now.
    pub fn has_open(&self, session_id: &str) -> bool {
        lock(&self.open)
            .get(session_id)
            .is_some_and(|open| !open.is_empty())
    }

    /// Forget the session (its CLI ended).
    pub fn clear(&self, session_id: &str) {
        lock(&self.open).remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool_use(id: &str) -> Value {
        json!({ "type": "assistant", "message": { "role": "assistant",
            "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": {} }] } })
    }

    fn tool_result(id: &str) -> Value {
        json!({ "type": "user", "message": { "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": id, "content": "ok" }] } })
    }

    #[test]
    fn a_tool_is_open_from_its_use_until_its_result() {
        let tracker = ToolUseTracker::new();
        assert!(!tracker.has_open("s"));
        tracker.track("s", &tool_use("toolu_1"));
        assert!(tracker.has_open("s"));
        tracker.track("s", &tool_result("toolu_1"));
        assert!(!tracker.has_open("s"));
    }

    #[test]
    fn a_subagents_own_tool_calls_do_not_count() {
        let tracker = ToolUseTracker::new();
        tracker.track("s", &tool_use("toolu_1"));
        let mut inner = tool_result("toolu_1");
        inner["parent_tool_use_id"] = json!("toolu_1");
        tracker.track("s", &inner);
        // The subagent's result did not close the main chain's tool.
        assert!(tracker.has_open("s"));
        let mut sub_use = tool_use("toolu_sub");
        sub_use["parentToolUseID"] = json!("toolu_1");
        tracker.track("s", &sub_use);
        tracker.track("s", &tool_result("toolu_1"));
        assert!(!tracker.has_open("s"));
    }

    #[test]
    fn a_turns_result_closes_every_open_tool() {
        let tracker = ToolUseTracker::new();
        tracker.track("s", &tool_use("a"));
        tracker.track("s", &tool_use("b"));
        tracker.track("s", &json!({ "type": "result", "is_error": false }));
        assert!(!tracker.has_open("s"));
    }

    #[test]
    fn a_result_of_a_subagent_turn_does_not_close_the_main_chain() {
        let tracker = ToolUseTracker::new();
        tracker.track("s", &tool_use("a"));
        tracker.track(
            "s",
            &json!({ "type": "result", "parent_tool_use_id": "toolu_x" }),
        );
        assert!(tracker.has_open("s"));
    }

    #[test]
    fn replays_and_other_event_types_are_ignored() {
        let tracker = ToolUseTracker::new();
        let mut replay = tool_use("a");
        replay["isReplay"] = json!(true);
        tracker.track("s", &replay);
        tracker.track("s", &json!({ "type": "system", "message": {} }));
        tracker.track(
            "s",
            &json!({ "type": "assistant", "message": { "content": "text" } }),
        );
        assert!(!tracker.has_open("s"));
    }

    #[test]
    fn sessions_are_kept_apart() {
        let tracker = ToolUseTracker::new();
        tracker.track("one", &tool_use("a"));
        assert!(tracker.has_open("one"));
        assert!(!tracker.has_open("two"));
        tracker.clear("one");
        assert!(!tracker.has_open("one"));
    }
}
