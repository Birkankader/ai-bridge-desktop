//! Windows: the list of running processes with their command lines, and killing a process tree.
//!
//! Ports `backend/src/core/windows-processes.ts` and the native `--processes` scan of
//! `backend/native/win-job/src/processes.rs` (plus `taskkill /F /T`), without spawning PowerShell,
//! the helper exe or `taskkill`: the scan and the tree walk are Toolhelp and
//! `NtQueryInformationProcess` calls made in-process.
//!
//! The pure part ([`session_process_ids`]) compiles everywhere and is what the CLI registry's
//! identity checks are written against. Command lines can hold secrets, so they stay in memory.

use std::collections::HashMap;

/// `pid -> command line` (`None` where Windows does not give it to this user: System, protected
/// processes, other users' processes).
pub type ProcessSnapshot = HashMap<u32, Option<String>>;

/// A session id identifies a CLI by appearing in its command line, which is safe only for a
/// non-empty, simple token: an empty id is part of every command line and would turn the orphan
/// kill into a machine-wide kill. Claude session ids are simple tokens (uuid-like), so they are
/// restricted to `[A-Za-z0-9._-]`; anything else means "match nothing".
pub fn is_valid_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The processes whose command line carries `session_id` (a chat spawn always passes
/// `--session-id <id>` or `--resume <id>`). Never pid 0 or 1, never this process.
pub fn session_process_ids(snapshot: &ProcessSnapshot, session_id: &str, own_pid: u32) -> Vec<u32> {
    if !is_valid_session_id(session_id) {
        return Vec::new();
    }
    let mut pids: Vec<u32> = snapshot
        .iter()
        .filter(|(pid, command)| {
            **pid > 1
                && **pid != own_pid
                && command
                    .as_deref()
                    .is_some_and(|c| c.contains(session_id) && !c.contains("Get-CimInstance"))
        })
        .map(|(pid, _)| *pid)
        .collect();
    pids.sort_unstable();
    pids
}

#[cfg(windows)]
pub use native::*;

#[cfg(windows)]
mod native {
    use super::ProcessSnapshot;
    use std::ffi::c_void;
    use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, TerminateProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };

    /// `ProcessCommandLineInformation`, Windows 8.1 and later. It needs only
    /// `PROCESS_QUERY_LIMITED_INFORMATION`, not the memory read that walking the target's PEB
    /// would.
    const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
    const STATUS_SUCCESS: i32 = 0;
    const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003u32 as i32;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
    const STATUS_NOT_IMPLEMENTED: i32 = 0xC000_0002u32 as i32;
    /// A command line is at most 32767 UTF-16 units; anything claiming more is not one.
    const MAX_INFO_BYTES: usize = 1 << 20;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const ERROR_INVALID_PARAMETER: u32 = 87;

    /// Whether a process id names a running process.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum PidState {
        Alive,
        Gone,
        /// The OS neither confirmed nor denied it (the caller must not act as if it were gone).
        Unknown,
    }

    #[repr(C)]
    #[allow(non_camel_case_types, non_snake_case)]
    struct UNICODE_STRING {
        Length: u16,
        MaximumLength: u16,
        Buffer: *const u16,
    }

    /// Every process id and its snapshot parent, or `None` when the list cannot be read.
    pub fn process_entries() -> Option<Vec<(u32, u32)>> {
        // SAFETY: a Toolhelp snapshot walked with a correctly sized entry, then closed.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ids = Vec::new();
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more {
                ids.push((entry.th32ProcessID, entry.th32ParentProcessID));
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            // A machine always runs something: an empty list is a failed read.
            (!ids.is_empty()).then_some(ids)
        }
    }

    /// The command line `pid` was started with. `Ok(None)` where Windows does not give it to us
    /// (or the process has exited); `Err(())` where this Windows cannot give command lines at all.
    fn command_line(pid: u32) -> Result<Option<String>, ()> {
        // SAFETY: OpenProcess either fails or returns a handle closed below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return Ok(None);
        }
        // u64 elements keep the UNICODE_STRING at the start of the buffer aligned.
        let mut buffer = vec![0u64; 512];
        let result = loop {
            let size = buffer.len() * std::mem::size_of::<u64>();
            let mut needed = 0u32;
            // SAFETY: `buffer` holds `size` writable bytes for the call to fill.
            let status = unsafe {
                NtQueryInformationProcess(
                    process,
                    PROCESS_COMMAND_LINE_INFORMATION,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    size as u32,
                    &mut needed,
                )
            };
            match status {
                STATUS_SUCCESS => break Ok(true),
                STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL
                    if (needed as usize) > size && (needed as usize) <= MAX_INFO_BYTES =>
                {
                    buffer.resize((needed as usize).div_ceil(std::mem::size_of::<u64>()), 0);
                }
                STATUS_INVALID_INFO_CLASS | STATUS_NOT_IMPLEMENTED => break Err(()),
                // Access denied, exited, or a size that makes no sense.
                _ => break Ok(false),
            }
        };
        // SAFETY: the handle OpenProcess returned, closed once.
        unsafe { CloseHandle(process) };
        if !result? {
            return Ok(None);
        }
        // SAFETY: on success the buffer starts with a UNICODE_STRING whose text the call copied
        // into the same buffer; it is only read inside the buffer's bounds.
        let text = unsafe {
            let header = &*(buffer.as_ptr() as *const UNICODE_STRING);
            let units = usize::from(header.Length) / 2;
            let start = buffer.as_ptr() as usize;
            let end = start + buffer.len() * std::mem::size_of::<u64>();
            let text = header.Buffer as usize;
            if units == 0 {
                return Ok(Some(String::new()));
            }
            if text < start || text + units * 2 > end {
                return Ok(None);
            }
            std::slice::from_raw_parts(header.Buffer, units)
        };
        Ok(Some(String::from_utf16_lossy(text)))
    }

    /// One scan of every running process with its command line; `None` when the process list
    /// cannot be read or this Windows cannot give command lines at all. Synchronous (a few tens of
    /// milliseconds): async callers use [`read_process_snapshot`].
    pub fn read_process_snapshot_blocking() -> Option<ProcessSnapshot> {
        let mut snapshot = ProcessSnapshot::new();
        for (pid, _) in process_entries()? {
            let line = command_line(pid).ok()?;
            // An empty command line is "none", as the PowerShell scan reported it.
            snapshot.insert(pid, line.filter(|l| !l.is_empty()));
        }
        Some(snapshot)
    }

    /// [`read_process_snapshot_blocking`] off the async threads. One bounded scan for a startup
    /// sweep or a resume's conflict check, rather than one query per registry entry.
    pub async fn read_process_snapshot() -> Option<ProcessSnapshot> {
        tokio::task::spawn_blocking(read_process_snapshot_blocking)
            .await
            .ok()
            .flatten()
    }

    /// Whether `pid` names a running process. Access denied means it exists.
    pub fn pid_state(pid: u32) -> PidState {
        if pid == 0 {
            return PidState::Unknown;
        }
        // SAFETY: OpenProcess either fails or returns a handle closed below.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return match GetLastError() {
                    ERROR_ACCESS_DENIED => PidState::Alive,
                    ERROR_INVALID_PARAMETER => PidState::Gone,
                    _ => PidState::Unknown,
                };
            }
            let mut code = 0u32;
            let known = GetExitCodeProcess(process, &mut code) != 0;
            CloseHandle(process);
            match (known, code) {
                (true, STILL_ACTIVE) => PidState::Alive,
                (true, _) => PidState::Gone,
                (false, _) => PidState::Unknown,
            }
        }
    }

    /// When the process was created, as a FILETIME count; `None` if it cannot be asked.
    fn creation_time(pid: u32) -> Option<u64> {
        // SAFETY: OpenProcess either fails or returns a handle closed below; the four FILETIMEs
        // are plain out-parameters.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let zero = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
            let ok = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
            CloseHandle(process);
            (ok != 0).then(|| {
                (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
            })
        }
    }

    /// `pid` and everything below it, from a list of `(pid, parent pid)`.
    ///
    /// A parent id in the list is only a snapshot of who started a process: once the parent died,
    /// its id can be reused by an unrelated process, and the old children still point at it.
    /// `taskkill /T` follows such a link blindly; here a child counts only if it was created after
    /// its parent (`created` answers when a process was created, `None` when it cannot be asked,
    /// which excludes it: a process we cannot ask about is one we could not end either).
    pub(super) fn tree_pids(
        root: u32,
        entries: &[(u32, u32)],
        created: &dyn Fn(u32) -> Option<u64>,
    ) -> Vec<u32> {
        let mut tree = vec![root];
        let mut next = 0;
        while next < tree.len() {
            let parent = tree[next];
            next += 1;
            let parent_created = created(parent);
            for (pid, parent_of) in entries {
                if *parent_of != parent || *pid == parent || tree.contains(pid) {
                    continue;
                }
                let child_created = created(*pid);
                let descends = match (parent_created, child_created) {
                    (Some(parent), Some(child)) => child >= parent,
                    _ => false,
                };
                if descends {
                    tree.push(*pid);
                }
            }
        }
        tree
    }

    /// `taskkill /F /T /PID <pid>`: end the process and every process below it. Returns whether
    /// the root is gone afterwards (ended now, or already gone); access denied does not prove the
    /// process exited, so it answers `false`.
    pub fn terminate_tree(pid: u32) -> bool {
        if pid <= 1 || pid == std::process::id() {
            return false;
        }
        let Some(entries) = process_entries() else {
            return terminate_one(pid);
        };
        let tree = tree_pids(pid, &entries, &creation_time);
        let mut root_gone = false;
        // Children before parents, so nothing is left to restart its siblings.
        for member in tree.iter().rev() {
            let gone = terminate_one(*member);
            if *member == pid {
                root_gone = gone;
            }
        }
        root_gone
    }

    /// End one process; `true` when it is gone afterwards.
    fn terminate_one(pid: u32) -> bool {
        // SAFETY: OpenProcess either fails or returns a handle closed below.
        unsafe {
            let process: HANDLE = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if process.is_null() {
                return match GetLastError() {
                    ERROR_INVALID_PARAMETER => true, // no such process
                    _ => pid_state(pid) == PidState::Gone,
                };
            }
            let ended = TerminateProcess(process, 1) != 0;
            CloseHandle(process);
            ended || pid_state(pid) == PidState::Gone
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        fn ping(count: &str, extra: &[&str]) -> std::process::Child {
            Command::new("ping")
                .args(["-n", count])
                .args(extra)
                .arg("127.0.0.1")
                .stdout(Stdio::null())
                .creation_flags(0x0800_0000)
                .spawn()
                .unwrap()
        }

        #[test]
        fn lists_this_process_among_a_running_windows() {
            let entries = process_entries().unwrap();
            assert!(entries.iter().any(|(pid, _)| *pid == std::process::id()));
            assert!(entries.len() > 10);
        }

        #[test]
        fn reads_another_process_command_line_as_started() {
            let size = (1000 + std::process::id() % 50000).to_string();
            let mut child = ping("30", &["-l", &size]);
            // Give it time to fail if its arguments were wrong: a quick exit would make the read
            // below pass or fail on timing alone.
            std::thread::sleep(Duration::from_millis(300));
            assert!(
                child.try_wait().unwrap().is_none(),
                "the stand-in is still running"
            );
            let snapshot = read_process_snapshot_blocking().unwrap();
            let line = snapshot.get(&child.id()).cloned().flatten();
            let _ = child.kill();
            let _ = child.wait();
            let line = line.expect("our own child's command line is readable");
            assert!(
                line.contains(&format!("-n 30 -l {size} 127.0.0.1")),
                "{line}"
            );
        }

        #[test]
        fn reads_this_process_like_get_command_line() {
            let snapshot = read_process_snapshot_blocking().unwrap();
            let own = snapshot[&std::process::id()].clone().unwrap();
            let exe = std::env::current_exe().unwrap();
            let name = exe.file_name().unwrap().to_string_lossy().into_owned();
            assert!(own.contains(&name), "{own}");
        }

        #[test]
        fn finds_a_process_by_what_its_command_line_carries() {
            let marker = format!("-l {}", 1000 + std::process::id() % 50000);
            let mut child = ping("30", &marker.split(' ').collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(200));
            let snapshot = read_process_snapshot_blocking().unwrap();
            let found: Vec<u32> = snapshot
                .iter()
                .filter(|(_, line)| line.as_deref().is_some_and(|l| l.contains(&marker)))
                .map(|(pid, _)| *pid)
                .collect();
            let _ = child.kill();
            let _ = child.wait();
            assert!(found.contains(&child.id()));
        }

        #[test]
        fn pid_state_tells_running_from_gone() {
            let mut child = ping("30", &[]);
            assert_eq!(pid_state(child.id()), PidState::Alive);
            let pid = child.id();
            child.kill().unwrap();
            child.wait().unwrap();
            // The handle is closed with the Child; allow the process object to disappear.
            drop(child);
            let deadline = Instant::now() + Duration::from_secs(5);
            while pid_state(pid) == PidState::Alive && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_ne!(pid_state(pid), PidState::Alive);
            assert_eq!(pid_state(0), PidState::Unknown);
        }

        #[test]
        fn terminate_tree_ends_the_process_and_what_it_started() {
            // cmd starts a long ping as its child: killing cmd's tree must take the ping too.
            let mut shell = Command::new("cmd")
                .args(["/d", "/c", "ping -n 60 127.0.0.1 >nul"])
                .creation_flags(0x0800_0000)
                .spawn()
                .unwrap();
            let shell_pid = shell.id();
            let deadline = Instant::now() + Duration::from_secs(10);
            let grandchild = loop {
                let found = process_entries()
                    .unwrap()
                    .into_iter()
                    .find(|(_, parent)| *parent == shell_pid)
                    .map(|(pid, _)| pid);
                if let Some(pid) = found {
                    break pid;
                }
                assert!(Instant::now() < deadline, "cmd never started ping");
                std::thread::sleep(Duration::from_millis(50));
            };
            assert!(terminate_tree(shell_pid));
            let _ = shell.wait();
            let deadline = Instant::now() + Duration::from_secs(10);
            while pid_state(grandchild) == PidState::Alive && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_ne!(
                pid_state(grandchild),
                PidState::Alive,
                "the grandchild must die too"
            );
        }

        #[test]
        fn terminate_tree_never_touches_pid_zero_one_or_itself() {
            assert!(!terminate_tree(0));
            assert!(!terminate_tree(1));
            assert!(!terminate_tree(std::process::id()));
        }

        #[test]
        fn terminate_tree_of_a_process_that_is_already_gone_is_a_success() {
            let mut child = ping("1", &[]);
            let pid = child.id();
            child.wait().unwrap();
            drop(child);
            // Pids can be reused; a short wait and a high pid keep this check honest enough.
            let deadline = Instant::now() + Duration::from_secs(5);
            while pid_state(pid) == PidState::Alive && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            if pid_state(pid) == PidState::Gone {
                assert!(terminate_tree(pid));
            }
        }

        #[test]
        fn the_tree_follows_children_created_after_their_parent_only() {
            // 10 starts 11 and 12; 12 starts 13; 14 claims 10 as its parent but is older
            // (the real 10 died and its id was reused by the process 10 now names).
            let entries = [(11, 10), (12, 10), (13, 12), (14, 10), (99, 5)];
            let created = |pid: u32| match pid {
                10 => Some(100),
                11 => Some(110),
                12 => Some(120),
                13 => Some(130),
                14 => Some(50),
                _ => None,
            };
            let mut tree = tree_pids(10, &entries, &created);
            tree.sort_unstable();
            assert_eq!(tree, vec![10, 11, 12, 13]);
        }

        #[test]
        fn the_tree_survives_a_parent_cycle() {
            let entries = [(2, 1), (1, 2)];
            let created = |pid: u32| Some(u64::from(pid));
            let mut tree = tree_pids(1, &entries, &created);
            tree.sort_unstable();
            assert_eq!(tree, vec![1, 2]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(rows: &[(u32, Option<&str>)]) -> ProcessSnapshot {
        rows.iter()
            .map(|(pid, line)| (*pid, line.map(str::to_owned)))
            .collect()
    }

    #[test]
    fn only_simple_session_ids_identify_a_process() {
        for valid in ["sess-1", "9f8b1c2d-4e5a-6789-abcd-0123456789ef", "a.b_c-d"] {
            assert!(is_valid_session_id(valid), "{valid}");
        }
        for invalid in ["", "   ", "abc'; Stop-Process", "*", "abc*", "a[bc", "a b"] {
            assert!(!is_valid_session_id(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn finds_the_processes_that_carry_the_session_id() {
        let snap = snapshot(&[
            (4, None),
            (9, Some("claude --resume s-1")),
            (12, Some("claude.exe --session-id s-1 -p")),
            (13, Some("claude --resume s-2")),
        ]);
        assert_eq!(session_process_ids(&snap, "s-1", 7), vec![9, 12]);
    }

    #[test]
    fn an_empty_or_malformed_id_matches_nothing() {
        let snap = snapshot(&[(9, Some("claude --resume s-1"))]);
        assert!(session_process_ids(&snap, "", 7).is_empty());
        assert!(session_process_ids(&snap, "s-1; calc", 7).is_empty());
    }

    #[test]
    fn never_selects_system_pids_this_process_or_the_scan_itself() {
        let snap = snapshot(&[
            (0, Some("s-1")),
            (1, Some("s-1")),
            (7, Some("this app s-1")),
            (8, Some("powershell Get-CimInstance Win32_Process s-1")),
            (9, Some("claude s-1")),
        ]);
        assert_eq!(session_process_ids(&snap, "s-1", 7), vec![9]);
    }
}
