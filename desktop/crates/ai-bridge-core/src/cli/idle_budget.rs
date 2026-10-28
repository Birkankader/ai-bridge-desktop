//! How many idle CLI processes stay warm.
//!
//! Ports `backend/src/core/features/idle-process-budget.ts` and its tests. Separate from
//! concurrent task admission: only callers that can prove an idle process is resumable may retire
//! it, so busy and protected entries (a pending permission, a recovery, a background task) do not
//! count and are never retired.
//!
//! The keeping rule: the `warm_count` most recent eligible entries stay for at least `idle`
//! (5 minutes) and at most `max_idle` (15 minutes); older eligible ones go once they have idled
//! for `idle`. The sweep runs on a timer, at most every minute, and only while something is idle.
//!
//! Needs a Tokio runtime when [`IdleProcessBudget::idle`] is called (the timer is a task).

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// Two processes stay warm.
pub const DEFAULT_WARM_COUNT: usize = 2;
/// An eligible idle process may be retired after 5 minutes.
pub const DEFAULT_IDLE: Duration = Duration::from_secs(5 * 60);
/// An eligible idle process is retired after 15 minutes however few there are.
pub const DEFAULT_MAX_IDLE: Duration = Duration::from_secs(15 * 60);
const MAX_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

type CanRetire = Box<dyn Fn() -> bool + Send + Sync>;
type Retire = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;
type RetireFn = Box<dyn FnOnce() -> Retire + Send>;

struct Entry<K> {
    key: K,
    since: Instant,
    can_retire: CanRetire,
    retire: RetireFn,
}

struct State<K> {
    /// Oldest idle first. Marking a key idle again moves it to the end, as a `Map` re-insert did.
    entries: Vec<Entry<K>>,
    timer: Option<JoinHandle<()>>,
}

pub struct IdleProcessBudget<K> {
    state: Arc<Mutex<State<K>>>,
    warm_count: usize,
    idle: Duration,
    max_idle: Duration,
}

fn lock<K>(state: &Mutex<State<K>>) -> MutexGuard<'_, State<K>> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

impl<K: PartialEq + Send + 'static> Default for IdleProcessBudget<K> {
    fn default() -> Self {
        Self::new(DEFAULT_WARM_COUNT, DEFAULT_IDLE, DEFAULT_MAX_IDLE)
    }
}

impl<K: PartialEq + Send + 'static> IdleProcessBudget<K> {
    pub fn new(warm_count: usize, idle: Duration, max_idle: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                entries: Vec::new(),
                timer: None,
            })),
            warm_count,
            idle,
            max_idle,
        }
    }

    /// `key` finished its turn and is waiting. `can_retire` is asked at every sweep (and so again
    /// at retirement time); `retire` ends the process.
    pub fn idle<C, R, Fut>(&self, key: K, can_retire: C, retire: R)
    where
        C: Fn() -> bool + Send + Sync + 'static,
        R: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        {
            let mut state = lock(&self.state);
            state.entries.retain(|entry| entry.key != key);
            state.entries.push(Entry {
                key,
                since: Instant::now(),
                can_retire: Box::new(can_retire),
                retire: Box::new(move || Box::pin(retire())),
            });
        }
        self.schedule();
    }

    /// `key` is busy again, or gone: it no longer counts toward the budget.
    pub fn active(&self, key: &K) {
        let mut state = lock(&self.state);
        state.entries.retain(|entry| &entry.key != key);
        if state.entries.is_empty() {
            if let Some(timer) = state.timer.take() {
                timer.abort();
            }
        }
    }

    /// Whether a sweep is scheduled (it is exactly while something is idle).
    pub fn is_scheduled(&self) -> bool {
        lock(&self.state).timer.is_some()
    }

    /// How many entries are waiting.
    pub fn len(&self) -> usize {
        lock(&self.state).entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn schedule(&self) {
        let mut state = lock(&self.state);
        if state.timer.is_some() || state.entries.is_empty() {
            return;
        }
        let shared = Arc::clone(&self.state);
        let (warm_count, idle, max_idle) = (self.warm_count, self.idle, self.max_idle);
        let interval = idle.min(MAX_SWEEP_INTERVAL);
        state.timer = Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if !sweep(&shared, warm_count, idle, max_idle) {
                    break;
                }
            }
        }));
    }
}

impl<K> Drop for IdleProcessBudget<K> {
    fn drop(&mut self) {
        if let Some(timer) = lock(&self.state).timer.take() {
            timer.abort();
        }
    }
}

/// One sweep. Returns whether another one is due (something is still waiting).
fn sweep<K>(
    shared: &Mutex<State<K>>,
    warm_count: usize,
    idle: Duration,
    max_idle: Duration,
) -> bool {
    let mut retired: Vec<RetireFn> = Vec::new();
    let more = {
        let mut state = lock(shared);
        // Runs on a timer: a panicking check must keep that process warm, not take the app down.
        let eligible: Vec<bool> = state
            .entries
            .iter()
            .map(|entry| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (entry.can_retire)()))
                    .unwrap_or_else(|_| {
                        tracing::error!("Idle CLI check failed");
                        false
                    })
            })
            .collect();
        let mut excess = eligible
            .iter()
            .filter(|ok| **ok)
            .count()
            .saturating_sub(warm_count);
        let now = Instant::now();
        let mut keep = Vec::with_capacity(state.entries.len());
        for (entry, ok) in std::mem::take(&mut state.entries).into_iter().zip(eligible) {
            if !ok {
                keep.push(entry);
                continue;
            }
            let age = now.saturating_duration_since(entry.since);
            if age < idle || (excess == 0 && age < max_idle) {
                keep.push(entry);
                continue;
            }
            excess = excess.saturating_sub(1);
            retired.push(entry.retire);
        }
        state.entries = keep;
        if state.entries.is_empty() {
            state.timer = None;
            false
        } else {
            true
        }
    };
    for retire in retired {
        tokio::spawn(async move {
            if let Err(error) = retire().await {
                tracing::error!(%error, "Idle CLI cleanup failed");
            }
        });
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Time moves in small steps, as fake timers move it: one jump would run a sweep late.
    async fn advance(total: Duration) {
        let step = Duration::from_millis(5);
        let mut elapsed = Duration::ZERO;
        while elapsed < total {
            tokio::time::advance(step).await;
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
            elapsed += step;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_two_most_recent_eligible_clis_and_protects_busy_permission_recovery_or_background_entries(
    ) {
        let budget = IdleProcessBudget::<&'static str>::new(
            2,
            Duration::from_millis(100),
            Duration::from_millis(1000),
        );
        let retired = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        for key in [
            "old",
            "permission",
            "recovery",
            "background",
            "recent",
            "newest",
        ] {
            let sink = retired.clone();
            budget.idle(
                key,
                move || !["permission", "recovery", "background"].contains(&key),
                move || async move {
                    sink.lock().unwrap().push(key);
                    Ok(())
                },
            );
            advance(Duration::from_millis(5)).await;
        }
        advance(Duration::from_millis(200)).await;
        assert_eq!(*retired.lock().unwrap(), vec!["old"]);

        budget.active(&"recent");
        advance(Duration::from_millis(1000)).await;
        assert_eq!(*retired.lock().unwrap(), vec!["old", "newest"]);

        for key in ["permission", "recovery", "background"] {
            budget.active(&key);
        }
        assert!(!budget.is_scheduled());
        assert!(budget.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn checks_safety_again_at_retirement_and_cancels_timers_for_closed_or_active_processes() {
        let budget = IdleProcessBudget::<&'static str>::new(
            0,
            Duration::from_millis(100),
            Duration::from_millis(1000),
        );
        let safe = Arc::new(AtomicBool::new(true));
        let retired = Arc::new(AtomicUsize::new(0));
        {
            let safe = safe.clone();
            let retired = retired.clone();
            budget.idle(
                "process",
                move || safe.load(Ordering::SeqCst),
                move || async move {
                    retired.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                },
            );
        }
        safe.store(false, Ordering::SeqCst);
        advance(Duration::from_millis(200)).await;
        assert_eq!(retired.load(Ordering::SeqCst), 0);
        budget.active(&"process");
        assert!(!budget.is_scheduled());
    }

    #[tokio::test(start_paused = true)]
    async fn an_entry_marked_idle_again_starts_its_wait_over() {
        let budget = IdleProcessBudget::<&'static str>::new(
            0,
            Duration::from_millis(100),
            Duration::from_millis(1000),
        );
        let retired = Arc::new(AtomicUsize::new(0));
        let mark = |budget: &IdleProcessBudget<&'static str>, retired: Arc<AtomicUsize>| {
            budget.idle(
                "p",
                || true,
                move || async move {
                    retired.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                },
            );
        };
        mark(&budget, retired.clone());
        advance(Duration::from_millis(80)).await;
        mark(&budget, retired.clone());
        advance(Duration::from_millis(80)).await;
        assert_eq!(
            retired.load(Ordering::SeqCst),
            0,
            "only 80 ms since the last idle"
        );
        assert_eq!(budget.len(), 1);
        advance(Duration::from_millis(60)).await;
        assert_eq!(retired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_check_keeps_the_process_warm() {
        let budget = IdleProcessBudget::<&'static str>::new(
            0,
            Duration::from_millis(50),
            Duration::from_millis(100),
        );
        let retired = Arc::new(AtomicUsize::new(0));
        let sink = retired.clone();
        budget.idle(
            "p",
            || panic!("check failed"),
            move || async move {
                sink.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        );
        advance(Duration::from_millis(400)).await;
        assert_eq!(retired.load(Ordering::SeqCst), 0);
        assert_eq!(budget.len(), 1);
    }

    #[test]
    fn the_defaults_are_two_warm_five_minutes_and_fifteen() {
        assert_eq!(DEFAULT_WARM_COUNT, 2);
        assert_eq!(DEFAULT_IDLE, Duration::from_secs(300));
        assert_eq!(DEFAULT_MAX_IDLE, Duration::from_secs(900));
    }
}
