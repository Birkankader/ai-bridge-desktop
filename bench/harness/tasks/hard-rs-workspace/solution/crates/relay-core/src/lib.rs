//! Delivering one message: the attempts, the retries after a transient failure, and the pauses
//! between them.
//!
//! The transport (how a message reaches the server) and the clock (how a pause is waited for)
//! are traits, so that `relay-cli` can bring real ones and tests can bring fakes. This crate
//! knows nothing about config files or command lines: everything it needs is in a [`Policy`].

use std::fmt;

/// How messages are delivered. `Policy::default()` has the same values as the defaults of
/// relay's config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// How long one attempt may take, in milliseconds.
    pub timeout_ms: u64,
    /// The pause before the first retry, in milliseconds. It doubles before each retry after
    /// that, up to [`MAX_PAUSE_MS`].
    pub backoff_ms: u64,
    /// How many times a message is tried again after a transient failure; 0 means it is tried
    /// once.
    pub retry_limit: u32,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { timeout_ms: 2000, backoff_ms: 250, retry_limit: 3 }
    }
}

/// The longest pause before a retry, in milliseconds, however many retries came before it.
pub const MAX_PAUSE_MS: u64 = 30_000;

/// Why one attempt failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    /// The server could not be reached or did not answer in time; trying again may work.
    Transient(String),
    /// The server refused the message; trying again will not help.
    Permanent(String),
}

/// Sends a message to the server, once.
pub trait Transport {
    fn send(&mut self, message: &str, timeout_ms: u64) -> Result<(), SendError>;
}

/// Waits.
pub trait Sleep {
    fn sleep(&mut self, ms: u64);
}

/// A message that reached the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivered {
    /// The attempts it took, the successful one included.
    pub attempts: u32,
}

/// A message that did not reach the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeliveryError {
    /// The server refused it; it was not tried again.
    Rejected { attempts: u32, reason: String },
    /// Every attempt failed with a transient error; `reason` is the last one's.
    GaveUp { attempts: u32, reason: String },
}

impl fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeliveryError::Rejected { attempts, reason } => {
                write!(f, "rejected on attempt {attempts}: {reason}")
            }
            DeliveryError::GaveUp { attempts, reason } => {
                write!(f, "gave up after attempt {attempts}: {reason}")
            }
        }
    }
}

impl std::error::Error for DeliveryError {}

/// Delivers `message`. This is relay's retry loop:
///
/// 1. Each attempt is one `transport.send(message, policy.timeout_ms)`.
/// 2. Success ends the delivery: `Ok(Delivered { attempts })`.
/// 3. A permanent failure ends it at once: `Err(DeliveryError::Rejected { .. })`.
/// 4. After a transient failure the message is tried again, up to `policy.retry_limit` times
///    (so at most `retry_limit + 1` attempts in all). Before retry `k` (counting from 1) the loop pauses for
///    `backoff_ms × 2^(k−1)` milliseconds, but never more than [`MAX_PAUSE_MS`], with one call
///    of `sleep.sleep`. There is no pause before the first attempt.
/// 5. When the last allowed attempt fails with a transient error, the result is
///    `Err(DeliveryError::GaveUp { attempts, reason })` with that error's reason, and there is no
///    pause after it.
pub fn deliver(
    policy: &Policy,
    message: &str,
    transport: &mut dyn Transport,
    sleep: &mut dyn Sleep,
) -> Result<Delivered, DeliveryError> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        match transport.send(message, policy.timeout_ms) {
            Ok(()) => return Ok(Delivered { attempts }),
            Err(SendError::Permanent(reason)) => {
                return Err(DeliveryError::Rejected { attempts, reason });
            }
            Err(SendError::Transient(reason)) => {
                if attempts > policy.retry_limit {
                    return Err(DeliveryError::GaveUp { attempts, reason });
                }
                sleep.sleep(pause(policy.backoff_ms, attempts));
            }
        }
    }
}

/// The pause before retry `retry` (counting from 1): `backoff_ms × 2^(retry−1)`, at most
/// [`MAX_PAUSE_MS`].
fn pause(backoff_ms: u64, retry: u32) -> u64 {
    let factor = 1u64.checked_shl(retry - 1).unwrap_or(u64::MAX);
    backoff_ms.saturating_mul(factor).min(MAX_PAUSE_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails transiently `failures` times, then succeeds.
    struct Flaky {
        failures: u32,
        calls: u32,
    }

    impl Transport for Flaky {
        fn send(&mut self, _message: &str, _timeout_ms: u64) -> Result<(), SendError> {
            self.calls += 1;
            if self.calls <= self.failures {
                Err(SendError::Transient(format!("down ({})", self.calls)))
            } else {
                Ok(())
            }
        }
    }

    struct Refuses;

    impl Transport for Refuses {
        fn send(&mut self, _message: &str, _timeout_ms: u64) -> Result<(), SendError> {
            Err(SendError::Permanent("too long".into()))
        }
    }

    #[derive(Default)]
    struct Pauses(Vec<u64>);

    impl Sleep for Pauses {
        fn sleep(&mut self, ms: u64) {
            self.0.push(ms);
        }
    }

    #[test]
    fn first_attempt_succeeds() {
        let mut pauses = Pauses::default();
        let result = deliver(&Policy::default(), "hi", &mut Flaky { failures: 0, calls: 0 }, &mut pauses);
        assert_eq!(result, Ok(Delivered { attempts: 1 }));
        assert!(pauses.0.is_empty());
    }

    #[test]
    fn retries_with_doubling_pauses() {
        let policy = Policy { backoff_ms: 100, ..Policy::default() };
        let mut pauses = Pauses::default();
        let result = deliver(&policy, "hi", &mut Flaky { failures: 3, calls: 0 }, &mut pauses);
        assert_eq!(result, Ok(Delivered { attempts: 4 }));
        assert_eq!(pauses.0, vec![100, 200, 400]);
    }

    #[test]
    fn gives_up_after_the_last_retry() {
        let mut pauses = Pauses::default();
        let mut transport = Flaky { failures: 10, calls: 0 };
        let result = deliver(&Policy::default(), "hi", &mut transport, &mut pauses);
        assert_eq!(result, Err(DeliveryError::GaveUp { attempts: 4, reason: "down (4)".into() }));
        assert_eq!(transport.calls, 4);
        assert_eq!(pauses.0, vec![250, 500, 1000]);
    }

    #[test]
    fn pauses_are_capped() {
        let policy = Policy { backoff_ms: 10_000, ..Policy::default() };
        let mut pauses = Pauses::default();
        let result = deliver(&policy, "hi", &mut Flaky { failures: 3, calls: 0 }, &mut pauses);
        assert_eq!(result, Ok(Delivered { attempts: 4 }));
        assert_eq!(pauses.0, vec![10_000, 20_000, MAX_PAUSE_MS]);
    }

    #[test]
    fn retry_limit_sets_the_number_of_retries() {
        let policy = Policy { retry_limit: 0, ..Policy::default() };
        let mut pauses = Pauses::default();
        let result = deliver(&policy, "hi", &mut Flaky { failures: 1, calls: 0 }, &mut pauses);
        assert_eq!(result, Err(DeliveryError::GaveUp { attempts: 1, reason: "down (1)".into() }));
        assert!(pauses.0.is_empty());

        let policy = Policy { retry_limit: 6, backoff_ms: 1000, ..Policy::default() };
        let result = deliver(&policy, "hi", &mut Flaky { failures: 6, calls: 0 }, &mut pauses);
        assert_eq!(result, Ok(Delivered { attempts: 7 }));
        assert_eq!(pauses.0, vec![1000, 2000, 4000, 8000, 16_000, MAX_PAUSE_MS]);
    }

    #[test]
    fn permanent_failures_are_not_retried() {
        let mut pauses = Pauses::default();
        let result = deliver(&Policy::default(), "hi", &mut Refuses, &mut pauses);
        assert_eq!(result, Err(DeliveryError::Rejected { attempts: 1, reason: "too long".into() }));
        assert!(pauses.0.is_empty());
    }
}
