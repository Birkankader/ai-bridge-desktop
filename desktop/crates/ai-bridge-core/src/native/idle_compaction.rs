//! A long built-in chat left alone is summarized before its provider cache runs out: Claude Code's
//! idle compaction (`idleCompaction`). The next message would pay for the whole history again
//! anyway once the cache is gone, so the summary is asked for while the chat is idle and the user
//! comes back to a smaller context. The chat shows it as a summary made while they were away.
//!
//! A root turn that ended with its reply arms one timer for its chat. When it runs out the chat must
//! still be as that turn left it: no run, nothing queued, no turn or summary started since. The
//! summary itself is the user's own (`PREVIEW_COMPACTION` then `COMPACT_CONTEXT`, the trigger
//! `idle`), started through [`IdleCompactor`], which the services set because they know the chat's
//! folders and the update gate. A message sent while it runs waits in the queue, as it would behind
//! the user's own summary.
//!
//! Only a chat whose last request was at least half of its working budget is summarized: a short
//! chat costs little to send again and loses nothing to a summary. Not for a delegated task, while a
//! goal works, or in a process with no window. The timers live in memory: a restart arms none.
use super::{goal, lock, store, title, NativeRuntime, Run, Turn};
use futures_util::future::BoxFuture;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The setting that turns it off, Claude Code's own key. Only the global file counts.
pub(super) const SETTING: &str = "idleCompaction";
/// A little before the hour a provider usually keeps a prompt cache, as Claude Code waits.
const IDLE_AFTER: Duration = Duration::from_secs(54 * 60);
/// The share of the working budget (`compactAt`) the last request must have reached.
const MIN_SHARE_PERCENT: i64 = 50;

/// Starts the summary of one chat (`cwd`, `session`). `Err` says why it did not start.
pub type IdleCompactor =
    Arc<dyn Fn(String, String) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

#[derive(Default)]
pub(super) struct IdleTimers {
    compactor: std::sync::OnceLock<IdleCompactor>,
    /// Per chat, the number of the timer that still counts; an older one finds another and ends.
    armed: Mutex<HashMap<String, u64>>,
    next: std::sync::atomic::AtomicU64,
    #[cfg(test)]
    after: Mutex<Option<Duration>>,
}

impl IdleTimers {
    fn delay(&self) -> Duration {
        #[cfg(test)]
        if let Some(after) = *lock(&self.after) {
            return after;
        }
        IDLE_AFTER
    }
}

/// Whether the chat is still as the run left it: its last turn is that run's and no summary started
/// after it.
fn untouched_since(records: &[serde_json::Value], run: &str) -> bool {
    let Some(start) = records
        .iter()
        .rposition(|record| record["event"]["type"] == "turn_started")
    else {
        return false;
    };
    records[start]["runId"] == run
        && !records[start..]
            .iter()
            .any(|record| record["event"]["type"] == "compaction_started")
}

impl NativeRuntime {
    /// Set once, by the services.
    pub fn set_idle_compactor(&self, compactor: IdleCompactor) {
        let _ = self.idle.compactor.set(compactor);
    }

    #[cfg(test)]
    pub(crate) fn set_idle_delay(&self, after: Duration) {
        *lock(&self.idle.after) = Some(after);
    }

    fn idle_compaction_on(&self) -> bool {
        let source = std::fs::read(self.data_dir.join("settings.js"))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        // A loopback test scripts every request of its gateway; one that wants this says so.
        title::side_request_allowed(source.as_deref(), SETTING, !cfg!(test))
    }

    /// Whether the chat's last request came near enough to its working budget to be worth a summary.
    fn large_enough(&self, session: &str) -> bool {
        lock(&self.budgets).get(session).is_some_and(|(_, budget)| {
            let at = budget.compact_at();
            budget.has_usage
                && at > 0
                && budget.input_tokens + budget.output_tokens >= at * MIN_SHARE_PERCENT / 100
        })
    }

    /// Arms the chat's timer after a root turn ended with its reply. Never waits.
    pub(super) fn arm_idle_compaction(
        self: &Arc<Self>,
        run: &Run,
        journal: &Mutex<store::Journal>,
        turn: &Turn,
    ) {
        if run.child.is_some()
            || self.unattended.get().is_some()
            || self.idle.compactor.get().is_none()
            || !self.idle_compaction_on()
            || !self.large_enough(&turn.session_id)
            || goal::current(lock(journal).records.iter()).is_some_and(|goal| goal.working())
        {
            return;
        }
        let number = self
            .idle
            .next
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        lock(&self.idle.armed).insert(turn.session_id.clone(), number);
        let runtime = Arc::clone(self);
        let (cwd, session, run) = (
            turn.working_dir.clone(),
            turn.session_id.clone(),
            run.id.clone(),
        );
        let delay = self.idle.delay();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            {
                let mut armed = lock(&runtime.idle.armed);
                if armed.get(&session) != Some(&number) {
                    return;
                }
                armed.remove(&session);
            }
            if let Err(why) = runtime.compact_idle_chat(&cwd, &session, &run).await {
                tracing::info!(session, %why, "an idle chat was not summarized");
            }
        });
    }

    async fn compact_idle_chat(&self, cwd: &str, session: &str, run: &str) -> Result<(), String> {
        if self.active(session)
            || self.tasks.limiter().has_task(session)
            || !self.idle_compaction_on()
        {
            return Err("the chat is busy or idle compaction was turned off".into());
        }
        if !untouched_since(&self.store.read(cwd, session)?, run) {
            return Err("the chat went on after the turn that armed it".into());
        }
        let compactor = self.idle.compactor.get().ok_or("no compactor")?.clone();
        compactor(cwd.to_owned(), session.to_owned()).await?;
        tracing::info!(session, "an idle chat is being summarized");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::untouched_since;
    use serde_json::json;

    fn record(run: &str, kind: &str) -> serde_json::Value {
        json!({"runId": run, "event": {"type": kind}})
    }

    #[test]
    fn only_a_chat_its_last_turn_left_alone_counts_as_untouched() {
        let ended = [
            record("a", "turn_started"),
            record("a", "provider_message"),
            record("a", "turn_ended"),
        ];
        assert!(untouched_since(&ended, "a"));
        assert!(!untouched_since(&ended, "b"), "another run's timer");
        let went_on = [ended.to_vec(), vec![record("b", "turn_started")]].concat();
        assert!(!untouched_since(&went_on, "a"));
        let summarized = [ended.to_vec(), vec![record("c", "compaction_started")]].concat();
        assert!(!untouched_since(&summarized, "a"));
        assert!(!untouched_since(&[], "a"));
    }
}
