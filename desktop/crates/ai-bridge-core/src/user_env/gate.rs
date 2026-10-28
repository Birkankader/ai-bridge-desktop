//! Make every CLI launch wait for work that has to finish first.
//!
//! Ports `Claude.holdLaunchesUntil` and its `launchGate` / `launchHolds` (`backend/src/core/claude.ts`).
//! Startup work that has to finish before any CLI starts, but not before the app is on screen -
//! here, the re-read of the Windows user environment, so that no child starts with stale
//! `ANTHROPIC_*` connection values - runs beside the rest of startup. A launch waits only while some
//! of that work is pending; otherwise it goes ahead in the same tick, as it always did.
//!
//! The work is represented by a [`LaunchHold`]: the gate is open while no hold exists. A hold that
//! is dropped - the work finished, failed or panicked - opens it, so "a failure never blocks a
//! launch" (the work is best effort either way).

use std::sync::{Arc, OnceLock};
use tokio::sync::watch;

#[derive(Clone)]
pub struct LaunchGate {
    holds: Arc<watch::Sender<usize>>,
}

/// A claim on the gate; the gate stays shut until every claim is dropped.
#[must_use = "dropping the hold at once opens the gate again"]
pub struct LaunchHold {
    holds: Arc<watch::Sender<usize>>,
}

impl Drop for LaunchHold {
    fn drop(&mut self) {
        self.holds
            .send_modify(|count| *count = count.saturating_sub(1));
    }
}

impl Default for LaunchGate {
    fn default() -> Self {
        Self::new()
    }
}

impl LaunchGate {
    pub fn new() -> Self {
        Self {
            holds: Arc::new(watch::channel(0usize).0),
        }
    }

    /// Shut the gate until the returned hold is dropped.
    pub fn hold(&self) -> LaunchHold {
        self.holds.send_modify(|count| *count += 1);
        LaunchHold {
            holds: Arc::clone(&self.holds),
        }
    }

    /// How many holds are in place.
    pub fn holds(&self) -> usize {
        *self.holds.borrow()
    }

    /// Resolve once no hold is in place. Immediately when there is none.
    pub async fn wait(&self) {
        if self.holds() == 0 {
            return;
        }
        let mut receiver = self.holds.subscribe();
        while *receiver.borrow_and_update() > 0 {
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }
}

/// The gate of this process: [`crate::cli::CliRuntime::context`] waits at it, so everything that
/// starts a `claude` (a chat, a version probe, a catalogue load, an MCP call) is held.
pub fn launch_gate() -> &'static LaunchGate {
    static GATE: OnceLock<LaunchGate> = OnceLock::new();
    GATE.get_or_init(LaunchGate::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn an_open_gate_lets_a_launch_through_in_the_same_tick() {
        let gate = LaunchGate::new();
        // Resolves without ever yielding to the timer.
        tokio::time::timeout(Duration::from_millis(0), gate.wait())
            .await
            .expect("an open gate does not wait");
        assert_eq!(gate.holds(), 0);
    }

    #[tokio::test]
    async fn a_launch_waits_while_a_hold_is_in_place() {
        let gate = LaunchGate::new();
        let hold = gate.hold();
        assert_eq!(gate.holds(), 1);

        let released = Arc::new(AtomicBool::new(false));
        let waiter = {
            let (gate, released) = (gate.clone(), Arc::clone(&released));
            tokio::spawn(async move {
                gate.wait().await;
                assert!(released.load(Ordering::SeqCst), "it went ahead too early");
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished());

        released.store(true, Ordering::SeqCst);
        drop(hold);
        tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("the launch went ahead")
            .unwrap();
        assert_eq!(gate.holds(), 0);
    }

    #[tokio::test]
    async fn the_gate_opens_only_when_every_hold_is_gone() {
        let gate = LaunchGate::new();
        let (first, second) = (gate.hold(), gate.hold());
        let waiter = {
            let gate = gate.clone();
            tokio::spawn(async move { gate.wait().await })
        };
        drop(first);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished(), "one hold is still in place");
        drop(second);
        tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("the launch went ahead")
            .unwrap();
    }

    // "A failure in it never blocks a launch": a task that panics while it holds the gate still
    // releases it.
    #[tokio::test]
    async fn a_panicking_task_still_releases_its_hold() {
        let gate = LaunchGate::new();
        let hold = gate.hold();
        let task = tokio::spawn(async move {
            let _hold = hold;
            panic!("the work failed");
        });
        assert!(task.await.is_err());
        tokio::time::timeout(Duration::from_secs(5), gate.wait())
            .await
            .expect("the gate opened");
    }

    #[test]
    fn the_process_gate_is_one_gate() {
        assert!(std::ptr::eq(launch_gate(), launch_gate()));
    }
}
