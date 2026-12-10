//! Whether a program is running in a shell of the terminal panel: anything below the shell that is
//! not a shell or a console host itself, such as a dev server or a test run. The automatic update
//! install waits for them ([`crate::app_update::auto`]), because the install would end them and
//! the terminals do not come back.
//!
//! The process list comes from the system: a Toolhelp snapshot on Windows (ids, parents and program
//! names), `ps -axo pid=,ppid=,comm=` elsewhere. A list that cannot be read counts every shell as
//! running something: an update that waits is the safe side.
//!
//! The shells and hosts that do not count ([`NOT_A_PROGRAM`]) are there because a shell at its
//! prompt can have them below it: Git for Windows' `bin\bash.exe` starts `usr\bin\bash.exe`, a
//! login shell may start another, and a console host can sit under a shell.

use std::collections::{HashMap, HashSet};

/// Program names (lower case, without `.exe`) that are a shell or a console host, not a program
/// the person started.
const NOT_A_PROGRAM: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "tcsh",
    "csh",
    "nu",
    "pwsh",
    "powershell",
    "cmd",
    "conhost",
    "openconsole",
    "login",
];

/// One process of the system: its id, its parent's id and its program name as the system gives it
/// (a bare name, or a path on macOS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

/// How many of `shells` have a program running below them. Every shell counts when the system's
/// list cannot be read.
pub async fn running_in(shells: &[u32]) -> usize {
    if shells.is_empty() {
        return 0;
    }
    match entries().await {
        Some(entries) => busy_shells(&entries, shells),
        None => {
            tracing::debug!("the process list could not be read; every terminal counts as busy");
            shells.len()
        }
    }
}

/// How many of `shells` have, anywhere below them, a process that is not a shell or a console host.
/// A cycle in the list (a reused id) ends the walk.
pub fn busy_shells(entries: &[Entry], shells: &[u32]) -> usize {
    let mut children: HashMap<u32, Vec<&Entry>> = HashMap::new();
    for entry in entries {
        if entry.pid != entry.ppid {
            children.entry(entry.ppid).or_default().push(entry);
        }
    }
    shells
        .iter()
        .filter(|shell| {
            let mut seen = HashSet::new();
            let mut pending = vec![**shell];
            while let Some(pid) = pending.pop() {
                if !seen.insert(pid) {
                    continue;
                }
                for child in children.get(&pid).map(Vec::as_slice).unwrap_or_default() {
                    if !is_shell(&child.name) {
                        return true;
                    }
                    pending.push(child.pid);
                }
            }
            false
        })
        .count()
}

/// Whether a program name is one of [`NOT_A_PROGRAM`]: its last path part, lower case, without
/// `.exe`, and without the `-` a login shell's name starts with.
fn is_shell(name: &str) -> bool {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .trim_start_matches('-')
        .to_ascii_lowercase();
    let base = base.strip_suffix(".exe").unwrap_or(&base);
    NOT_A_PROGRAM.contains(&base)
}

#[cfg(windows)]
async fn entries() -> Option<Vec<Entry>> {
    tokio::task::spawn_blocking(windows_entries)
        .await
        .ok()
        .flatten()
}

#[cfg(windows)]
fn windows_entries() -> Option<Vec<Entry>> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: a Toolhelp snapshot walked with a correctly sized entry, then closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut list = Vec::new();
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let name = &entry.szExeFile;
            let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            list.push(Entry {
                pid: entry.th32ProcessID,
                ppid: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&name[..len]),
            });
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        // A machine always runs something: an empty list is a failed read.
        (!list.is_empty()).then_some(list)
    }
}

#[cfg(not(windows))]
async fn entries() -> Option<Vec<Entry>> {
    let run = tokio::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(std::time::Duration::from_secs(3), run)
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let list = parse_ps(&String::from_utf8_lossy(&output.stdout));
    (!list.is_empty()).then_some(list)
}

/// The lines of `ps -axo pid=,ppid=,comm=`: two numbers, then the name (which may hold spaces).
#[cfg_attr(windows, allow(dead_code))]
fn parse_ps(output: &str) -> Vec<Entry> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let (pid, rest) = line.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (ppid, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            Some(Entry {
                pid: pid.parse().ok()?,
                ppid: ppid.parse().ok()?,
                name: name.trim().to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(pid: u32, ppid: u32, name: &str) -> Entry {
        Entry {
            pid,
            ppid,
            name: name.into(),
        }
    }

    #[test]
    fn a_shell_at_its_prompt_runs_nothing() {
        let list = [
            entry(10, 1, "AI Bridge.exe"),
            entry(20, 10, "pwsh.exe"),
            entry(21, 10, "OpenConsole.exe"),
        ];
        assert_eq!(busy_shells(&list, &[20]), 0);
    }

    #[test]
    fn a_program_below_the_shell_counts_at_any_depth() {
        let list = [
            entry(20, 10, "pwsh.exe"),
            entry(30, 20, "cmd.exe"),
            entry(31, 30, "node.exe"),
        ];
        assert_eq!(busy_shells(&list, &[20]), 1);
    }

    #[test]
    fn git_bash_starts_a_second_bash_and_that_is_still_a_prompt() {
        let list = [
            entry(20, 10, "bash.exe"),
            entry(22, 20, "bash.exe"),
            entry(40, 99, "node.exe"),
        ];
        assert_eq!(busy_shells(&list, &[20]), 0);
        let mut busy = list.to_vec();
        busy.push(entry(23, 22, "vim.exe"));
        assert_eq!(busy_shells(&busy, &[20]), 1);
    }

    #[test]
    fn each_shell_is_counted_once_and_a_cycle_ends_the_walk() {
        let list = [
            entry(20, 10, "zsh"),
            entry(21, 20, "npm"),
            entry(22, 21, "node"),
            entry(30, 10, "zsh"),
            entry(31, 32, "sh"),
            entry(32, 31, "sh"),
            entry(33, 30, "-zsh"),
        ];
        assert_eq!(busy_shells(&list, &[20, 30]), 1);
        assert_eq!(busy_shells(&list, &[31]), 0);
    }

    #[test]
    fn names_are_compared_without_their_path_case_exe_or_login_dash() {
        for name in [
            "/bin/zsh",
            "-bash",
            "C:\\Windows\\System32\\CMD.EXE",
            "PowerShell.exe",
        ] {
            assert!(is_shell(name), "{name}");
        }
        for name in ["node", "/usr/local/bin/python3", "cargo.exe", ""] {
            assert!(!is_shell(name), "{name}");
        }
    }

    #[test]
    fn ps_lines_keep_names_with_spaces() {
        let text = "    1     0 /sbin/launchd\n  412     1 /Applications/Some App.app/Contents/MacOS/Some App\n junk\n";
        assert_eq!(
            parse_ps(text),
            vec![
                entry(1, 0, "/sbin/launchd"),
                entry(412, 1, "/Applications/Some App.app/Contents/MacOS/Some App"),
            ]
        );
    }

    #[tokio::test]
    async fn no_shells_ask_the_system_nothing() {
        assert_eq!(running_in(&[]).await, 0);
    }
}
