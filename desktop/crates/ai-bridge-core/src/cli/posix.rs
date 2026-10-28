//! POSIX process control: process groups, signals and the identity of a pid.
//!
//! Ports the POSIX halves of `Claude.killTree` (`backend/src/core/claude.ts`) and
//! `killPidTree`/`processArgs`/`pidAlive` of `backend/src/core/cli-registry.ts`.
//!
//! The chat CLI is spawned into its own process group (`CommandExt::process_group(0)`, the
//! `detached: true` of the Node spawn), so signalling the NEGATIVE pid reaches the CLI plus every
//! descendant (subagent shells, background tasks). This module compiles on Unix only and is not
//! run on the Windows development machine; the signalling is thin on purpose.

use std::process::{Command, Stdio};

/// Whether a process id names a running process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PidState {
    Alive,
    Gone,
    /// The OS neither confirmed nor denied it.
    Unknown,
}

/// `kill(pid, 0)`: a process exists if the signal could be sent, or could not for lack of
/// permission.
pub fn pid_state(pid: u32) -> PidState {
    if pid == 0 || pid > i32::MAX as u32 {
        return PidState::Unknown;
    }
    // SAFETY: signal 0 only checks that the process exists.
    let result = unsafe { libc::kill(pid as i32, 0) };
    if result == 0 {
        return PidState::Alive;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => PidState::Gone,
        Some(libc::EPERM) => PidState::Alive,
        _ => PidState::Unknown,
    }
}

/// Send `signal` to the process group led by `pid`, else to `pid` alone (a child that is not a
/// group leader, or one that is already gone). Never for a pid below 2: `kill(-0)` would signal
/// this process's own group and `kill(-1)` every process we may signal.
pub fn signal_group(pid: u32, signal: i32) {
    if pid <= 1 || pid > i32::MAX as u32 {
        return;
    }
    // SAFETY: plain kill(2) on a validated pid.
    unsafe {
        if libc::kill(-(pid as i32), signal) != 0 {
            libc::kill(pid as i32, signal);
        }
    }
}

/// `SIGTERM` for the group.
pub fn terminate_group(pid: u32) {
    signal_group(pid, libc::SIGTERM);
}

/// `SIGKILL` for the group.
pub fn kill_group(pid: u32) {
    signal_group(pid, libc::SIGKILL);
}

/// The live argv of `pid` as one string (`ps -o args= -p <pid>`), or `None` when it is unknown
/// (dead pid, unreadable). Blocking; callers off the async threads.
pub fn process_args(pid: u32) -> Option<String> {
    if pid <= 1 {
        return None;
    }
    let output = Command::new("ps")
        .args(["-o", "args=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None; // ps exits non-zero for a dead pid
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_alive_and_pid_zero_is_unknown() {
        assert_eq!(pid_state(std::process::id()), PidState::Alive);
        assert_eq!(pid_state(0), PidState::Unknown);
    }

    #[test]
    fn a_reaped_child_is_gone() {
        let mut child = Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert_eq!(pid_state(pid), PidState::Gone);
    }

    #[test]
    fn process_args_reads_the_argv_of_a_live_process() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let args = process_args(child.id());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(args.unwrap().contains("sleep 30"));
        assert!(process_args(child.id()).is_none());
    }

    #[test]
    fn signalling_a_pid_below_two_does_nothing() {
        signal_group(0, libc::SIGKILL);
        signal_group(1, libc::SIGKILL);
    }
}
