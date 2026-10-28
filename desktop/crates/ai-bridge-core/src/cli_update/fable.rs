//! Fable availability probe.
//!
//! Ports `backend/src/core/features/fable-probe.ts` and its tests
//! (`features/__tests__/fable-probe.test.ts`).
//!
//! Fable 5 is a promotional model whose availability is decided per account by the server. The
//! `initialize` catalogue omits Fable for accounts that have not activated it, yet `--model fable`
//! still works for them (verified), so the catalogue alone cannot tell whether THIS account may
//! select Fable once the public promo window (`FABLE_PROMO_END`) has passed.
//!
//! The only reliable signal is a real call: there is no free or offline check (`set_model`
//! succeeds locally even for a nonexistent model, and `initialize` only lists entitled accounts).
//! So one genuine `--model fable` request runs, and a clean success means "this account can still
//! use Fable".
//!
//! Cost and latency are minimised with `--effort low` and `--exclude-dynamic-system-prompt-sections`,
//! and `--no-session-persistence` keeps the probe out of the user's session list. A real call still
//! costs a few cents (Fable is prepaid), so callers gate it behind the promo-window check and the
//! result is cached ([`FableProbeCache`]) instead of being probed per render.

use crate::cli::{CliContext, CliRuntime, ExecOptions};
use serde_json::Value;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// `PROBE_ARGS`
pub const PROBE_ARGS: [&str; 11] = [
    "-p",
    "Say OK",
    "--model",
    "fable",
    "--effort",
    "low",
    "--exclude-dynamic-system-prompt-sections",
    "--no-session-persistence",
    "--output-format",
    "json",
    // This probe asks one question of the model and reads the exit shape; it never calls a tool, so
    // the workspace's MCP servers are pure cost to it. Without this the probe starts every one of
    // them, and a server configured as `docker run` leaves its container behind (#363, measured:
    // one per probe). `--strict-mcp-config` restricts the session to the servers named by
    // `--mcp-config`, and none is passed, so it loads none at all.
    "--strict-mcp-config",
];

/// `timeout: 30_000`: the probe itself is about 6-10 s; the rest is headroom for a cold CLI start.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a probe result is trusted before we probe again (24 hours).
pub const FABLE_PROBE_TTL_MS: u64 = 24 * 60 * 60 * 1000;

/// The argv of the probe.
pub fn probe_args() -> Vec<String> {
    PROBE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

/// Run one real Fable call and report whether it succeeded for this account.
///
/// Fail-closed: any non-success result, unparseable output, or failed run (entitlement rejection,
/// timeout, missing CLI) yields `false`. We must never advertise a model the account cannot
/// actually select: a false positive surfaces Fable in the picker only for `set_model` to fail on
/// use.
pub async fn probe_fable_availability(
    cli: &CliRuntime,
    context: &CliContext,
    working_dir: Option<&str>,
) -> bool {
    let options = ExecOptions {
        cwd: working_dir.filter(|d| !d.is_empty()).map(PathBuf::from),
        timeout: Some(PROBE_TIMEOUT),
        ..ExecOptions::default()
    };
    let Ok(output) = cli.exec(context, &probe_args(), options).await else {
        return false;
    };
    result_succeeded(&output.stdout)
}

/// The result is the LAST json line - hooks and system lines may precede it.
fn result_succeeded(stdout: &str) -> bool {
    let Some(last) = stdout
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .next_back()
    else {
        return false;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(last) else {
        return false;
    };
    parsed.get("subtype").and_then(Value::as_str) == Some("success")
        && parsed.get("is_error") == Some(&Value::Bool(false))
}

#[derive(Debug, Clone, Copy)]
struct CacheEntry {
    available: bool,
    /// Epoch ms when the probe ran.
    checked_at: u64,
}

/// What [`FableProbeCache::get`] answers (`{ available, checkedAt, fromCache }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FableAvailability {
    pub available: bool,
    pub checked_at: u64,
    pub from_cache: bool,
}

/// Options of [`FableProbeCache::get`].
#[derive(Debug, Clone, Copy, Default)]
pub struct FableOptions {
    /// Bypass a valid cache.
    pub force: bool,
    /// The clock, epoch ms (tests); the system clock when absent.
    pub now: Option<u64>,
    /// The cache lifetime (tests); [`FABLE_PROBE_TTL_MS`] when absent.
    pub ttl_ms: Option<u64>,
}

/// Cached Fable availability for the account the CLI is signed in with.
#[derive(Default)]
pub struct FableProbeCache {
    entry: Mutex<Cached>,
}

/// The verdict, and how many times it has been dropped.
#[derive(Default)]
struct Cached {
    verdict: Option<CacheEntry>,
    /// Counts [`FableProbeCache::invalidate`]: a probe that started under an older count asked about
    /// an account that is no longer the signed-in one, and its answer is not stored.
    generation: u64,
}

impl FableProbeCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Serve a fresh (< TTL) cached result without probing; otherwise probe once and store the
    /// outcome (positive OR negative: a negative is cached too so ineligible accounts do not
    /// re-probe on every picker open). `force` bypasses a valid cache.
    ///
    /// Simultaneous callers each probe, as they did in Node.
    pub async fn get<F, Fut>(&self, options: FableOptions, probe: F) -> FableAvailability
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = bool>,
    {
        let now = options.now.unwrap_or_else(crate::protocol::now_ms);
        let ttl_ms = options.ttl_ms.unwrap_or(FABLE_PROBE_TTL_MS);

        if !options.force {
            let cached = self.lock().verdict;
            if let Some(entry) = cached {
                // `now - cache.checkedAt < ttlMs`, signed: a clock that went back is still fresh.
                if i128::from(now) - i128::from(entry.checked_at) < i128::from(ttl_ms) {
                    return FableAvailability {
                        available: entry.available,
                        checked_at: entry.checked_at,
                        from_cache: true,
                    };
                }
            }
        }

        let generation = self.lock().generation;
        let available = probe().await;
        {
            // An account switch while the probe ran dropped the cache: the answer is for the old
            // account, whoever asked gets it and nobody after them does.
            let mut cached = self.lock();
            if cached.generation == generation {
                cached.verdict = Some(CacheEntry {
                    available,
                    checked_at: now,
                });
            }
        }
        FableAvailability {
            available,
            checked_at: now,
            from_cache: false,
        }
    }

    /// Drop the cached probe result. Call on account switch: availability is per account, so a
    /// cached verdict from a previous account must not leak.
    pub fn invalidate(&self) {
        let mut cached = self.lock();
        cached.verdict = None;
        cached.generation += 1;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cached> {
        self.entry.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn success() -> String {
        serde_json::json!({ "type": "result", "subtype": "success", "is_error": false, "result": "OK" })
            .to_string()
    }

    #[test]
    fn the_probe_runs_the_fast_cheap_flags() {
        let args = probe_args();
        for expected in [
            "-p",
            "--model",
            "fable",
            "--effort",
            "low",
            "--exclude-dynamic-system-prompt-sections",
            "--no-session-persistence",
            "--output-format",
            "json",
        ] {
            assert!(args.iter().any(|a| a == expected), "{expected}");
        }
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag).unwrap();
            args[at + 1].clone()
        };
        assert_eq!(after("--model"), "fable");
        assert_eq!(after("--effort"), "low");
        assert_eq!(after("--output-format"), "json");
    }

    // Without this the probe starts every MCP server the workspace configures, and a `docker run`
    // server leaves its container behind afterwards (#363). Restricting to `--mcp-config` only
    // means "none" when no config is passed; passing one would put the servers back.
    #[test]
    fn the_probe_loads_no_mcp_server_because_it_never_calls_a_tool() {
        let args = probe_args();
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(!args.iter().any(|a| a == "--mcp-config"));
    }

    #[test]
    fn a_clean_success_result_is_available() {
        assert!(result_succeeded(&success()));
    }

    #[test]
    fn a_result_that_reports_an_error_is_not_available() {
        assert!(!result_succeeded(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#
        ));
        // `is_error` must be the boolean false, not merely absent.
        assert!(!result_succeeded(
            r#"{"type":"result","subtype":"success"}"#
        ));
    }

    #[test]
    fn the_last_json_line_is_the_result_when_hooks_precede_it() {
        let stdout = format!(
            "{}\n{}\n\n",
            r#"{"type":"system","subtype":"hook_started"}"#,
            success()
        );
        assert!(result_succeeded(&stdout));
    }

    #[test]
    fn unparseable_or_empty_output_fails_closed() {
        assert!(!result_succeeded("not json at all"));
        assert!(!result_succeeded(""));
        assert!(!result_succeeded("null"));
        assert!(!result_succeeded("[]"));
    }

    fn counting(
        count: &AtomicUsize,
        result: bool,
    ) -> impl FnOnce() -> std::future::Ready<bool> + '_ {
        move || {
            count.fetch_add(1, Ordering::SeqCst);
            std::future::ready(result)
        }
    }

    fn at(now: u64) -> FableOptions {
        FableOptions {
            now: Some(now),
            ..FableOptions::default()
        }
    }

    #[tokio::test]
    async fn probes_when_the_cache_is_empty_and_stores_the_result() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        let result = cache.get(at(1_000), counting(&count, true)).await;
        assert_eq!(
            result,
            FableAvailability {
                available: true,
                checked_at: 1_000,
                from_cache: false
            }
        );
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn serves_from_cache_within_the_ttl_without_re_probing() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        cache.get(at(1_000), counting(&count, true)).await;
        let second = cache
            .get(at(1_000 + FABLE_PROBE_TTL_MS - 1), counting(&count, true))
            .await;
        assert!(second.available && second.from_cache);
        assert_eq!(second.checked_at, 1_000);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    // `now - checkedAt < ttl` is signed in JavaScript: a clock that went back is still fresh.
    #[tokio::test]
    async fn a_clock_that_went_back_still_serves_from_cache() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        cache.get(at(5_000), counting(&count, true)).await;
        let earlier = cache.get(at(1_000), counting(&count, true)).await;
        assert!(earlier.from_cache);
        assert_eq!(earlier.checked_at, 5_000);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    // A probe that is under way when the account changes asked about the old account: its answer
    // must not be served to the new one.
    #[tokio::test]
    async fn a_probe_that_ran_through_an_account_switch_is_not_remembered() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        let answered = cache
            .get(at(1_000), || {
                count.fetch_add(1, Ordering::SeqCst);
                // The account watcher fires while the CLI is still answering.
                cache.invalidate();
                std::future::ready(true)
            })
            .await;
        // The caller that asked still gets what it waited for.
        assert!(answered.available && !answered.from_cache);
        // The next one probes afresh, for the account that is signed in now.
        let next = cache.get(at(1_001), counting(&count, false)).await;
        assert!(!next.available && !next.from_cache);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        // And that answer, given under the current account, is kept.
        assert!(
            cache
                .get(at(1_002), counting(&count, true))
                .await
                .from_cache
        );
    }

    #[tokio::test]
    async fn re_probes_once_the_ttl_has_elapsed() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        cache.get(at(1_000), counting(&count, true)).await;
        cache
            .get(at(1_000 + FABLE_PROBE_TTL_MS), counting(&count, true))
            .await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn caches_a_negative_result_too() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        let first = cache.get(at(1_000), counting(&count, false)).await;
        assert!(!first.available && !first.from_cache);
        let again = cache.get(at(2_000), counting(&count, false)).await;
        assert!(!again.available && again.from_cache);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn force_bypasses_a_valid_cache() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        cache.get(at(1_000), counting(&count, true)).await;
        cache
            .get(
                FableOptions {
                    force: true,
                    now: Some(1_500),
                    ..FableOptions::default()
                },
                counting(&count, true),
            )
            .await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn invalidating_drops_the_verdict_of_the_previous_account() {
        let cache = FableProbeCache::new();
        let count = AtomicUsize::new(0);
        cache.get(at(1_000), counting(&count, true)).await;
        cache.invalidate();
        let after = cache.get(at(1_100), counting(&count, false)).await;
        assert!(!after.available && !after.from_cache);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
