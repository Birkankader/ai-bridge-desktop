//! One gateway's "too many requests" shared by every request the app sends it.
//!
//! A chat, its delegated children, a summary and a title can all be asking one gateway at once. When
//! it answers one of them with HTTP 429, each request backing off on its own count keeps the rest
//! hammering it, and they all come back together when their waits end. Instead the 429 is kept
//! here, per endpoint and provider profile: until the wait it asked for (its `Retry-After`, or a
//! backoff that grows with each 429 that came after the last one was known) has passed, no request
//! to that gateway goes out, and after it they go one at a time, [`SPACING`] apart, until one is
//! answered. The first answer clears the gate.
//!
//! In memory only: a restart starts with no gate. Simulated profiles keep their own clock and skip it.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How far apart requests go out after a 429, until one of them is answered.
pub(crate) const SPACING: Duration = Duration::from_secs(1);
/// The longest one wait lasts; a longer `Retry-After` is the turn's to wait out.
const CAP: Duration = Duration::from_secs(60);
/// A gate nobody has used for this long is forgotten, strikes and all.
const IDLE: Duration = Duration::from_secs(120);

#[derive(Debug)]
struct Gate {
    /// No request goes out before this.
    until: Instant,
    /// 429s in a row, each counted only when its request went out after the one before it was known.
    strikes: u32,
    /// When the last strike was counted.
    struck_at: Instant,
}

static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());

/// The gate of one gateway as one provider profile reaches it: its own key may have its own limit.
pub(crate) fn key(endpoint: &str, profile_id: &str) -> String {
    format!("{endpoint}\n{profile_id}")
}

/// How long a request to this gateway waits before it goes, its place in line taken. `None`: it
/// goes now, with no gate or with the gate's wait over and nobody ahead of it.
pub(crate) fn turn(key: &str, now: Instant) -> Option<Duration> {
    let mut gates = super::lock(&GATES);
    let gate = gates.get_mut(key)?;
    if gate.until + IDLE < now {
        gates.remove(key);
        return None;
    }
    let start = gate.until.max(now);
    gate.until = start + SPACING;
    (start > now).then(|| start - now)
}

/// A request sent at `sent_at` was answered 429 at `now`. The gate closes for the wait the gateway
/// asked for or, without one, for a backoff of 1, 2, 4 … seconds by the strikes, capped at a minute;
/// the answer is that wait, for the request's own retry.
pub(crate) fn limited(key: &str, sent_at: Instant, now: Instant, asked: Option<u64>) -> Duration {
    let mut gates = super::lock(&GATES);
    let gate = gates.entry(key.to_owned()).or_insert(Gate {
        until: now,
        strikes: 0,
        struck_at: sent_at,
    });
    // A 429 to a request that went out before the last one was known is the same burst.
    if gate.strikes == 0 || sent_at >= gate.struck_at {
        gate.strikes = gate.strikes.saturating_add(1);
        gate.struck_at = now;
    }
    let wait = match asked {
        Some(seconds) => Duration::from_secs(seconds),
        None => {
            let backoff = Duration::from_secs(1u64 << (gate.strikes - 1).min(6));
            backoff + Duration::from_millis(u64::from(uuid::Uuid::new_v4().as_bytes()[0]) % 500)
        }
    }
    .min(CAP);
    gate.until = gate.until.max(now + wait);
    wait
}

/// The gateway answered: whoever is still in line goes at their place, and the next request at once.
pub(crate) fn answered(key: &str) {
    super::lock(&GATES).remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> String {
        key(
            &format!("http://gate.test/{name}"),
            &uuid::Uuid::new_v4().to_string(),
        )
    }

    #[test]
    fn a_gateway_with_no_429_holds_nothing() {
        let key = fresh("open");
        assert_eq!(turn(&key, Instant::now()), None);
        answered(&key);
        assert_eq!(turn(&key, Instant::now()), None);
    }

    #[test]
    fn a_429_holds_every_request_for_its_wait_then_lets_them_go_one_at_a_time() {
        let key = fresh("held");
        let now = Instant::now();
        assert_eq!(limited(&key, now, now, Some(5)), Duration::from_secs(5));
        assert_eq!(turn(&key, now), Some(Duration::from_secs(5)));
        assert_eq!(turn(&key, now), Some(Duration::from_secs(6)));
        assert_eq!(turn(&key, now), Some(Duration::from_secs(7)));
        // An answer opens the gate for the next request; those in line keep their places.
        answered(&key);
        assert_eq!(turn(&key, now), None);
    }

    #[test]
    fn the_backoff_grows_with_429s_after_the_last_one_and_not_within_one_burst() {
        let key = fresh("burst");
        let sent = Instant::now();
        let first = limited(&key, sent, sent + Duration::from_millis(10), None);
        assert!(first >= Duration::from_secs(1) && first < Duration::from_millis(1500));
        // Three more requests of the same burst, sent before the first 429 was known.
        for _ in 0..3 {
            let wait = limited(&key, sent, sent + Duration::from_millis(20), None);
            assert!(wait < Duration::from_millis(1500), "{wait:?}");
        }
        // A request sent after it is a second strike, then a third.
        let later = sent + Duration::from_secs(2);
        let second = limited(&key, later, later, None);
        assert!(second >= Duration::from_secs(2) && second < Duration::from_millis(2500));
        let third = limited(
            &key,
            later + Duration::from_secs(3),
            later + Duration::from_secs(3),
            None,
        );
        assert!(third >= Duration::from_secs(4) && third < Duration::from_millis(4500));
        let mut wait = third;
        for step in 0..10 {
            let at = later + Duration::from_secs(10 + step);
            wait = limited(&key, at, at, None);
        }
        assert!(wait <= CAP);
        assert_eq!(limited(&key, later, later, Some(600)), CAP);
    }

    #[test]
    fn a_gate_nobody_used_for_two_minutes_is_forgotten() {
        let key = fresh("idle");
        let then = Instant::now();
        limited(&key, then, then, Some(1));
        let much_later = then + Duration::from_secs(1) + IDLE + Duration::from_secs(1);
        assert_eq!(turn(&key, much_later), None);
        // Forgotten: the next 429 starts the count again.
        let first = limited(&key, much_later, much_later, None);
        assert!(first < Duration::from_millis(1500));
    }

    #[test]
    fn each_profile_has_its_own_gate_at_the_same_endpoint() {
        let now = Instant::now();
        let one = key("http://gate.test/shared", &uuid::Uuid::new_v4().to_string());
        let other = key("http://gate.test/shared", &uuid::Uuid::new_v4().to_string());
        limited(&one, now, now, Some(9));
        assert_eq!(turn(&other, now), None);
        assert_eq!(turn(&one, now), Some(Duration::from_secs(9)));
    }
}
