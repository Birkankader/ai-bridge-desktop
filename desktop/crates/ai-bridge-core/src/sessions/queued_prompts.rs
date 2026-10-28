//! Messages typed while a turn was running, as the CLI records them.
//!
//! Ports `backend/src/shared/queued-prompts.ts`. A message typed while a turn is already running
//! never becomes a `user` entry in the session JSONL. The CLI records an `enqueue` when it accepts
//! the message and, later, one of two things:
//!
//! ```text
//! enqueue -> dequeue  accepted while idle; a normal `user` entry IS written, so whoever reads the
//!                     transcript already has the message.
//! enqueue -> remove   queued mid-turn; no `user` entry is ever written, so this is the one that
//!                     has to be recovered from the bookkeeping.
//! ```
//!
//! Entries carry no id, so pairs are matched by content in FIFO order, mirroring the queue itself:
//! the Nth enqueue of some content pairs with the Nth remove of that same content. An enqueue with
//! no matching remove is still sitting in the queue and is not counted until it is consumed.
//!
//! Two readers need the same answer from the same transcript - the chat transcript rebuilding the
//! message bubble, and the prompt history deciding whether the user typed it - so the rule lives in
//! one place.

use serde_json::Value;
use std::collections::HashMap;

/// JSONL entry type for the CLI's message queue bookkeeping.
pub const QUEUE_OPERATION: &str = "queue-operation";

/// `isQueueOperation(entry)`
pub fn is_queue_operation(entry: &Value) -> bool {
    entry.get("type").and_then(Value::as_str) == Some(QUEUE_OPERATION)
}

/// The `content` of a queue operation of the given kind, when it is text.
fn operation_content<'a>(entry: &'a Value, operation: &str) -> Option<&'a str> {
    if !is_queue_operation(entry)
        || entry.get("operation").and_then(Value::as_str) != Some(operation)
    {
        return None;
    }
    entry.get("content").and_then(Value::as_str)
}

/// How many times each message was queued mid-turn, and so exists ONLY as queue bookkeeping.
pub fn queued_mid_turn_counts(entries: &[Value]) -> HashMap<String, usize> {
    let mut removes: HashMap<&str, usize> = HashMap::new();
    let mut enqueues: HashMap<&str, usize> = HashMap::new();
    for entry in entries {
        if let Some(content) = operation_content(entry, "remove") {
            *removes.entry(content).or_default() += 1;
        }
        if let Some(content) = operation_content(entry, "enqueue") {
            *enqueues.entry(content).or_default() += 1;
        }
    }
    enqueues
        .into_iter()
        .filter_map(|(content, enqueued)| {
            let count = enqueued.min(removes.get(content).copied().unwrap_or(0));
            (count > 0).then(|| (content.to_owned(), count))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn op(operation: &str, content: &str) -> Value {
        json!({ "type": "queue-operation", "operation": operation, "content": content })
    }

    #[test]
    fn an_enqueue_with_a_remove_was_queued_mid_turn() {
        let counts = queued_mid_turn_counts(&[op("enqueue", "a"), op("remove", "a")]);
        assert_eq!(counts.get("a"), Some(&1));
    }

    #[test]
    fn an_enqueue_with_a_dequeue_was_accepted_while_idle() {
        let counts = queued_mid_turn_counts(&[op("enqueue", "a"), op("dequeue", "a")]);
        assert!(counts.is_empty());
    }

    #[test]
    fn an_enqueue_still_in_the_queue_is_not_counted_yet() {
        assert!(queued_mid_turn_counts(&[op("enqueue", "a")]).is_empty());
    }

    #[test]
    fn pairs_are_matched_by_content_up_to_the_smaller_count() {
        let counts = queued_mid_turn_counts(&[
            op("enqueue", "a"),
            op("enqueue", "a"),
            op("enqueue", "a"),
            op("remove", "a"),
            op("remove", "a"),
            op("enqueue", "b"),
            op("remove", "c"),
        ]);
        assert_eq!(counts.get("a"), Some(&2));
        assert_eq!(counts.get("b"), None);
        assert_eq!(counts.get("c"), None);
    }

    #[test]
    fn other_entries_and_non_text_content_are_ignored() {
        let counts = queued_mid_turn_counts(&[
            json!({ "type": "user", "uuid": "u" }),
            json!({ "type": "queue-operation", "operation": "enqueue", "content": null }),
            json!({ "type": "queue-operation", "operation": "remove", "content": null }),
            json!(7),
        ]);
        assert!(counts.is_empty());
        assert!(is_queue_operation(&op("enqueue", "a")));
        assert!(!is_queue_operation(&json!("queue-operation")));
    }
}
