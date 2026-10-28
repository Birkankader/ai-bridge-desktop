//! The in-memory cache of parsed session histories.
//!
//! Ports `backend/src/core/features/sessionHistoryCache.ts` and `sessionHistoryCache.test.ts`.
//! Building the paged view of a session costs the whole transcript (read, parse, inject the
//! subagent progress, filter the active chain), so scrolling up through a huge session must not
//! repeat it for every page of ~50 messages. Completed snapshots are kept under an estimated byte
//! budget and a session-count cap, least recently used out first; one read is shared by every
//! caller asking for the same version of the same file.
//!
//! Differences from the TypeScript that follow from Rust, not from a decision:
//!
//! * a value is a `Vec<serde_json::Value>` behind an `Arc`, so "the caller gets the same array" is
//!   `Arc::ptr_eq`;
//! * the pending read is a [`tokio::sync::OnceCell`] shared by the callers, which gives the
//!   TypeScript promise's behaviour: one load, every waiter sees its result (failure included),
//!   and a failure is not remembered - the next call loads again;
//! * the two JavaScript-object-graph tests (shared references counted once, cycles) have no
//!   counterpart: a `Value` is a tree.

use super::js::js_len;
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::OnceCell;

/// Estimated retained payload budget, not a process RSS or in-flight read limit.
pub const SESSION_HISTORY_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;

/// How many completed snapshots are kept.
pub const SESSION_HISTORY_CACHE_MAX_SESSIONS: usize = 4;

/// A parsed history, shared by everyone who asked for it.
pub type History = Arc<Vec<Value>>;

/// Why a load failed. Shared by every caller that waited on the same load.
pub type LoadError = Arc<io::Error>;

/// What a load produced, and whether it may be remembered.
pub struct Loaded {
    pub value: Vec<Value>,
    /// False when the data may not match the fingerprint it was loaded under (a file changed or
    /// went missing during the read).
    pub cacheable: bool,
}

/// Estimate the retained size of `roots`, stopping once `limit` is passed (the answer is then
/// `limit + 1`). Walks the parsed JSON without serializing it.
fn walk(mut bytes: usize, mut pending: Vec<&Value>, limit: usize) -> usize {
    let over = limit.saturating_add(1);
    if bytes > limit {
        return over;
    }
    while let Some(current) = pending.pop() {
        match current {
            Value::String(text) => bytes += 24 + js_len(text) * 2,
            Value::Array(items) => {
                bytes += 32 + items.len() * 8;
                if bytes > limit {
                    return over;
                }
                pending.extend(items);
            }
            Value::Object(map) => {
                bytes += 32;
                for (key, value) in map {
                    bytes += 48 + js_len(key) * 2;
                    if bytes > limit {
                        return over;
                    }
                    pending.push(value);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => bytes += 8,
        }
        if bytes > limit {
            return over;
        }
    }
    bytes
}

/// The estimated retained size of a history (an array of entries).
pub fn estimate_history_bytes(history: &[Value], limit: usize) -> usize {
    walk(32 + history.len() * 8, history.iter().collect(), limit)
}

/// The estimated retained size of one JSON value.
pub fn estimate_value_bytes(value: &Value, limit: usize) -> usize {
    walk(0, vec![value], limit)
}

struct Snapshot {
    key: String,
    fingerprint: String,
    value: History,
    bytes: usize,
}

struct Loading {
    fingerprint: String,
    /// Identifies this load among later ones for the same key, so a late completion can tell it
    /// has been superseded.
    id: u64,
    cell: Arc<OnceCell<Result<History, LoadError>>>,
}

#[derive(Default)]
struct State {
    /// Least recently used first.
    snapshots: Vec<Snapshot>,
    loading: HashMap<String, Loading>,
    bytes: usize,
}

impl State {
    fn invalidate(&mut self, key: &str) {
        if let Some(position) = self.snapshots.iter().position(|s| s.key == key) {
            self.bytes -= self.snapshots.remove(position).bytes;
        }
        // Existing callers still receive their result; it can no longer repopulate the cache after
        // a missing/unreadable file or a newer request supersedes it.
        self.loading.remove(key);
    }
}

/// LRU for completed snapshots, with one shared read per current file version.
pub struct SessionHistoryCache {
    max_bytes: usize,
    max_sessions: usize,
    state: Mutex<State>,
    next_load: AtomicU64,
}

impl Default for SessionHistoryCache {
    fn default() -> Self {
        Self::new(
            SESSION_HISTORY_CACHE_MAX_BYTES,
            SESSION_HISTORY_CACHE_MAX_SESSIONS,
        )
    }
}

impl SessionHistoryCache {
    pub fn new(max_bytes: usize, max_sessions: usize) -> Self {
        Self {
            max_bytes,
            max_sessions,
            state: Mutex::new(State::default()),
            next_load: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The estimated size of everything retained.
    pub fn estimated_bytes(&self) -> usize {
        self.lock().bytes
    }

    pub fn invalidate(&self, key: &str) {
        self.lock().invalidate(key);
    }

    /// The history for `key` at `fingerprint`: the retained snapshot if it is that version, else
    /// the load already running for that version, else a new load.
    ///
    /// A rejected load is not cached; `load` runs again on the next call.
    pub async fn get_or_load<F, Fut>(
        &self,
        key: &str,
        fingerprint: &str,
        load: F,
    ) -> Result<History, LoadError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = io::Result<Loaded>>,
    {
        let (cell, id) = {
            let mut state = self.lock();
            if let Some(position) = state
                .snapshots
                .iter()
                .position(|s| s.key == key && s.fingerprint == fingerprint)
            {
                // Most recently used goes last.
                let snapshot = state.snapshots.remove(position);
                let value = Arc::clone(&snapshot.value);
                state.snapshots.push(snapshot);
                return Ok(value);
            }
            match state.loading.get(key) {
                Some(pending) if pending.fingerprint == fingerprint => {
                    (Arc::clone(&pending.cell), pending.id)
                }
                _ => {
                    state.invalidate(key);
                    let id = self.next_load.fetch_add(1, Ordering::Relaxed);
                    let cell = Arc::new(OnceCell::new());
                    state.loading.insert(
                        key.to_owned(),
                        Loading {
                            fingerprint: fingerprint.to_owned(),
                            id,
                            cell: Arc::clone(&cell),
                        },
                    );
                    (cell, id)
                }
            }
        };
        cell.get_or_init(|| self.finish_load(key, fingerprint, id, load))
            .await
            .clone()
    }

    async fn finish_load<F, Fut>(
        &self,
        key: &str,
        fingerprint: &str,
        id: u64,
        load: F,
    ) -> Result<History, LoadError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = io::Result<Loaded>>,
    {
        let outcome = load().await;
        let mut state = self.lock();
        let current = state.loading.get(key).is_some_and(|l| l.id == id);
        let result = match outcome {
            Ok(Loaded { value, cacheable }) => {
                let value = Arc::new(value);
                if cacheable && current {
                    self.retain(&mut state, key, fingerprint, &value);
                }
                Ok(value)
            }
            Err(error) => Err(Arc::new(error)),
        };
        if current {
            state.loading.remove(key);
        }
        result
    }

    fn retain(&self, state: &mut State, key: &str, fingerprint: &str, value: &History) {
        let bytes = estimate_history_bytes(value, self.max_bytes);
        // Oversized histories remain complete for the caller, but do not evict useful small
        // snapshots just to be immediately evicted themselves.
        if bytes > self.max_bytes || self.max_sessions == 0 {
            return;
        }
        while state.snapshots.len() >= self.max_sessions || state.bytes + bytes > self.max_bytes {
            let Some(oldest) = state.snapshots.first().map(|s| s.key.clone()) else {
                break;
            };
            state.invalidate(&oldest);
        }
        state.snapshots.push(Snapshot {
            key: key.to_owned(),
            fingerprint: fingerprint.to_owned(),
            value: Arc::clone(value),
            bytes,
        });
        state.bytes += bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::oneshot;

    fn ok(value: Vec<Value>) -> io::Result<Loaded> {
        Ok(Loaded {
            value,
            cacheable: true,
        })
    }

    /// A load that counts how often it ran.
    fn counting(
        reads: &Arc<AtomicUsize>,
        value: Vec<Value>,
    ) -> impl FnOnce() -> std::future::Ready<io::Result<Loaded>> {
        let reads = Arc::clone(reads);
        move || {
            reads.fetch_add(1, Ordering::SeqCst);
            std::future::ready(ok(value))
        }
    }

    #[tokio::test]
    async fn evicts_by_byte_budget_using_the_access_order_not_only_the_session_count() {
        let value = vec![json!({ "text": "small history" })];
        let bytes = estimate_history_bytes(&value, usize::MAX);
        let cache = SessionHistoryCache::new(bytes * 2, 4);
        let reads = Arc::new(AtomicUsize::new(0));
        for key in ["a", "b", "a", "c"] {
            cache
                .get_or_load(key, "v1", counting(&reads, value.clone()))
                .await
                .unwrap();
        }
        assert_eq!(cache.estimated_bytes(), bytes * 2);
        cache
            .get_or_load("a", "v1", counting(&reads, value.clone()))
            .await
            .unwrap();
        assert_eq!(reads.load(Ordering::SeqCst), 3);
        cache
            .get_or_load("b", "v1", counting(&reads, value.clone()))
            .await
            .unwrap();
        assert_eq!(reads.load(Ordering::SeqCst), 4);
        assert!(cache.estimated_bytes() <= bytes * 2);
    }

    #[tokio::test]
    async fn keeps_the_session_count_cap_as_well_as_the_byte_cap() {
        let cache = SessionHistoryCache::new(10_000, 2);
        let reads = Arc::new(AtomicUsize::new(0));
        for key in ["a", "b", "c", "a"] {
            cache
                .get_or_load(key, "v1", counting(&reads, Vec::new()))
                .await
                .unwrap();
        }
        assert_eq!(reads.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn returns_oversized_histories_intact_without_evicting_a_small_cached_session() {
        let cache = SessionHistoryCache::new(1024, 4);
        let small_reads = Arc::new(AtomicUsize::new(0));
        let large_reads = Arc::new(AtomicUsize::new(0));
        let small = vec![json!({ "unknownField": { "intact": true } })];
        let large = vec![json!({ "text": "x".repeat(1024), "original": { "nested": [1, 2, 3] } })];

        cache
            .get_or_load("small", "v1", counting(&small_reads, small.clone()))
            .await
            .unwrap();
        let bytes = cache.estimated_bytes();
        let loaded = cache
            .get_or_load("large", "v1", counting(&large_reads, large.clone()))
            .await
            .unwrap();
        assert_eq!(*loaded, large);
        cache
            .get_or_load("large", "v1", counting(&large_reads, large))
            .await
            .unwrap();
        cache
            .get_or_load("small", "v1", counting(&small_reads, small))
            .await
            .unwrap();
        assert_eq!(large_reads.load(Ordering::SeqCst), 2);
        assert_eq!(small_reads.load(Ordering::SeqCst), 1);
        assert_eq!(cache.estimated_bytes(), bytes);
    }

    type Gate = oneshot::Sender<io::Result<Vec<Value>>>;
    type Pending = tokio::task::JoinHandle<Result<History, LoadError>>;

    /// A load that parks until the test releases it with the result it should return.
    fn spawn_gated(
        cache: &Arc<SessionHistoryCache>,
        key: &'static str,
        fingerprint: &'static str,
        reads: &Arc<AtomicUsize>,
    ) -> (Pending, Gate) {
        let (release, gate) = oneshot::channel::<io::Result<Vec<Value>>>();
        let (cache, reads) = (Arc::clone(cache), Arc::clone(reads));
        let task = tokio::spawn(async move {
            cache
                .get_or_load(key, fingerprint, || async move {
                    reads.fetch_add(1, Ordering::SeqCst);
                    gate.await.unwrap().map(|value| Loaded {
                        value,
                        cacheable: true,
                    })
                })
                .await
        });
        (task, release)
    }

    /// A request that must join a load already running: its own `load` never runs.
    fn spawn_joining(
        cache: &Arc<SessionHistoryCache>,
        key: &'static str,
        fingerprint: &'static str,
    ) -> Pending {
        let cache = Arc::clone(cache);
        tokio::spawn(async move {
            cache
                .get_or_load(key, fingerprint, || async {
                    unreachable!("it joins the load that is already running")
                })
                .await
        })
    }

    /// Let the spawned tasks run until each parks.
    async fn settle() {
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn shares_one_pending_read_and_allows_retry_after_rejection() {
        let cache = Arc::new(SessionHistoryCache::default());
        let reads = Arc::new(AtomicUsize::new(0));
        let (first, release) = spawn_gated(&cache, "a", "v1", &reads);
        settle().await;
        let second = spawn_joining(&cache, "a", "v1");
        settle().await;
        release
            .send(Err(io::Error::other("temporary read failure")))
            .unwrap();
        assert_eq!(
            first.await.unwrap().unwrap_err().to_string(),
            "temporary read failure"
        );
        assert_eq!(
            second.await.unwrap().unwrap_err().to_string(),
            "temporary read failure"
        );
        assert_eq!(reads.load(Ordering::SeqCst), 1);

        let retried = cache
            .get_or_load("a", "v1", || async { ok(vec![json!("retry")]) })
            .await
            .unwrap();
        assert_eq!(*retried, vec![json!("retry")]);
    }

    #[tokio::test]
    async fn an_older_completion_does_not_overwrite_a_newer_snapshot() {
        let cache = Arc::new(SessionHistoryCache::default());
        let reads = Arc::new(AtomicUsize::new(0));
        let (old, release_old) = spawn_gated(&cache, "a", "v1", &reads);
        settle().await;
        let current = cache
            .get_or_load("a", "v2", || async { ok(vec![json!("current")]) })
            .await
            .unwrap();
        release_old.send(Ok(vec![json!("old")])).unwrap();
        assert_eq!(*old.await.unwrap().unwrap(), vec![json!("old")]);

        let unexpected = Arc::new(AtomicUsize::new(0));
        let again = cache
            .get_or_load("a", "v2", counting(&unexpected, Vec::new()))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&again, &current));
        assert_eq!(unexpected.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn an_old_failure_cannot_remove_a_newer_pending_read() {
        let cache = Arc::new(SessionHistoryCache::default());
        let reads = Arc::new(AtomicUsize::new(0));
        let (old, fail_old) = spawn_gated(&cache, "a", "v1", &reads);
        settle().await;
        let (new, finish_new) = spawn_gated(&cache, "a", "v2", &reads);
        settle().await;
        fail_old.send(Err(io::Error::other("old failure"))).unwrap();
        assert_eq!(old.await.unwrap().unwrap_err().to_string(), "old failure");

        // The v2 read is still pending: a new caller joins it instead of starting another.
        let joined = spawn_joining(&cache, "a", "v2");
        settle().await;
        finish_new.send(Ok(vec![json!("new")])).unwrap();
        assert_eq!(*new.await.unwrap().unwrap(), vec![json!("new")]);
        assert_eq!(*joined.await.unwrap().unwrap(), vec![json!("new")]);
        assert_eq!(reads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn does_not_retain_a_snapshot_changed_during_its_read_or_explicitly_invalidated() {
        let cache = Arc::new(SessionHistoryCache::default());
        let reads = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let reads = Arc::clone(&reads);
            cache
                .get_or_load("a", "v1", move || async move {
                    reads.fetch_add(1, Ordering::SeqCst);
                    Ok(Loaded {
                        value: vec![json!("changing")],
                        cacheable: false,
                    })
                })
                .await
                .unwrap();
        }
        assert_eq!(reads.load(Ordering::SeqCst), 2);

        let (request, release) = spawn_gated(&cache, "a", "v1", &reads);
        settle().await;
        cache.invalidate("a");
        release.send(Ok(vec![json!("deleted")])).unwrap();
        request.await.unwrap().unwrap();
        assert_eq!(cache.estimated_bytes(), 0);
    }

    #[tokio::test]
    async fn releases_the_old_weight_when_a_snapshot_is_replaced() {
        let cache = SessionHistoryCache::default();
        cache
            .get_or_load("a", "v1", || async { ok(vec![json!("long".repeat(100))]) })
            .await
            .unwrap();
        let value = vec![json!("short")];
        cache
            .get_or_load("a", "v2", || async { ok(value.clone()) })
            .await
            .unwrap();
        assert_eq!(
            cache.estimated_bytes(),
            estimate_history_bytes(&value, usize::MAX)
        );
        cache.invalidate("a");
        assert_eq!(cache.estimated_bytes(), 0);
    }

    #[test]
    fn counts_nested_data_and_utf16_strings_without_dropping_fields() {
        let value = vec![
            json!({ "unfamiliar": { "content": "😀".repeat(20), "extra": [true, 123, null] } }),
        ];
        let original = serde_json::to_string(&value).unwrap();
        assert!(estimate_history_bytes(&value, usize::MAX) > 80);
        assert_eq!(estimate_history_bytes(&value, 80), 81);
        assert_eq!(serde_json::to_string(&value).unwrap(), original);
    }

    #[test]
    fn a_single_value_is_measured_like_the_same_value_in_a_history() {
        let value = json!({ "a": "text", "b": [1, 2] });
        let alone = estimate_value_bytes(&value, usize::MAX);
        let in_history = estimate_history_bytes(std::slice::from_ref(&value), usize::MAX);
        assert_eq!(in_history, alone + 32 + 8);
    }
}
