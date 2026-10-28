//! The resource panel: CPU and memory of the app and of every running `claude`, on demand.
//!
//! Ports `backend/src/core/features/runtime-resources.ts` and `runtime-resources.test.ts`
//! (the platform readers are in [`super::process_samples`]).
//!
//! **No timers.** Samples are taken only when a visible resource panel asks (`GET_RUNTIME_RESOURCES`):
//! simultaneous requests share one measurement, and a request within a second of the last one gets
//! that measurement back (with the queue and the number of windows brought up to date).
//!
//! CPU percent comes from two cumulative CPU-time readings: `(now - before) * 100 / elapsed`, so one
//! busy core is 100 and a tree on two cores can read 200. The first reading of a process has no
//! pair, so its CPU is `null`; so is any reading whose partner is older than five seconds (the
//! panel was hidden) or belongs to another process that reused the id. A figure that could not be
//! measured is `null`, never a made-up zero, and a partial tree is never presented as the whole
//! tree's memory.
//!
//! Time here is `tokio::time::Instant`, so tests that pause the Tokio clock decide what "a second
//! later" means; `sampledAt` is wall-clock time, as `Date.now()` was.

use super::limiter::BoxFuture;
use super::process_samples::{self, OwnUsage};
use super::runtime_tasks::RuntimeTasks;
use super::types::{RuntimeProcessUsage, RuntimeResources};
use crate::connections::Connections;
use crate::sessions::LiveSessions;
use crate::time::now_millis;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

/// A reading is reused for this long.
const FRESH: Duration = Duration::from_secs(1);
/// Two CPU readings further apart than this are not a pair (the panel was hidden in between).
const MAX_PAIR_GAP_MS: f64 = 5000.0;

/// One process as the operating system reports it. A figure it would not give is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSample {
    pub pid: u32,
    pub ppid: u32,
    pub rss_bytes: Option<u64>,
    pub cpu_seconds: Option<f64>,
    /// The creation time (Windows): a different identity under the same pid is a different process.
    pub identity: Option<String>,
}

/// `parseCpuTime`: `ps`'s `[dd-][hh:]mm:ss[.ff]` as seconds, `None` for anything else.
pub fn parse_cpu_time(value: &str) -> Option<f64> {
    static FORM: OnceLock<regex::Regex> = OnceLock::new();
    let form = FORM.get_or_init(|| {
        regex::Regex::new(r"^(?:([0-9]+)-)?(?:([0-9]+):)?([0-9]+):([0-9]+(?:\.[0-9]+)?)$")
            .expect("a valid pattern")
    });
    let parts = form.captures(value)?;
    let number = |index: usize| -> Option<f64> {
        parts
            .get(index)
            .map_or(Some(0.0), |part| part.as_str().parse().ok())
    };
    Some(number(1)? * 86_400.0 + number(2)? * 3_600.0 + number(3)? * 60.0 + number(4)?)
}

/// `parseProcessSamples`: the lines of `ps -axo pid=,ppid=,rss=,time=` (RSS in KiB). A line that
/// is not a complete sample is skipped, not shown as zero usage.
pub fn parse_process_samples(output: &str) -> Vec<ProcessSample> {
    let digits = |text: &str| -> Option<u64> {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    output
        .split('\n')
        .filter_map(|line| {
            let mut fields = crate::sessions::js::js_trim(line).split_whitespace();
            let (pid, ppid, rss, time) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            Some(ProcessSample {
                pid: u32::try_from(digits(pid)?).ok()?,
                ppid: u32::try_from(digits(ppid)?).ok()?,
                rss_bytes: Some(digits(rss)? * 1024),
                cpu_seconds: Some(parse_cpu_time(time)?),
                identity: None,
            })
        })
        .collect()
}

/// `processTree`: `root` and everything below it.
///
/// Windows keeps the original parent id after that process exits. If the id was reused, an older
/// process is not a child of the new CLI: a sample created before its recorded parent is skipped.
pub fn process_tree(root: u32, samples: &[ProcessSample]) -> Vec<&ProcessSample> {
    let by_pid: HashMap<u32, &ProcessSample> =
        samples.iter().map(|sample| (sample.pid, sample)).collect();
    let created = |sample: &ProcessSample| sample.identity.as_deref()?.parse::<u128>().ok();
    let mut by_parent: HashMap<u32, Vec<&ProcessSample>> = HashMap::new();
    for sample in samples {
        let parent = by_pid.get(&sample.ppid);
        if let (Some(child), Some(parent)) = (created(sample), parent.and_then(|p| created(p))) {
            if child < parent {
                continue;
            }
        }
        by_parent.entry(sample.ppid).or_default().push(sample);
    }
    let mut result = Vec::new();
    let mut pending = vec![root];
    let mut seen = HashSet::new();
    while let Some(pid) = pending.pop() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(sample) = by_pid.get(&pid) {
            result.push(*sample);
        }
        for child in by_parent.get(&pid).into_iter().flatten() {
            pending.push(child.pid);
        }
    }
    result
}

/// `cpuPercent`: `None` when the second reading is older or no time passed between them.
pub fn cpu_percent(previous: f64, current: f64, elapsed_ms: f64) -> Option<f64> {
    if elapsed_ms <= 0.0 || current < previous {
        return None;
    }
    Some((current - previous) * 100_000.0 / elapsed_ms)
}

/// Reads the trees under the given root pids (the `readProcesses` of the Node sampler).
pub type ReadProcesses =
    Arc<dyn Fn(Vec<u32>) -> BoxFuture<Result<Vec<ProcessSample>, String>> + Send + Sync>;
/// Reads this process's own CPU time and memory (`process.cpuUsage()`, `process.memoryUsage()`).
pub type ReadOwnUsage = Arc<dyn Fn() -> BoxFuture<Option<OwnUsage>> + Send + Sync>;

/// A cumulative CPU reading and when it was taken (milliseconds on the sampler's own clock).
#[derive(Clone)]
struct Reading {
    cpu_seconds: f64,
    at: f64,
    identity: Option<String>,
}

#[derive(Default)]
struct SamplerState {
    previous: HashMap<u32, Reading>,
    backend_previous: Option<(f64, f64)>,
    latest: Option<(RuntimeResources, Instant)>,
    pending: Option<watch::Receiver<Option<RuntimeResources>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Clears the in-flight marker even when the measurement is dropped half way, so the next request
/// measures again instead of waiting for ever.
struct Collecting<'a>(&'a Mutex<SamplerState>);

impl Drop for Collecting<'_> {
    fn drop(&mut self) {
        lock(self.0).pending = None;
    }
}

enum Role {
    Cached(Box<RuntimeResources>),
    Wait(watch::Receiver<Option<RuntimeResources>>),
    Collect(watch::Sender<Option<RuntimeResources>>),
}

/// No timers: snapshots are requested only by a visible resource panel.
pub struct RuntimeResourceSampler {
    tasks: Arc<RuntimeTasks>,
    sessions: Arc<LiveSessions>,
    connections: Arc<Connections>,
    read_processes: ReadProcesses,
    read_own_usage: ReadOwnUsage,
    /// The origin of the sampler's own clock.
    epoch: Instant,
    state: Mutex<SamplerState>,
}

impl RuntimeResourceSampler {
    /// The sampler of the app: it reads the operating system.
    pub fn new(
        tasks: Arc<RuntimeTasks>,
        sessions: Arc<LiveSessions>,
        connections: Arc<Connections>,
    ) -> Self {
        Self::with_readers(
            tasks,
            sessions,
            connections,
            Arc::new(|roots| {
                Box::pin(async move { process_samples::read_process_samples(&roots).await })
            }),
            Arc::new(|| Box::pin(process_samples::read_own_usage())),
        )
    }

    pub fn with_readers(
        tasks: Arc<RuntimeTasks>,
        sessions: Arc<LiveSessions>,
        connections: Arc<Connections>,
        read_processes: ReadProcesses,
        read_own_usage: ReadOwnUsage,
    ) -> Self {
        Self {
            tasks,
            sessions,
            connections,
            read_processes,
            read_own_usage,
            epoch: Instant::now(),
            state: Mutex::new(SamplerState::default()),
        }
    }

    /// A measurement: the one in flight if there is one, the last one if it is under a second old,
    /// a new one otherwise.
    pub async fn sample(&self) -> RuntimeResources {
        loop {
            match self.role() {
                Role::Cached(resources) => return *resources,
                Role::Wait(mut result) => loop {
                    if let Some(resources) = result.borrow().clone() {
                        return resources;
                    }
                    if result.changed().await.is_err() {
                        // The measurement that was running went away without an answer: take over.
                        break;
                    }
                },
                Role::Collect(announce) => {
                    let _collecting = Collecting(&self.state);
                    let resources = self.collect().await;
                    {
                        let mut state = lock(&self.state);
                        state.latest = Some((resources.clone(), Instant::now()));
                        state.pending = None;
                    }
                    announce.send_replace(Some(resources.clone()));
                    return resources;
                }
            }
        }
    }

    fn role(&self) -> Role {
        let mut state = lock(&self.state);
        if let Some(pending) = &state.pending {
            return Role::Wait(pending.clone());
        }
        if let Some((latest, at)) = &state.latest {
            if at.elapsed() < FRESH {
                let queue = self.tasks.limiter().snapshot();
                return Role::Cached(Box::new(RuntimeResources {
                    limit: queue.limit,
                    tasks: queue.tasks,
                    connected_views: self.connections.count(),
                    ..latest.clone()
                }));
            }
        }
        let (announce, result) = watch::channel(None);
        state.pending = Some(result);
        Role::Collect(announce)
    }

    fn millis(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    async fn collect(&self) -> RuntimeResources {
        self.tasks.ready().await;
        let sessions = self.sessions.get_runtime_sessions();
        let mut samples: Vec<ProcessSample> = Vec::new();
        let mut measurement_error = None;
        if !sessions.is_empty() {
            let roots = sessions.iter().map(|session| session.pid).collect();
            match (self.read_processes)(roots).await {
                Ok(read) => samples = read,
                Err(error) => measurement_error = Some(error),
            }
        }
        let own = (self.read_own_usage)().await;
        let at = self.millis();

        let mut state = lock(&self.state);
        let backend_cpu = match (own, state.backend_previous) {
            (Some(own), Some((cpu_seconds, before))) if at - before <= MAX_PAIR_GAP_MS => {
                cpu_percent(cpu_seconds, own.cpu_seconds, at - before)
            }
            _ => None,
        };
        state.backend_previous = own.map(|own| (own.cpu_seconds, at));

        let mut next_previous: HashMap<u32, Reading> = HashMap::new();
        let cli: Vec<RuntimeProcessUsage> = sessions
            .iter()
            .map(|session| {
                let tree = process_tree(session.pid, &samples);
                let mut measured_cpu = 0.0;
                let root_measured = tree.iter().any(|sample| sample.pid == session.pid);
                let mut complete_cpu = root_measured;
                for sample in &tree {
                    let measured = state
                        .previous
                        .get(&sample.pid)
                        .zip(sample.cpu_seconds)
                        .filter(|(prior, _)| {
                            prior.identity == sample.identity && at - prior.at <= MAX_PAIR_GAP_MS
                        })
                        .and_then(|(prior, cpu_seconds)| {
                            cpu_percent(prior.cpu_seconds, cpu_seconds, at - prior.at)
                        });
                    match measured {
                        Some(percent) => measured_cpu += percent,
                        None => complete_cpu = false,
                    }
                    if let Some(cpu_seconds) = sample.cpu_seconds {
                        next_previous.insert(
                            sample.pid,
                            Reading {
                                cpu_seconds,
                                at,
                                identity: sample.identity.clone(),
                            },
                        );
                    }
                }
                let whole_tree: Option<u64> = tree
                    .iter()
                    .map(|sample| sample.rss_bytes)
                    .sum::<Option<u64>>();
                RuntimeProcessUsage {
                    pid: session.pid,
                    session_id: Some(session.session_id.clone()),
                    working_dir: Some(session.working_dir.clone()),
                    cpu_percent: complete_cpu.then_some(measured_cpu),
                    rss_bytes: if root_measured { whole_tree } else { None },
                    process_count: tree.len(),
                }
            })
            .collect();
        state.previous = next_previous;
        drop(state);

        let queue = self.tasks.limiter().snapshot();
        RuntimeResources {
            limit: queue.limit,
            tasks: queue.tasks,
            sampled_at: now_millis(),
            connected_views: self.connections.count(),
            backend: RuntimeProcessUsage {
                pid: std::process::id(),
                session_id: None,
                working_dir: None,
                cpu_percent: backend_cpu,
                rss_bytes: own.map(|own| own.rss_bytes),
                process_count: 1,
            },
            cli,
            measurement_error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::LiveProcess;
    use crate::tasks::limiter::DEFAULT_LIMIT;
    use crate::testing::RecordingSink;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    fn sample(
        pid: u32,
        ppid: u32,
        rss: Option<u64>,
        cpu: Option<f64>,
        id: Option<&str>,
    ) -> ProcessSample {
        ProcessSample {
            pid,
            ppid,
            rss_bytes: rss,
            cpu_seconds: cpu,
            identity: id.map(str::to_owned),
        }
    }

    #[test]
    fn parses_native_cpu_time() {
        for (text, seconds) in [
            ("00:00.25", 0.25),
            ("01:02:03", 3723.0),
            ("2-01:02:03", 176_523.0),
        ] {
            assert_eq!(parse_cpu_time(text), Some(seconds), "{text}");
        }
    }

    #[test]
    fn rejects_invalid_samples_instead_of_displaying_zero_usage() {
        assert_eq!(parse_cpu_time("unknown"), None);
        assert_eq!(parse_cpu_time(""), None);
        assert_eq!(parse_cpu_time("1:2:3:4"), None);
        assert_eq!(parse_cpu_time("-1:02"), None);
        assert!(parse_process_samples("PID PPID RSS TIME\ninvalid row").is_empty());
        assert!(parse_process_samples("10 1 nope 00:01.00\n10 1 1024 never\n10 1 1024").is_empty());
    }

    #[test]
    fn converts_kib_rss_and_includes_only_the_selected_process_tree() {
        let samples = parse_process_samples(
            "10 1 1024 00:01.00\n11 10 512 00:00.50\n12 11 256 00:00.25\n20 1 9999 00:30.00",
        );
        let tree: Vec<u32> = process_tree(10, &samples).iter().map(|s| s.pid).collect();
        assert_eq!(tree, [10, 11, 12]);
        assert_eq!(samples[0].rss_bytes, Some(1024 * 1024));
        assert_eq!(samples[0].cpu_seconds, Some(1.0));
    }

    #[test]
    fn reads_ps_lines_with_padding_and_carriage_returns() {
        let samples =
            parse_process_samples("  10     1   2048  1-00:00:01\r\n\r\n 11 10 1 00:00.01\r\n");
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].cpu_seconds, Some(86_401.0));
        assert_eq!(samples[1].pid, 11);
    }

    #[test]
    fn uses_cumulative_cpu_deltas_and_permits_more_than_one_busy_core() {
        assert_eq!(cpu_percent(1.0, 3.0, 1000.0), Some(200.0));
        assert_eq!(cpu_percent(3.0, 1.0, 1000.0), None);
        assert_eq!(cpu_percent(1.0, 2.0, 0.0), None);
    }

    #[test]
    fn does_not_attach_an_older_windows_process_to_a_reused_parent_pid() {
        let samples = [
            sample(10, 1, Some(1024), Some(1.0), Some("134000000000000100")),
            sample(11, 10, Some(1024), Some(1.0), Some("134000000000000099")),
            sample(12, 11, Some(1024), Some(1.0), Some("134000000000000101")),
            sample(13, 10, Some(1024), Some(1.0), Some("134000000000000101")),
        ];
        let tree: Vec<u32> = process_tree(10, &samples).iter().map(|s| s.pid).collect();
        assert_eq!(tree, [10, 13]);
    }

    #[test]
    fn a_cycle_in_the_parent_links_terminates() {
        let samples = [
            sample(10, 11, None, None, None),
            sample(11, 10, None, None, None),
        ];
        assert_eq!(process_tree(10, &samples).len(), 2);
    }

    // --- the sampler -----------------------------------------------------------------------

    struct Cli {
        pid: u32,
    }

    #[async_trait]
    impl LiveProcess for Cli {
        fn pid(&self) -> Option<u32> {
            Some(self.pid)
        }
        fn is_writable(&self) -> bool {
            true
        }
        async fn terminate(&self) {}
        fn is_workflow_running(&self, _tool_use_id: &str) -> bool {
            false
        }
        fn interrupt(&self) -> bool {
            true
        }
    }

    struct Rig {
        sessions: Arc<LiveSessions>,
        connections: Arc<Connections>,
        tasks: Arc<RuntimeTasks>,
        _dir: tempfile::TempDir,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let connections = Arc::new(Connections::new());
            let sessions =
                LiveSessions::new(Arc::new(RecordingSink::default()), connections.clone());
            let tasks = RuntimeTasks::new(
                super::super::runtime_tasks::settings_file(dir.path()),
                Arc::new(|_| {}),
            );
            Self {
                sessions,
                connections,
                tasks,
                _dir: dir,
            }
        }

        fn window(&self, name: &str) {
            self.connections.add(name);
        }

        /// A session with a CLI at `pid` in `/project`.
        fn session(&self, id: &str, pid: u32) {
            self.sessions.get_or_create_session(id, Some("/project"));
            self.sessions.set_process(id, Some(Arc::new(Cli { pid })));
        }

        fn sampler(&self, read: ReadProcesses, own: ReadOwnUsage) -> RuntimeResourceSampler {
            RuntimeResourceSampler::with_readers(
                self.tasks.clone(),
                self.sessions.clone(),
                self.connections.clone(),
                read,
                own,
            )
        }
    }

    fn reader(samples: Vec<ProcessSample>, calls: &Arc<AtomicUsize>) -> ReadProcesses {
        let calls = Arc::clone(calls);
        Arc::new(move |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            let samples = samples.clone();
            Box::pin(async move { Ok(samples) })
        })
    }

    /// The app's own usage: CPU microseconds in an atomic the test moves, 8 MiB resident.
    fn own_usage(cpu_micros: &Arc<AtomicU64>) -> ReadOwnUsage {
        let cpu_micros = Arc::clone(cpu_micros);
        Arc::new(move || {
            let cpu = cpu_micros.load(Ordering::SeqCst) as f64 / 1e6;
            Box::pin(async move {
                Some(OwnUsage {
                    cpu_seconds: cpu,
                    rss_bytes: 8 * 1024 * 1024,
                })
            })
        })
    }

    #[tokio::test(start_paused = true)]
    async fn starts_no_timer_and_deduplicates_simultaneous_and_rapid_panel_requests() {
        let rig = Rig::new();
        rig.window("w1");
        rig.window("w2");
        rig.window("w3");
        rig.session("s", 10);
        let calls = Arc::new(AtomicUsize::new(0));
        let sampler = rig.sampler(
            reader(vec![sample(10, 1, Some(1024), Some(1.0), None)], &calls),
            own_usage(&Arc::default()),
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (first, duplicate) = tokio::join!(sampler.sample(), sampler.sample());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(first, duplicate);
        assert_eq!(first.connected_views, 3);
        assert_eq!(first.cli[0].cpu_percent, None);
        assert_eq!(first.cli[0].rss_bytes, Some(1024));
        sampler.sample().await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "no timer sampled meanwhile"
        );
        sampler.sample().await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn reports_unavailable_cli_metrics_while_retaining_actual_backend_memory() {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let sampler = rig.sampler(
            Arc::new(|_| Box::pin(async { Err("measurement unavailable".to_owned()) })),
            own_usage(&Arc::default()),
        );
        let result = sampler.sample().await;
        assert_eq!(result.cli[0].cpu_percent, None);
        assert_eq!(result.cli[0].rss_bytes, None);
        assert_eq!(
            result.measurement_error.as_deref(),
            Some("measurement unavailable")
        );
        assert!(result.backend.rss_bytes.unwrap() > 0);
        assert_eq!(result.backend.pid, std::process::id());
        assert_eq!(result.backend.process_count, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn passes_only_live_cli_roots_to_the_reader_and_does_no_scan_when_none_exist() {
        let rig = Rig::new();
        rig.window("w1");
        let calls = Arc::new(AtomicUsize::new(0));
        let roots: Arc<Mutex<Vec<Vec<u32>>>> = Arc::default();
        let recorded = Arc::clone(&roots);
        let counted = Arc::clone(&calls);
        let read: ReadProcesses = Arc::new(move |asked| {
            counted.fetch_add(1, Ordering::SeqCst);
            lock(&recorded).push(asked);
            Box::pin(async { Ok(Vec::new()) })
        });
        rig.sampler(read.clone(), own_usage(&Arc::default()))
            .sample()
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        rig.session("s", 10);
        // A session without a CLI process, or whose process has no pid, is not a root.
        rig.sessions.get_or_create_session("idle", Some("/other"));
        rig.sampler(read, own_usage(&Arc::default())).sample().await;
        assert_eq!(*lock(&roots), [vec![10]]);
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_present_a_partial_tree_or_an_absent_root_as_complete_memory_usage() {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let missing_child = rig.sampler(
            reader(
                vec![
                    sample(10, 1, Some(1024), Some(1.0), None),
                    sample(11, 10, None, None, None),
                ],
                &Arc::default(),
            ),
            own_usage(&Arc::default()),
        );
        let partial = missing_child.sample().await;
        assert_eq!(partial.cli[0].rss_bytes, None);
        assert_eq!(partial.cli[0].cpu_percent, None);
        assert_eq!(partial.cli[0].process_count, 2);

        let missing_root = rig.sampler(
            reader(
                vec![sample(11, 10, Some(1024), Some(1.0), None)],
                &Arc::default(),
            ),
            own_usage(&Arc::default()),
        );
        assert_eq!(missing_root.sample().await.cli[0].rss_bytes, None);
    }

    #[tokio::test(start_paused = true)]
    async fn sums_the_memory_of_a_whole_measured_tree() {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let sampler = rig.sampler(
            reader(
                vec![
                    sample(10, 1, Some(1000), Some(1.0), None),
                    sample(11, 10, Some(500), Some(0.5), None),
                    sample(99, 1, Some(7), Some(0.0), None),
                ],
                &Arc::default(),
            ),
            own_usage(&Arc::default()),
        );
        let result = sampler.sample().await;
        assert_eq!(result.cli[0].rss_bytes, Some(1500));
        assert_eq!(result.cli[0].process_count, 2);
        assert_eq!(result.cli[0].session_id.as_deref(), Some("s"));
        assert_eq!(result.cli[0].working_dir.as_deref(), Some("/project"));
    }

    #[tokio::test(start_paused = true)]
    async fn starts_a_fresh_cpu_pair_when_windows_reuses_a_process_id() {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let identity = Arc::new(Mutex::new("100000000000000001".to_owned()));
        let source = Arc::clone(&identity);
        let read: ReadProcesses = Arc::new(move |_| {
            let id = lock(&source).clone();
            Box::pin(async move { Ok(vec![sample(10, 1, Some(1024), Some(2.0), Some(&id))]) })
        });
        let sampler = rig.sampler(read, own_usage(&Arc::default()));
        sampler.sample().await;
        tokio::time::advance(Duration::from_millis(1100)).await;
        *lock(&identity) = "100000000000000002".into();
        assert_eq!(sampler.sample().await.cli[0].cpu_percent, None);
        tokio::time::advance(Duration::from_millis(1100)).await;
        assert_eq!(sampler.sample().await.cli[0].cpu_percent, Some(0.0));
    }

    #[tokio::test(start_paused = true)]
    async fn uses_a_fresh_cpu_sample_pair_after_a_hidden_interval_and_refreshes_the_view_count_on_cached_reads(
    ) {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let cpu_seconds = Arc::new(Mutex::new(1.0));
        let source = Arc::clone(&cpu_seconds);
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let read: ReadProcesses = Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            let cpu = *lock(&source);
            Box::pin(async move { Ok(vec![sample(10, 1, Some(1024), Some(cpu), None)]) })
        });
        let own_cpu = Arc::new(AtomicU64::new(1_000_000));
        let sampler = rig.sampler(read, own_usage(&own_cpu));

        let first = sampler.sample().await;
        assert_eq!(first.backend.cpu_percent, None);
        assert_eq!(first.cli[0].cpu_percent, None);
        rig.window("w2");
        rig.window("w3");
        assert_eq!(sampler.sample().await.connected_views, 3);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        tokio::time::advance(Duration::from_millis(2000)).await;
        own_cpu.store(2_000_000, Ordering::SeqCst);
        *lock(&cpu_seconds) = 2.0;
        let second = sampler.sample().await;
        assert_eq!(second.backend.cpu_percent, Some(50.0));
        assert_eq!(second.cli[0].cpu_percent, Some(50.0));

        tokio::time::advance(Duration::from_millis(10_000)).await;
        *lock(&cpu_seconds) = 10.0;
        let resumed = sampler.sample().await;
        assert_eq!(resumed.backend.cpu_percent, None);
        assert_eq!(resumed.cli[0].cpu_percent, None);

        tokio::time::advance(Duration::from_millis(2000)).await;
        own_cpu.store(3_000_000, Ordering::SeqCst);
        *lock(&cpu_seconds) = 11.0;
        let fresh_pair = sampler.sample().await;
        assert_eq!(fresh_pair.backend.cpu_percent, Some(50.0));
        assert_eq!(fresh_pair.cli[0].cpu_percent, Some(50.0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_cached_read_carries_the_queue_as_it_is_now() {
        let rig = Rig::new();
        rig.window("w1");
        let sampler = rig.sampler(
            reader(Vec::new(), &Arc::default()),
            own_usage(&Arc::default()),
        );
        let first = sampler.sample().await;
        assert_eq!(first.limit, DEFAULT_LIMIT);
        assert!(first.tasks.is_empty());
        rig.tasks.limiter().set_limit(5).unwrap();
        let cached = sampler.sample().await;
        assert_eq!(cached.limit, 5);
        assert_eq!(cached.sampled_at, first.sampled_at);
    }

    #[tokio::test(start_paused = true)]
    async fn a_backend_that_cannot_measure_itself_says_so_with_null() {
        let rig = Rig::new();
        rig.window("w1");
        let sampler = rig.sampler(
            reader(Vec::new(), &Arc::default()),
            Arc::new(|| Box::pin(async { None })),
        );
        let result = sampler.sample().await;
        assert_eq!(result.backend.rss_bytes, None);
        assert_eq!(result.backend.cpu_percent, None);
    }

    #[tokio::test(start_paused = true)]
    async fn the_payload_has_the_node_shape() {
        let rig = Rig::new();
        rig.window("w1");
        rig.session("s", 10);
        let sampler = rig.sampler(
            reader(
                vec![sample(10, 1, Some(2048), Some(1.0), None)],
                &Arc::default(),
            ),
            own_usage(&Arc::default()),
        );
        let value = serde_json::to_value(sampler.sample().await).unwrap();
        let keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "limit",
                "tasks",
                "sampledAt",
                "connectedViews",
                "backend",
                "cli"
            ]
        );
        assert_eq!(value["backend"]["processCount"], 1);
        assert!(value["backend"]["cpuPercent"].is_null());
        assert!(value["backend"].get("sessionId").is_none());
        assert_eq!(value["cli"][0]["pid"], 10);
        assert_eq!(value["cli"][0]["sessionId"], "s");
        assert_eq!(value["cli"][0]["rssBytes"], 2048);
        assert!(value["cli"][0]["cpuPercent"].is_null());
        assert!(value.get("measurementError").is_none());
    }
}
