//! Messages that must reach Claude, but only once the turn they belong to is over.
//!
//! Ports `backend/src/core/features/afterTurn.ts` and its tests.
//!
//! The CLI keeps a queue of its own for user messages that arrive mid-turn, and it EMPTIES that
//! queue when the turn ends rather than delivering what is in it. Measured on a real session: the
//! edit notice was written to stdin at .477, enqueued by the CLI at .586, and removed at .769 -
//! while the same session's ordinary user message went `enqueue` -> `dequeue`. So a message sent
//! during a turn is not merely late; it is dropped, and nothing reports that it was.
//!
//! Answering a permission request is exactly that moment: the reviewer's answer arrives while the
//! CLI is still finishing the turn that asked, so anything sent alongside the `control_response`
//! lands in the queue that is about to be cleared. Holding it here until the CLI reports `result`
//! puts it on the far side of that cleanup, where an ordinary user message would be.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// Messages waiting for their session's current turn to finish.
#[derive(Default)]
pub struct HeldMessages {
    pending: Mutex<HashMap<String, Vec<String>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl HeldMessages {
    pub fn new() -> Self {
        Self::default()
    }

    /// Hold `content` until `session_id`'s current turn ends, then send it.
    ///
    /// Queued rather than sent even when no turn appears to be running: "appears" is the whole
    /// difficulty - the answer to a permission request is given while the CLI is mid-turn by
    /// definition, and the streaming flag has already been cleared by then on some paths. Waiting
    /// for the next `result` is the one signal that means the CLI is done with the queue.
    pub fn send_after_turn(&self, session_id: &str, content: &str) {
        lock(&self.pending)
            .entry(session_id.to_owned())
            .or_default()
            .push(content.to_owned());
    }

    /// Everything held for `session_id`, in the order it was queued, and clear it. Called when
    /// the CLI reports `result`; empty in the ordinary case.
    pub fn take_messages_for_finished_turn(&self, session_id: &str) -> Vec<String> {
        lock(&self.pending).remove(session_id).unwrap_or_default()
    }

    /// Drop anything held for `session_id` without sending it - for a session that ends before
    /// its turn reports a result. Holding the message would leak it into whatever session reuses
    /// the id.
    pub fn clear_messages_for_session(&self, session_id: &str) {
        lock(&self.pending).remove(session_id);
    }

    /// Test seam: forget every held message.
    pub fn clear_all_pending_messages(&self) {
        lock(&self.pending).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_it_back_when_the_turn_is_reported_finished() {
        let held = HeldMessages::new();
        held.send_after_turn("sess-1", "notice");
        assert_eq!(held.take_messages_for_finished_turn("sess-1"), ["notice"]);
    }

    #[test]
    fn hands_back_nothing_for_a_session_that_queued_nothing() {
        // Every turn end asks, and almost none of them have anything waiting.
        let held = HeldMessages::new();
        assert!(held
            .take_messages_for_finished_turn("sess-quiet")
            .is_empty());
    }

    #[test]
    fn hands_each_message_back_once() {
        // The queue is drained, not read: a notice delivered twice would have the model correct
        // itself a second time for an edit it already knows about.
        let held = HeldMessages::new();
        held.send_after_turn("sess-1", "notice");
        held.take_messages_for_finished_turn("sess-1");
        assert!(held.take_messages_for_finished_turn("sess-1").is_empty());
    }

    #[test]
    fn keeps_the_order_they_were_queued_in() {
        // Two answers in one turn - a diff resolved twice before the CLI reports back - read in
        // the order the reviewer gave them.
        let held = HeldMessages::new();
        held.send_after_turn("sess-1", "first");
        held.send_after_turn("sess-1", "second");
        assert_eq!(
            held.take_messages_for_finished_turn("sess-1"),
            ["first", "second"]
        );
    }

    #[test]
    fn keeps_sessions_apart() {
        // Two reviews in two sessions at once: one turn ending must not deliver the other
        // session's notice into it.
        let held = HeldMessages::new();
        held.send_after_turn("sess-1", "for one");
        held.send_after_turn("sess-2", "for two");
        assert_eq!(held.take_messages_for_finished_turn("sess-1"), ["for one"]);
        assert_eq!(held.take_messages_for_finished_turn("sess-2"), ["for two"]);
    }

    #[test]
    fn drops_what_a_dead_session_was_holding() {
        // No turn will ever end for it. Kept, the notice would surface in whatever session
        // reuses the id - a correction about an edit made somewhere else.
        let held = HeldMessages::new();
        held.send_after_turn("sess-1", "notice");
        held.clear_messages_for_session("sess-1");
        assert!(held.take_messages_for_finished_turn("sess-1").is_empty());
    }

    #[test]
    fn the_test_seam_forgets_everything() {
        let held = HeldMessages::new();
        held.send_after_turn("a", "x");
        held.send_after_turn("b", "y");
        held.clear_all_pending_messages();
        assert!(held.take_messages_for_finished_turn("a").is_empty());
        assert!(held.take_messages_for_finished_turn("b").is_empty());
    }
}
