//! Messages the user writes to a child while it runs. They wait in memory on the child until its
//! current step is over, then the run loop records each one as a `steer_message` and the next model
//! request carries it. Unlike steering a root turn this never ends the run: ending a child's run ends
//! its task, and its parent is waiting on that task. A message the child ends without reading comes
//! back to the user, and nothing is sent later. The list is not saved: a running child does not
//! survive a restart either.

use super::{lock, Child, Group};
use crate::MessageType;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

/// Messages that may wait for one child at the same time.
pub const MAX_WAITING_STEERS: usize = 4;
/// The longest message, in characters: the limit of a `follow_up_task` prompt.
pub const MAX_STEER_CHARS: usize = 16_384;

const ENDED: &str = "This task is no longer running.";

/// One message that waits for the child's next step.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingSteer {
    pub message_id: String,
    pub content: String,
    pub created_at: String,
}

/// The waiting list of one child. `closed` is set when the task ends, so nothing waits for a step
/// that never comes.
#[derive(Default)]
pub struct Steers {
    closed: bool,
    waiting: Vec<WaitingSteer>,
}

impl Steers {
    /// Add one message; the text is kept as the user wrote it.
    fn push(&mut self, content: &str) -> Result<WaitingSteer, String> {
        if self.closed {
            return Err(ENDED.into());
        }
        if content.trim().is_empty() {
            return Err("A message to a task cannot be empty.".into());
        }
        if content.trim_start().starts_with('/') {
            return Err("Commands cannot be sent to a task.".into());
        }
        if content.chars().count() > MAX_STEER_CHARS {
            return Err(format!(
                "A message to a task can be at most {MAX_STEER_CHARS} characters."
            ));
        }
        if self.waiting.len() >= MAX_WAITING_STEERS {
            return Err(format!(
                "At most {MAX_WAITING_STEERS} messages can wait for a task."
            ));
        }
        let steer = WaitingSteer {
            message_id: uuid::Uuid::new_v4().to_string(),
            content: content.to_owned(),
            created_at: crate::time::iso_now(),
        };
        self.waiting.push(steer.clone());
        Ok(steer)
    }

    fn withdraw(&mut self, message_id: &str) -> Result<WaitingSteer, String> {
        let index = self
            .waiting
            .iter()
            .position(|steer| steer.message_id == message_id)
            .ok_or("This message was already read by the task.")?;
        Ok(self.waiting.remove(index))
    }

    /// The task is over: nothing is accepted any more, and what was left goes back to the user.
    fn close(&mut self) -> Vec<WaitingSteer> {
        self.closed = true;
        std::mem::take(&mut self.waiting)
    }
}

/// Record `steers` one by one. Returns how many were recorded, the ones not recorded, and the error
/// that stopped it.
fn record_all(
    steers: Vec<WaitingSteer>,
    emit: &dyn Fn(Value) -> Result<(), String>,
) -> (usize, Vec<WaitingSteer>, Option<String>) {
    let mut recorded = 0;
    for steer in &steers {
        let event =
            json!({"type":"steer_message","messageId":steer.message_id,"content":steer.content});
        if let Err(error) = emit(event) {
            return (recorded, steers[recorded..].to_vec(), Some(error));
        }
        recorded += 1;
    }
    (recorded, Vec::new(), None)
}

impl Child {
    /// Add one message to the waiting list.
    pub fn push_steer(&self, content: &str) -> Result<WaitingSteer, String> {
        if self.done.load(Ordering::SeqCst) || self.cancel.load(Ordering::SeqCst) {
            return Err(ENDED.into());
        }
        lock(&self.steers).push(content)
    }

    /// Take one message back before the task reads it.
    pub fn withdraw_steer(&self, message_id: &str) -> Result<WaitingSteer, String> {
        lock(&self.steers).withdraw(message_id)
    }

    /// The messages the task reads now, oldest first. The list stays open.
    pub fn take_steers(&self) -> Vec<WaitingSteer> {
        std::mem::take(&mut lock(&self.steers).waiting)
    }

    /// Messages that were taken but not recorded wait again, ahead of any newer one. What cannot
    /// wait any more, because the task is over, is given back to be returned to the user.
    pub fn restore_steers(&self, steers: Vec<WaitingSteer>) -> Vec<WaitingSteer> {
        let mut list = lock(&self.steers);
        if list.closed {
            return steers;
        }
        list.waiting.splice(0..0, steers);
        Vec::new()
    }

    /// The task is over: what it never read.
    pub fn close_steers(&self) -> Vec<WaitingSteer> {
        lock(&self.steers).close()
    }

    pub fn waiting_steers(&self) -> Vec<WaitingSteer> {
        lock(&self.steers).waiting.clone()
    }

    pub fn has_waiting_steers(&self) -> bool {
        !lock(&self.steers).waiting.is_empty()
    }
}

impl Group {
    /// Tell every window on the child chat which messages wait, and which came back unread.
    pub fn push_steers(&self, child: &Child, returned: &[WaitingSteer]) {
        let Ok(runtime) = self.runtime() else {
            return;
        };
        let payload = json!({
            "sessionId": child.session_id,
            "taskId": child.task_id,
            "waiting": child.waiting_steers(),
            "returned": returned,
        });
        if let Value::Object(payload) = payload {
            runtime.sessions.broadcast_to_session(
                &child.session_id,
                MessageType::NATIVE_TASK_STEERS,
                payload,
                None,
            );
        }
    }

    /// The task ends: what it never read goes back to the windows on its chat.
    pub fn return_steers(&self, child: &Child) {
        let returned = child.close_steers();
        if !returned.is_empty() {
            self.push_steers(child, &returned);
        }
    }

    /// The task reads the messages that wait: each is recorded in its conversation, oldest first,
    /// and the lead's count goes up. Returns how many were recorded. When the journal refuses one,
    /// that one and those after it wait again (or go back to the user if the task is over), so a
    /// failing disk never loses a message silently.
    pub fn record_steers(
        &self,
        child: &Child,
        emit: &dyn Fn(Value) -> Result<(), String>,
    ) -> Result<usize, String> {
        let (recorded, rest, failure) = record_all(child.take_steers(), emit);
        if !rest.is_empty() {
            let returned = child.restore_steers(rest);
            if !returned.is_empty() {
                self.push_steers(child, &returned);
            }
        }
        if recorded > 0 {
            if let Err(error) = self.count_steer(child, recorded) {
                tracing::warn!(%error, "a message to a task could not be counted");
            }
            self.push_steers(child, &[]);
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(recorded),
        }
    }

    /// The lead's view of the task: the user wrote to it `taken` more times. Only the count is kept,
    /// so the lead knows its result may answer a redirected request, not what was said.
    pub fn count_steer(&self, child: &Child, taken: usize) -> Result<(), String> {
        let mut state = lock(&self.state);
        let index = Self::task_index(&state, &child.task_id)?;
        let before = state.group["tasks"][index]["userMessages"]
            .as_u64()
            .unwrap_or(0);
        state.group["tasks"][index]["userMessages"] = json!(before + taken as u64);
        self.update_task_locked(&mut state, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_cannot_wait_is_refused_with_its_reason() {
        let mut steers = Steers::default();
        assert!(steers.push("   \n").unwrap_err().contains("empty"));
        assert_eq!(
            steers.push("  /compact").unwrap_err(),
            "Commands cannot be sent to a task."
        );
        let long = "a".repeat(MAX_STEER_CHARS + 1);
        assert_eq!(
            steers.push(&long).unwrap_err(),
            "A message to a task can be at most 16384 characters."
        );
        assert!(steers.push(&"a".repeat(MAX_STEER_CHARS)).is_ok());
    }

    #[test]
    fn the_length_is_counted_in_characters_not_bytes() {
        let mut steers = Steers::default();
        assert!(steers.push(&"\u{e7}".repeat(MAX_STEER_CHARS)).is_ok());
    }

    #[test]
    fn a_fifth_message_is_refused_until_one_is_taken() {
        let mut steers = Steers::default();
        for n in 0..MAX_WAITING_STEERS {
            steers.push(&format!("message {n}")).unwrap();
        }
        assert_eq!(
            steers.push("one more").unwrap_err(),
            "At most 4 messages can wait for a task."
        );
        steers.waiting.clear();
        assert!(steers.push("one more").is_ok());
    }

    #[test]
    fn the_messages_keep_their_order_and_the_text_the_user_wrote() {
        let mut steers = Steers::default();
        steers.push("first\n  indented ").unwrap();
        steers.push("second").unwrap();
        let contents = steers
            .waiting
            .iter()
            .map(|s| s.content.as_str())
            .collect::<Vec<_>>();
        assert_eq!(contents, ["first\n  indented ", "second"]);
    }

    #[test]
    fn a_message_can_be_withdrawn_only_while_it_waits() {
        let mut steers = Steers::default();
        let kept = steers.push("keep").unwrap();
        let gone = steers.push("withdraw").unwrap();
        assert_eq!(
            steers.withdraw(&gone.message_id).unwrap().content,
            "withdraw"
        );
        assert_eq!(
            steers.withdraw(&gone.message_id).unwrap_err(),
            "This message was already read by the task."
        );
        steers.waiting.clear();
        assert!(steers.withdraw(&kept.message_id).is_err());
    }

    fn waiting(texts: &[&str]) -> Vec<WaitingSteer> {
        let mut steers = Steers::default();
        for text in texts {
            steers.push(text).unwrap();
        }
        steers.waiting
    }

    #[test]
    fn a_message_the_journal_refuses_is_kept_with_the_ones_after_it() {
        let taken = waiting(&["one", "two", "three"]);
        let seen = std::cell::RefCell::new(Vec::new());
        let (recorded, rest, failure) = record_all(taken, &|event| {
            let content = event["content"].as_str().unwrap().to_owned();
            if content == "two" {
                return Err("disk refused".into());
            }
            seen.borrow_mut().push(content);
            Ok(())
        });
        assert_eq!(recorded, 1);
        assert_eq!(failure.as_deref(), Some("disk refused"));
        assert_eq!(*seen.borrow(), ["one"]);
        let rest: Vec<&str> = rest.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(rest, ["two", "three"]);
    }

    #[test]
    fn everything_is_recorded_in_order_when_the_journal_accepts() {
        let (recorded, rest, failure) = record_all(waiting(&["a", "b"]), &|_| Ok(()));
        assert_eq!(recorded, 2);
        assert!(rest.is_empty() && failure.is_none());
    }

    #[test]
    fn a_closed_list_returns_what_was_left_and_accepts_nothing() {
        let mut steers = Steers::default();
        steers.push("unread").unwrap();
        let returned = steers.close();
        assert_eq!(returned.len(), 1);
        assert_eq!(returned[0].content, "unread");
        assert_eq!(steers.push("late").unwrap_err(), ENDED);
        assert!(steers.close().is_empty());
    }
}
