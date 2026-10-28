//! A request that can be called off: the `AbortSignal` of the Node connection manager.
//!
//! `connections.getConnectionSignal(connectionId)` was aborted when the window's socket closed (or
//! the backend shut down), and `getMcpServers` checked it before it started anything new. This is
//! the same idea as a value: a flag that, once set, stays set, and that a task can wait on.

use std::sync::Arc;
use tokio::sync::watch;

#[derive(Clone)]
pub struct CancelSignal {
    tx: Arc<watch::Sender<bool>>,
    rx: watch::Receiver<bool>,
}

impl Default for CancelSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelSignal {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            tx: Arc::new(tx),
            rx,
        }
    }

    /// Call the request off. Idempotent; every clone sees it.
    pub fn cancel(&self) {
        self.tx.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    /// Completes when the signal is set (at once when it already is).
    pub async fn cancelled(&self) {
        let mut rx = self.rx.clone();
        // `wait_for` cannot fail while `self` holds the sender.
        let _ = rx.wait_for(|cancelled| *cancelled).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_signal_is_set_once_for_every_clone_and_stays_set() {
        let signal = CancelSignal::new();
        let clone = signal.clone();
        assert!(!signal.is_cancelled());
        signal.cancel();
        signal.cancel();
        assert!(clone.is_cancelled());
        // Waiting on a signal that is already set returns at once.
        clone.cancelled().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_waiter_wakes_when_the_signal_is_set_later() {
        let signal = CancelSignal::new();
        let waiter = tokio::spawn({
            let signal = signal.clone();
            async move { signal.cancelled().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        signal.cancel();
        waiter.await.unwrap();
    }
}
