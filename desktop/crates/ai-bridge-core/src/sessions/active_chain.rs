//! The active conversation chain of a transcript.
//!
//! Ports `backend/src/core/features/activeChain.ts` and `activeChain.test.ts`. A transcript holds
//! every branch the CLI ever wrote (a rewind leaves the old one behind); the entries linked by
//! `uuid`/`parentUuid` form a tree and this keeps the paths from each leaf back to the root.
//!
//! The filter may send fewer entries, it may not edit what an entry is (CLAUDE.md "Original Data
//! Preservation"): an entry without a `uuid` is not a member of the chain at all, so it is kept
//! whatever its type. Deciding by type instead dropped every type nobody had thought to list -
//! `queue-operation` (how a message typed mid-turn survives a reload, #220) and
//! `file-history-snapshot` (what says a message can be rewound to, #356) among them.

use super::js::uuid_of;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn parent_uuid_of(entry: &Value) -> Option<&str> {
    entry
        .get("parentUuid")
        .and_then(Value::as_str)
        .filter(|uuid| !uuid.is_empty())
}

/// The messages that belong to an active chain, in their original order.
pub fn filter_active_chain(messages: Vec<Value>) -> Vec<Value> {
    if messages.is_empty() {
        return messages;
    }

    // uuid -> message; a later entry with the same uuid replaces an earlier one.
    let mut by_uuid: HashMap<&str, usize> = HashMap::new();
    for (index, message) in messages.iter().enumerate() {
        if let Some(uuid) = uuid_of(message) {
            by_uuid.insert(uuid, index);
        }
    }

    // A parent is every uuid some message names as its parent.
    let mut has_child: HashSet<&str> = HashSet::new();
    for message in &messages {
        if let Some(parent) = parent_uuid_of(message).filter(|p| by_uuid.contains_key(p)) {
            has_child.insert(parent);
        }
    }

    // Trace each leaf back to the root, collecting the uuids on the way. Tracing from a message is
    // fully determined by that message, so one that was already traced is not walked again: the
    // walk stays linear and a cycle in damaged data cannot loop.
    let mut traced = vec![false; messages.len()];
    let mut active: HashSet<&str> = HashSet::new();
    for (start, message) in messages.iter().enumerate() {
        let Some(uuid) = uuid_of(message) else {
            continue;
        };
        if has_child.contains(uuid) {
            continue; // not a leaf
        }
        let mut current = Some(start);
        while let Some(index) = current {
            if std::mem::replace(&mut traced[index], true) {
                break;
            }
            if let Some(uuid) = uuid_of(&messages[index]) {
                active.insert(uuid);
            }
            current = parent_uuid_of(&messages[index]).and_then(|p| by_uuid.get(p).copied());
        }
    }

    let keep: Vec<bool> = messages
        .iter()
        .map(|message| uuid_of(message).is_none_or(|uuid| active.contains(uuid)))
        .collect();
    messages
        .into_iter()
        .zip(keep)
        .filter_map(|(message, keep)| keep.then_some(message))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn uuids(messages: &[Value]) -> Vec<Option<&str>> {
        messages.iter().map(|m| m["uuid"].as_str()).collect()
    }

    fn types(messages: &[Value]) -> Vec<&str> {
        messages
            .iter()
            .map(|m| m["type"].as_str().unwrap_or(""))
            .collect()
    }

    #[test]
    fn keeps_the_linked_user_assistant_chain() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
        ]);
        assert_eq!(uuids(&result), vec![Some("u1"), Some("a1")]);
    }

    #[test]
    fn keeps_progress_and_summary_entries_that_have_no_uuid() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "progress", "parentToolUseID": "t1" }),
            json!({ "type": "summary", "summary": "compacted" }),
        ]);
        assert_eq!(types(&result), vec!["user", "progress", "summary"]);
    }

    // `queue-operation` is what the CLI writes when a message is typed while a turn is already
    // running; it never writes a `user` entry for it, so dropping the pair loses the message once
    // the session is re-read from disk.
    #[test]
    fn keeps_queue_operation_entries_so_mid_turn_messages_survive_a_reload() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
            json!({ "type": "queue-operation", "operation": "enqueue", "content": "Already?" }),
            json!({ "type": "queue-operation", "operation": "remove", "content": "Already?" }),
        ]);
        let operations: Vec<_> = result
            .iter()
            .filter(|m| m["type"] == "queue-operation")
            .map(|m| m["operation"].as_str().unwrap())
            .collect();
        assert_eq!(operations, vec!["enqueue", "remove"]);
    }

    // The filter used to name the uuid-less types it would keep, so every type nobody had listed
    // was dropped on the way to the webview.
    #[test]
    fn keeps_every_entry_that_carries_no_uuid_not_only_the_ones_once_listed() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "file-history-snapshot", "messageId": "u1", "snapshot": { "messageId": "u1", "trackedFileBackups": {} } }),
            json!({ "type": "last-prompt", "prompt": "go on" }),
            json!({ "type": "mode", "mode": "plan" }),
            json!({ "type": "pr-link", "url": "https://example.test/pr/1" }),
        ]);
        assert_eq!(
            types(&result),
            vec![
                "user",
                "file-history-snapshot",
                "last-prompt",
                "mode",
                "pr-link"
            ]
        );
    }

    // Keeping the uuid-less entries must not also resurrect a branch a rewind left behind.
    #[test]
    fn keeps_uuid_less_entries_beside_an_orphan_branch() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "assistant", "uuid": "orphan", "parentUuid": "missing-parent" }),
            json!({ "type": "file-history-snapshot", "messageId": "u1", "snapshot": { "messageId": "u1" } }),
        ]);
        // `orphan` traces to a parent that is not in the list, so it is its own leaf and stays.
        assert!(types(&result).contains(&"file-history-snapshot"));
        assert!(uuids(&result).contains(&Some("orphan")));
    }

    #[test]
    fn keeps_every_leaf_to_root_path_not_just_the_newest() {
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "u1", "parentUuid": null }),
            json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
            json!({ "type": "assistant", "uuid": "dead", "parentUuid": "a1" }),
            json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u1" }),
        ]);
        assert!(uuids(&result).contains(&Some("a2")));
        assert!(uuids(&result).contains(&Some("u1")));
    }

    #[test]
    fn an_empty_transcript_stays_empty() {
        assert!(filter_active_chain(Vec::new()).is_empty());
    }

    #[test]
    fn a_cycle_in_damaged_data_ends_instead_of_looping() {
        // Neither is a leaf, so nothing is active and both uuid entries are dropped; the point is
        // that the call returns at all, with the uuid-less entry untouched.
        let result = filter_active_chain(vec![
            json!({ "type": "user", "uuid": "a", "parentUuid": "b" }),
            json!({ "type": "user", "uuid": "b", "parentUuid": "a" }),
            json!({ "type": "summary" }),
        ]);
        assert_eq!(types(&result), vec!["summary"]);
    }

    #[test]
    fn entries_reach_the_caller_with_every_field_intact() {
        let entry = json!({
            "type": "user", "uuid": "u1", "parentUuid": null,
            "somethingNew": { "nested": [1, 2, { "deep": true }] },
        });
        let result = filter_active_chain(vec![entry.clone()]);
        assert_eq!(result, vec![entry]);
    }
}
