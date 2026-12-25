//! Hooks a turn starts and does not wait for (`"async": true`, as in Claude Code): the ones that
//! keep a record of what happened and have nothing to say about it.
//!
//! One chat's run one after another, in the order the chat fired them, so a record is never written
//! before the one of the step before it. They outlive a Stop, and their own timeout ends them.
use futures_util::future::{BoxFuture, FutureExt, Shared};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

/// How long a hook that reads what the others recorded waits for them.
const SETTLE: Duration = Duration::from_secs(5);

type Done = Shared<BoxFuture<'static, ()>>;

#[derive(Default)]
pub(crate) struct Background {
    /// The last hook each chat queued. It ends after every one queued before it.
    chats: Mutex<HashMap<String, Done>>,
}

impl Background {
    /// Start `work` once the hooks this chat queued before have ended, and return at once.
    pub(crate) fn queue(&self, session: &str, work: impl Future<Output = ()> + Send + 'static) {
        let mut chats = crate::native::lock(&self.chats);
        chats.retain(|_, last| last.peek().is_none());
        let before = chats.get(session).cloned();
        let task = tokio::spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            work.await;
        });
        // A hook that panicked has ended too.
        let done = task.map(|_| ()).boxed().shared();
        // Looked at once, so that `peek` tells later whether it has ended.
        tokio::spawn(done.clone());
        chats.insert(session.to_owned(), done);
    }

    /// Wait until the hooks this chat queued so far have ended, a few seconds at most.
    pub(crate) async fn settled(&self, session: &str) {
        let last = crate::native::lock(&self.chats).get(session).cloned();
        if let Some(last) = last {
            let _ = tokio::time::timeout(SETTLE, last).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn one_chats_hooks_end_in_the_order_they_were_queued_and_hold_no_other_chat() {
        let background = Background::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        for (chat, name, millis) in [("a", "a1", 80), ("a", "a2", 0), ("b", "b1", 0)] {
            let seen = seen.clone();
            background.queue(chat, async move {
                tokio::time::sleep(Duration::from_millis(millis)).await;
                seen.lock().unwrap().push(name);
            });
        }
        assert!(seen.lock().unwrap().is_empty(), "nothing ran in the caller");
        background.settled("a").await;
        background.settled("b").await;
        assert_eq!(*seen.lock().unwrap(), ["b1", "a1", "a2"]);
    }

    #[tokio::test]
    async fn a_hook_that_panics_does_not_hold_the_next_one() {
        let background = Background::default();
        let ran = Arc::new(Mutex::new(false));
        background.queue("a", async { panic!("the hook's own fault") });
        let seen = ran.clone();
        background.queue("a", async move { *seen.lock().unwrap() = true });
        background.settled("a").await;
        assert!(*ran.lock().unwrap());
    }
}
