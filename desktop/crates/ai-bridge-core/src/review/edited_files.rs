//! Tracks which files Claude Code edits, so the host can be told to reload them.
//!
//! Ports `backend/src/core/features/editedFileTracker.ts` and its tests.
//!
//! Why this exists: the Claude CLI writes files to disk directly (after a permission is granted, or
//! automatically in acceptEdits/bypass modes). The app never goes through an editor to perform the
//! write, so an editor learns about the change only through its own filesystem watcher. On Windows
//! that watcher is unreliable, leaving open editor tabs showing stale content (issue #72). To work
//! around it we detect completed edit tools in the CLI stream and explicitly ask the host to refresh
//! the affected paths ([`crate::Host::refresh_files`], a genuine no-op on the desktop, which has no
//! editor buffers of its own).
//!
//! Timing matters: an `assistant` event only announces the *intent* to edit - in ask-before-edit mode
//! the file is not written until the user approves and the matching `tool_result` comes back. So we
//! record edit targets when the `tool_use` is seen, but only emit a refresh once the corresponding
//! successful `tool_result` arrives (= the write has actually happened on disk).

use super::permission_rules::FILE_EDIT_TOOLS;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditTarget {
    pub tool_use_id: String,
    pub file_path: String,
}

/// The content blocks of an event's message, whatever the event is.
fn content_blocks(event: &Value) -> &[Value] {
    event
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Pulls the editable file targets out of an `assistant` event's `tool_use` blocks. Non-assistant
/// events, non-editing tools, and `tool_use` without a path yield nothing.
pub fn extract_edit_targets(event: &Value) -> Vec<EditTarget> {
    if event.get("type").and_then(Value::as_str) != Some("assistant") {
        return Vec::new();
    }

    let mut targets = Vec::new();
    for block in content_blocks(event) {
        if block.get("type").and_then(Value::as_str) != Some("tool_use") {
            continue;
        }
        let Some(name) = block.get("name").and_then(Value::as_str) else {
            continue;
        };
        if !FILE_EDIT_TOOLS.contains(&name) {
            continue;
        }

        let input = block.get("input");
        // Edit/Write/MultiEdit use `file_path`; NotebookEdit uses `notebook_path`. Only an absent
        // or null `file_path` falls through (`??`).
        let raw_path = match input.and_then(|input| input.get("file_path")) {
            None | Some(Value::Null) => input.and_then(|input| input.get("notebook_path")),
            other => other,
        };
        let tool_use_id = block.get("id").and_then(Value::as_str);
        if let (Some(file_path), Some(tool_use_id)) =
            (raw_path.and_then(Value::as_str), tool_use_id)
        {
            if !file_path.is_empty() {
                targets.push(EditTarget {
                    tool_use_id: tool_use_id.to_owned(),
                    file_path: file_path.to_owned(),
                });
            }
        }
    }
    targets
}

/// The `tool_use_id`s of successful `tool_result` blocks in a `user` event. A missing `is_error` is
/// treated as success (the CLI omits it on success).
pub fn extract_succeeded_tool_use_ids(event: &Value) -> Vec<String> {
    tool_results(event)
        .into_iter()
        .filter(|(_, succeeded)| *succeeded)
        .map(|(id, _)| id)
        .collect()
}

/// Every `tool_result` of a `user` event as `(tool_use_id, succeeded)`.
fn tool_results(event: &Value) -> Vec<(String, bool)> {
    if event.get("type").and_then(Value::as_str) != Some("user") {
        return Vec::new();
    }
    content_blocks(event)
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
        .filter_map(|block| {
            let id = block
                .get("tool_use_id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())?;
            Some((
                id.to_owned(),
                block.get("is_error") != Some(&Value::Bool(true)),
            ))
        })
        .collect()
}

/// Stateful bridge between edit announcements and edit completions.
///
/// Feed every CLI stream event to both [`EditedFileTracker::record_edits`] and
/// [`EditedFileTracker::collect_refresh_paths`]; the latter returns the deduplicated file paths that
/// just finished writing and should be refreshed in the host.
#[derive(Default)]
pub struct EditedFileTracker {
    /// `tool_use_id` to file path, for edits announced but not yet completed.
    pending: Mutex<HashMap<String, String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl EditedFileTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record edit intents from an `assistant` event. No-op for other events.
    pub fn record_edits(&self, event: &Value) {
        let targets = extract_edit_targets(event);
        if targets.is_empty() {
            return;
        }
        let mut pending = lock(&self.pending);
        for target in targets {
            pending.insert(target.tool_use_id, target.file_path);
        }
    }

    /// Given a `user` event, the file paths whose edits just succeeded. Consumed entries are removed
    /// so a path is never emitted twice, and the result is deduplicated (two edits to one file
    /// refresh it once).
    ///
    /// An edit that FAILED is forgotten as well - it will not be written, and its `tool_use_id` gets
    /// exactly one result - which the Node tracker left in its map for good.
    pub fn collect_refresh_paths(&self, event: &Value) -> Vec<String> {
        let results = tool_results(event);
        if results.is_empty() {
            return Vec::new();
        }
        let mut pending = lock(&self.pending);
        let mut paths = Vec::new();
        let mut seen = HashSet::new();
        for (tool_use_id, succeeded) in results {
            let Some(file_path) = pending.remove(&tool_use_id) else {
                continue;
            };
            if succeeded && seen.insert(file_path.clone()) {
                paths.push(file_path);
            }
        }
        paths
    }

    /// How many announced edits have not completed yet.
    pub fn pending_len(&self) -> usize {
        lock(&self.pending).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A stream-json `assistant` event carrying `tool_use` blocks.
    fn assistant_event(blocks: Value) -> Value {
        json!({ "type": "assistant", "message": { "role": "assistant", "content": blocks },
            "session_id": "sess-1" })
    }

    /// A stream-json `user` event carrying `tool_result` blocks.
    fn user_event(blocks: Value) -> Value {
        json!({ "type": "user", "message": { "role": "user", "content": blocks },
            "session_id": "sess-1" })
    }

    fn target(id: &str, path: &str) -> EditTarget {
        EditTarget {
            tool_use_id: id.into(),
            file_path: path.into(),
        }
    }

    mod targets {
        use super::*;

        #[test]
        fn extracts_file_path_from_an_edit_tool_use() {
            let event = assistant_event(json!([{ "type": "tool_use", "id": "tu-1", "name": "Edit",
                "input": { "file_path": "/repo/a.ts", "old_string": "x", "new_string": "y" } }]));
            assert_eq!(extract_edit_targets(&event), [target("tu-1", "/repo/a.ts")]);
        }

        #[test]
        fn extracts_file_path_from_write_and_multi_edit_tools() {
            let event = assistant_event(json!([
                { "type": "tool_use", "id": "tu-w", "name": "Write",
                    "input": { "file_path": "/repo/new.ts", "content": "hi" } },
                { "type": "tool_use", "id": "tu-m", "name": "MultiEdit",
                    "input": { "file_path": "/repo/multi.ts", "edits": [] } }
            ]));
            assert_eq!(
                extract_edit_targets(&event),
                [
                    target("tu-w", "/repo/new.ts"),
                    target("tu-m", "/repo/multi.ts")
                ]
            );
        }

        #[test]
        fn extracts_notebook_path_from_a_notebook_edit_tool() {
            let event = assistant_event(json!([{ "type": "tool_use", "id": "tu-nb",
                "name": "NotebookEdit",
                "input": { "notebook_path": "/repo/nb.ipynb", "new_source": "print(1)" } }]));
            assert_eq!(
                extract_edit_targets(&event),
                [target("tu-nb", "/repo/nb.ipynb")]
            );
        }

        #[test]
        fn ignores_non_editing_tools_like_read_and_bash() {
            let event = assistant_event(json!([
                { "type": "tool_use", "id": "tu-r", "name": "Read", "input": { "file_path": "/repo/a.ts" } },
                { "type": "tool_use", "id": "tu-b", "name": "Bash", "input": { "command": "ls" } }
            ]));
            assert!(extract_edit_targets(&event).is_empty());
        }

        #[test]
        fn ignores_text_blocks_and_tool_use_without_a_path() {
            let event = assistant_event(json!([
                { "type": "text", "text": "editing now" },
                { "type": "tool_use", "id": "tu-x", "name": "Edit", "input": {} },
                { "type": "tool_use", "id": "tu-y", "name": "Edit" },
                { "type": "tool_use", "name": "Edit", "input": { "file_path": "/repo/no-id.ts" } }
            ]));
            assert!(extract_edit_targets(&event).is_empty());
        }

        #[test]
        fn returns_empty_for_non_assistant_events() {
            assert!(extract_edit_targets(&user_event(json!([]))).is_empty());
            assert!(extract_edit_targets(&json!({ "type": "result" })).is_empty());
            assert!(extract_edit_targets(&json!({})).is_empty());
        }
    }

    mod results {
        use super::*;

        #[test]
        fn returns_tool_use_ids_of_successful_tool_result_blocks() {
            let event = user_event(json!([
                { "type": "tool_result", "tool_use_id": "tu-1", "content": "ok", "is_error": false }
            ]));
            assert_eq!(extract_succeeded_tool_use_ids(&event), ["tu-1"]);
        }

        #[test]
        fn treats_a_missing_is_error_as_success() {
            let event = user_event(json!([
                { "type": "tool_result", "tool_use_id": "tu-2", "content": "ok" }
            ]));
            assert_eq!(extract_succeeded_tool_use_ids(&event), ["tu-2"]);
        }

        #[test]
        fn excludes_errored_tool_result_blocks() {
            let event = user_event(json!([
                { "type": "tool_result", "tool_use_id": "tu-err", "content": "boom", "is_error": true },
                { "type": "tool_result", "tool_use_id": "tu-ok", "content": "ok", "is_error": false }
            ]));
            assert_eq!(extract_succeeded_tool_use_ids(&event), ["tu-ok"]);
        }

        #[test]
        fn returns_empty_for_non_user_events() {
            assert!(extract_succeeded_tool_use_ids(&assistant_event(json!([]))).is_empty());
            assert!(extract_succeeded_tool_use_ids(&json!({})).is_empty());
        }
    }

    mod tracker {
        use super::*;

        fn announce(tracker: &EditedFileTracker, id: &str, tool: &str, path: &str) {
            tracker.record_edits(&assistant_event(json!([{ "type": "tool_use", "id": id,
                "name": tool, "input": { "file_path": path } }])));
        }

        fn result(id: &str, is_error: bool) -> Value {
            user_event(json!([{ "type": "tool_result", "tool_use_id": id,
                "content": "ok", "is_error": is_error }]))
        }

        #[test]
        fn returns_a_path_only_after_the_matching_tool_result_succeeds() {
            let tracker = EditedFileTracker::new();

            // The assistant announces the edit - the file is not written yet (default/ask mode).
            announce(&tracker, "tu-1", "Edit", "/repo/a.ts");
            // No refresh until the tool actually completes.
            assert!(tracker
                .collect_refresh_paths(&assistant_event(json!([])))
                .is_empty());

            // The tool_result arrives: the file is now on disk.
            assert_eq!(
                tracker.collect_refresh_paths(&result("tu-1", false)),
                ["/repo/a.ts"]
            );
        }

        #[test]
        fn does_not_refresh_when_the_edit_failed() {
            let tracker = EditedFileTracker::new();
            announce(&tracker, "tu-1", "Edit", "/repo/a.ts");
            assert!(tracker
                .collect_refresh_paths(&result("tu-1", true))
                .is_empty());
        }

        #[test]
        fn forgets_an_edit_that_failed_rather_than_keeping_it_for_good() {
            let tracker = EditedFileTracker::new();
            announce(&tracker, "tu-1", "Edit", "/repo/a.ts");
            assert_eq!(tracker.pending_len(), 1);
            tracker.collect_refresh_paths(&result("tu-1", true));
            assert_eq!(tracker.pending_len(), 0);
        }

        #[test]
        fn does_not_yield_the_same_tool_use_twice() {
            let tracker = EditedFileTracker::new();
            announce(&tracker, "tu-1", "Write", "/repo/a.ts");
            let event = result("tu-1", false);
            assert_eq!(tracker.collect_refresh_paths(&event), ["/repo/a.ts"]);
            // A duplicated result event must not re-emit the path.
            assert!(tracker.collect_refresh_paths(&event).is_empty());
        }

        #[test]
        fn deduplicates_repeated_paths_within_one_result_event() {
            let tracker = EditedFileTracker::new();
            tracker.record_edits(&assistant_event(json!([
                { "type": "tool_use", "id": "tu-1", "name": "Edit",
                    "input": { "file_path": "/repo/a.ts", "old_string": "x", "new_string": "y" } },
                { "type": "tool_use", "id": "tu-2", "name": "Edit",
                    "input": { "file_path": "/repo/a.ts", "old_string": "y", "new_string": "z" } }
            ])));
            let paths = tracker.collect_refresh_paths(&user_event(json!([
                { "type": "tool_result", "tool_use_id": "tu-1", "content": "ok", "is_error": false },
                { "type": "tool_result", "tool_use_id": "tu-2", "content": "ok", "is_error": false }
            ])));
            assert_eq!(paths, ["/repo/a.ts"]);
        }

        #[test]
        fn ignores_tool_results_for_unknown_tool_use_ids() {
            let tracker = EditedFileTracker::new();
            assert!(tracker
                .collect_refresh_paths(&result("never-seen", false))
                .is_empty());
        }

        #[test]
        fn keeps_separate_files_apart_in_the_order_their_results_arrive() {
            let tracker = EditedFileTracker::new();
            announce(&tracker, "tu-1", "Edit", "/repo/a.ts");
            announce(&tracker, "tu-2", "NotebookEdit", "/repo/b.ipynb");
            let paths = tracker.collect_refresh_paths(&user_event(json!([
                { "type": "tool_result", "tool_use_id": "tu-2", "content": "ok" },
                { "type": "tool_result", "tool_use_id": "tu-1", "content": "ok" }
            ])));
            assert_eq!(paths, ["/repo/b.ipynb", "/repo/a.ts"]);
        }
    }
}
