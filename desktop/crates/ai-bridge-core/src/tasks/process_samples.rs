//! Reading CPU time and memory of selected process trees from the operating system.
//!
//! Ports the readers behind `RuntimeResourceSampler`: `backend/src/core/windows-resource-samples.ts`
//! and the native `--resources` scan of `backend/native/win-job/src/resources.rs` (Windows), and
//! the `ps -axo pid=,ppid=,rss=,time=` call of `runtime-resources.ts` (macOS, Linux).
//!
//! Windows: the Node backend asked a bundled helper exe for a JSON snapshot. The app is native, so
//! the scan is made in-process (a Toolhelp snapshot for who is whose child, then
//! `GetProcessTimes` and `K32GetProcessMemoryInfo` per process of the selected trees): no
//! PowerShell, no helper, no JSON to parse and validate. Same rules as the helper had: on demand
//! only (the resource panel owns polling; nothing here starts a timer), read-only handles
//! (`PROCESS_QUERY_LIMITED_INFORMATION`), and a counter that cannot be read is `None`, never zero.
//!
//! `identity` is the process creation time (a decimal FILETIME, as a string so it keeps all its
//! digits): a reused process id has a different identity, so CPU deltas of two different processes
//! never mix.

#[cfg(not(windows))]
use super::resources::parse_process_samples;
use super::resources::ProcessSample;
use std::collections::{HashMap, HashSet};
#[cfg(not(windows))]
use std::time::Duration;

/// How many roots one scan accepts.
const MAX_ROOTS: usize = 128;
/// `ps` is given this long, and this much output room.
#[cfg(not(windows))]
const PS_TIMEOUT: Duration = Duration::from_millis(1500);
#[cfg(not(windows))]
const PS_MAX_OUTPUT: usize = 4 * 1024 * 1024;

/// CPU time and resident memory of this process, for the backend line of the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnUsage {
    pub cpu_seconds: f64,
    pub rss_bytes: u64,
}

/// `selected_tree`: `(pid, ppid)` of every root and of everything below it, once each, in the order
/// a depth-first walk with a stack reaches them. A cycle in the list (a reused id) terminates.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn selected_tree(entries: &[(u32, u32)], roots: &[u32]) -> Vec<(u32, u32)> {
    let parent_of: HashMap<u32, u32> = entries.iter().copied().collect();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, ppid) in entries {
        children.entry(ppid).or_default().push(pid);
    }
    let mut seen = HashSet::new();
    let mut pending = roots.to_vec();
    let mut result = Vec::new();
    while let Some(pid) = pending.pop() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(&ppid) = parent_of.get(&pid) {
            result.push((pid, ppid));
        }
        if let Some(below) = children.get(&pid) {
            pending.extend(below);
        }
    }
    result
}

/// `readWindowsResourceSamples` / the `ps` reader: every process of the trees under `roots`.
///
/// `Err` is the text the panel shows as `measurementError`; the CLI figures are then unavailable
/// (`null`), not zero.
pub async fn read_process_samples(roots: &[u32]) -> Result<Vec<ProcessSample>, String> {
    if roots.is_empty() {
        return Ok(Vec::new());
    }
    if roots.len() > MAX_ROOTS || roots.contains(&0) {
        return Err("Invalid process roots.".into());
    }
    let mut unique = Vec::new();
    for &root in roots {
        if !unique.contains(&root) {
            unique.push(root);
        }
    }
    read_trees(unique).await
}

#[cfg(windows)]
async fn read_trees(roots: Vec<u32>) -> Result<Vec<ProcessSample>, String> {
    // Keep a failed scan visibly unavailable. Falling back to PowerShell on every panel refresh
    // would make the measurement itself expensive.
    tokio::task::spawn_blocking(move || native::scan(&roots))
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "Windows CLI resource measurement failed.".to_owned())
}

#[cfg(not(windows))]
async fn read_trees(_roots: Vec<u32>) -> Result<Vec<ProcessSample>, String> {
    // `ps` has no tree selection; the sampler picks the trees out of the whole list.
    let stdout = run_ps(&["-axo", "pid=,ppid=,rss=,time="]).await?;
    Ok(parse_process_samples(&stdout))
}

/// This process's own CPU time and memory. `None` where the system will not say.
pub async fn read_own_usage() -> Option<OwnUsage> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(|| {
            let counters = native::counters(std::process::id());
            Some(OwnUsage {
                cpu_seconds: counters.cpu_seconds?,
                rss_bytes: counters.rss_bytes?,
            })
        })
        .await
        .ok()
        .flatten()
    }
    #[cfg(not(windows))]
    {
        let pid = std::process::id().to_string();
        let stdout = run_ps(&["-o", "pid=,ppid=,rss=,time=", "-p", &pid])
            .await
            .ok()?;
        let own = parse_process_samples(&stdout)
            .into_iter()
            .find(|sample| sample.pid == std::process::id())?;
        Some(OwnUsage {
            cpu_seconds: own.cpu_seconds?,
            rss_bytes: own.rss_bytes?,
        })
    }
}

#[cfg(not(windows))]
async fn run_ps(args: &[&str]) -> Result<String, String> {
    let failed = || "Process sampling failed.".to_owned();
    let run = tokio::process::Command::new("ps")
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(PS_TIMEOUT, run)
        .await
        .map_err(|_| failed())?
        .map_err(|_| failed())?;
    if !output.status.success() || output.stdout.len() > PS_MAX_OUTPUT {
        return Err(failed());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(windows)]
pub(crate) mod native {
    use super::{selected_tree, ProcessSample};
    use crate::cli::windows_processes::process_entries;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// 100 ns FILETIME ticks per second.
    const TICKS_PER_SECOND: f64 = 10_000_000.0;

    fn ticks(time: &FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    #[derive(Debug, Default, Clone, PartialEq)]
    pub(crate) struct Counters {
        pub rss_bytes: Option<u64>,
        pub cpu_seconds: Option<f64>,
        pub identity: Option<u64>,
    }

    /// Working set, CPU time (kernel + user) and creation time of one process. A process we may
    /// not open, or that is gone, has no counters at all.
    pub(crate) fn counters(pid: u32) -> Counters {
        let mut result = Counters::default();
        // SAFETY: a read-only handle, a correctly sized counter struct and FILETIME out-parameters.
        // Every handle OpenProcess returned is closed before this function returns.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return result;
            }
            let zero = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
            if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
                result.identity = Some(ticks(&created));
                result.cpu_seconds = Some(
                    ticks(&kernel) as f64 / TICKS_PER_SECOND
                        + ticks(&user) as f64 / TICKS_PER_SECOND,
                );
            }
            let mut memory: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            memory.cb = size;
            if K32GetProcessMemoryInfo(handle, &mut memory, size) != 0 {
                result.rss_bytes = Some(memory.WorkingSetSize as u64);
            }
            CloseHandle(handle);
        }
        result
    }

    /// The selected trees with their counters, or `None` when the process list cannot be read.
    pub(crate) fn scan(roots: &[u32]) -> Option<Vec<ProcessSample>> {
        let entries = process_entries()?;
        Some(
            selected_tree(&entries, roots)
                .into_iter()
                .map(|(pid, ppid)| {
                    let counters = counters(pid);
                    ProcessSample {
                        pid,
                        ppid,
                        rss_bytes: counters.rss_bytes,
                        cpu_seconds: counters.cpu_seconds,
                        identity: counters.identity.map(|ticks| ticks.to_string()),
                    }
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_trees_are_deduplicated_and_cycles_terminate() {
        let entries = [(10, 1), (11, 10), (12, 11), (20, 1), (30, 31), (31, 30)];
        let mut selected = selected_tree(&entries, &[10, 11, 30]);
        selected.sort();
        assert_eq!(
            selected,
            vec![(10, 1), (11, 10), (12, 11), (30, 31), (31, 30)]
        );
    }

    #[test]
    fn a_root_the_list_does_not_know_selects_nothing_but_its_children() {
        let entries = [(11, 99), (12, 99), (20, 1)];
        let mut selected = selected_tree(&entries, &[99]);
        selected.sort();
        assert_eq!(selected, vec![(11, 99), (12, 99)]);
    }

    #[tokio::test]
    async fn no_roots_is_no_scan_and_bad_roots_are_refused() {
        assert_eq!(read_process_samples(&[]).await, Ok(Vec::new()));
        assert_eq!(
            read_process_samples(&[0]).await,
            Err("Invalid process roots.".into())
        );
        assert_eq!(
            read_process_samples(&[10, 0]).await,
            Err("Invalid process roots.".into())
        );
        let too_many: Vec<u32> = (1..=129).collect();
        assert_eq!(
            read_process_samples(&too_many).await,
            Err("Invalid process roots.".into())
        );
    }

    #[tokio::test]
    async fn a_scan_reports_this_process_with_counters_and_only_the_requested_tree() {
        let own = std::process::id();
        let samples = read_process_samples(&[own]).await.expect("a scan");
        let mine = samples
            .iter()
            .find(|sample| sample.pid == own)
            .expect("the requested root is in the scan");
        assert!(mine.rss_bytes.is_some_and(|bytes| bytes > 0));
        assert!(mine.cpu_seconds.is_some_and(|seconds| seconds >= 0.0));
        // Every process of a Windows scan belongs to the requested tree; `ps` lists them all.
        if cfg!(windows) {
            assert!(samples.iter().all(|sample| sample.pid == own
                || samples.iter().any(|parent| parent.pid == sample.ppid)));
        }
    }

    #[tokio::test]
    async fn this_process_can_measure_itself() {
        let usage = read_own_usage().await.expect("own usage");
        assert!(usage.rss_bytes > 0);
        assert!(usage.cpu_seconds >= 0.0);
    }

    #[cfg(windows)]
    mod windows {
        use super::super::native::{counters, scan};

        #[test]
        fn reads_own_working_set_and_cpu_without_elevation() {
            let data = vec![1u8; 8 * 1024 * 1024];
            std::hint::black_box(&data);
            let sample = counters(std::process::id());
            assert!(sample.rss_bytes.unwrap() > data.len() as u64);
            assert!(sample.cpu_seconds.unwrap() >= 0.0);
            assert!(sample.identity.unwrap() > 0);
        }

        #[test]
        fn an_unavailable_process_has_no_invented_zero_counters() {
            let sample = counters(0);
            assert!(sample.rss_bytes.is_none());
            assert!(sample.cpu_seconds.is_none());
            assert!(sample.identity.is_none());
        }

        #[test]
        fn a_scan_only_reports_the_requested_tree() {
            let own = std::process::id();
            let samples = scan(&[own]).unwrap();
            assert_eq!(samples[0].pid, own);
            assert!(samples.iter().any(|sample| sample.pid == own));
            // The identity is the creation FILETIME, carried as a string of digits.
            let identity = samples[0].identity.as_deref().unwrap();
            assert!(identity.bytes().all(|b| b.is_ascii_digit()) && identity.len() > 10);
        }

        #[test]
        fn a_scan_follows_a_child_of_the_root() {
            let mut child = std::process::Command::new("ping")
                .args(["-n", "6", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("ping starts");
            let own = std::process::id();
            let samples = scan(&[own]).unwrap();
            let found = samples.iter().find(|sample| sample.pid == child.id());
            let _ = child.kill();
            let _ = child.wait();
            let found = found.expect("the child is in the tree of this process");
            assert_eq!(found.ppid, own);
            assert!(found.rss_bytes.is_some());
        }
    }
}
