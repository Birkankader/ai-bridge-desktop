//! The wall clock the scheduler compares `sendAt` with.
//!
//! The timers of the engine are Tokio's (monotonic); `sendAt` is a date. When a timer ends the
//! engine asks the wall clock whether the date has really come (`Date.now()` in the Node code), so
//! a clock that moved backwards, or a wait that was cut in parts, re-arms instead of sending early.
//! The clock is a seam so that a test with a paused runtime can move both together.

use crate::time::now_millis;
use std::sync::atomic::{AtomicI64, Ordering};

/// `Date.now()`
pub trait WallClock: Send + Sync {
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
}

/// The system's clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl WallClock for SystemClock {
    fn now_ms(&self) -> i64 {
        now_millis()
    }
}

/// A clock that starts at a date and then follows Tokio's own: with `tokio::time::pause()` it
/// moves exactly as `tokio::time::advance` moves the runtime. [`ElapsedClock::skew`] moves it on
/// its own, the way a user changing the date does.
#[derive(Debug)]
pub struct ElapsedClock {
    start_ms: i64,
    since: tokio::time::Instant,
    skew_ms: AtomicI64,
}

impl ElapsedClock {
    pub fn new(start_ms: i64) -> Self {
        Self {
            start_ms,
            since: tokio::time::Instant::now(),
            skew_ms: AtomicI64::new(0),
        }
    }

    /// Move the clock by `delta_ms` (negative: back) without the runtime noticing.
    pub fn skew(&self, delta_ms: i64) {
        self.skew_ms.fetch_add(delta_ms, Ordering::SeqCst);
    }
}

impl WallClock for ElapsedClock {
    fn now_ms(&self) -> i64 {
        self.start_ms
            + self.since.elapsed().as_millis() as i64
            + self.skew_ms.load(Ordering::SeqCst)
    }
}
