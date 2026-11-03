//! Ending a CLI together with everything it started, and asking whether a pid is alive.
//!
//! Ports `Claude.killTree` / `killTreeNonBlocking` (`backend/src/core/claude.ts`) and the pid
//! helpers of `backend/src/core/cli-registry.ts`.
//!
//! * Windows: the CLI runs in a Job Object ([`super::win_job`]); ending the tree is
//!   `TerminateJobObject`, which also takes MSYS workers that reparented out of the process tree.
//!   When no job could be made (the job API unavailable, or the process already in a job that
//!   forbids nesting) the tree is walked and ended through Toolhelp
//!   ([`super::windows_processes::terminate_tree`], the native `taskkill /F /T`).
//! * POSIX: the CLI leads its own process group; the group is signalled.
//!
//! Windows has no graceful signal for a console-less child, so [`KillHandle::kill_tree`] and
//! [`KillHandle::kill_tree_force`] are the same there; on POSIX the first is `SIGTERM` and the
//! second `SIGKILL`, which is the escalation ladder of `restartClaudeSessionProcess`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(unix)]
pub use super::posix::PidState;
#[cfg(windows)]
pub use super::windows_processes::PidState;

/// Whether `pid` names a running process (platform implementation).
pub fn pid_state(pid: u32) -> PidState {
    #[cfg(windows)]
    {
        super::windows_processes::pid_state(pid)
    }
    #[cfg(unix)]
    {
        super::posix::pid_state(pid)
    }
}

/// `process.kill(pid, 0)`, but access denied counts as alive: the process exists, we just may not
/// touch it. The conservative reading for "is this owner still running".
pub fn pid_alive(pid: u32) -> bool {
    pid_state(pid) == PidState::Alive
}

struct Inner {
    pid: u32,
    /// Set once the child has been reaped. After that the pid may belong to someone else, so a
    /// raw pid or group signal must not be sent (the Node code checked `exitCode`/`signalCode`).
    exited: AtomicBool,
    #[cfg(windows)]
    job: Option<super::win_job::Job>,
}

/// A cheap, clonable way to end a CLI's whole tree from anywhere, including `Services::shutdown`.
#[derive(Clone)]
pub struct KillHandle {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for KillHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KillHandle")
            .field("pid", &self.inner.pid)
            .field("exited", &self.inner.exited.load(Ordering::SeqCst))
            .finish()
    }
}

impl KillHandle {
    #[cfg(windows)]
    pub(super) fn new(pid: u32, job: Option<super::win_job::Job>) -> Self {
        Self {
            inner: Arc::new(Inner {
                pid,
                exited: AtomicBool::new(false),
                job,
            }),
        }
    }

    #[cfg(unix)]
    pub(super) fn new(pid: u32) -> Self {
        Self {
            inner: Arc::new(Inner {
                pid,
                exited: AtomicBool::new(false),
            }),
        }
    }

    /// A handle with nothing behind it, for a test's fake child: ending it signals nobody.
    #[cfg(test)]
    pub(crate) fn nobody(pid: u32) -> Self {
        #[cfg(windows)]
        let handle = Self::new(pid, None);
        #[cfg(unix)]
        let handle = Self::new(pid);
        handle.mark_exited();
        handle
    }

    pub fn pid(&self) -> u32 {
        self.inner.pid
    }

    /// Whether the job (Windows) guards this child. Always `true` on POSIX, where the process
    /// group plays that role.
    pub fn is_guarded(&self) -> bool {
        #[cfg(windows)]
        {
            self.inner.job.is_some()
        }
        #[cfg(unix)]
        {
            true
        }
    }

    /// The child was reaped: its pid is no longer ours to signal.
    pub(crate) fn mark_exited(&self) {
        self.inner.exited.store(true, Ordering::SeqCst);
    }

    pub fn has_exited(&self) -> bool {
        self.inner.exited.load(Ordering::SeqCst)
    }

    /// End whatever the CLI left behind after its own exit. Windows: the job takes every member
    /// with it, which is what closing the job handle did for the helper. POSIX: nothing, as in
    /// Node (a detached group simply outlives its leader).
    pub(crate) fn reap_leftovers(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.inner.job {
            job.terminate();
        }
    }

    /// Whether the guarded tree is known to be empty.
    ///
    /// Windows asks the job's `ActiveProcesses` count, which is the authority on the whole tree.
    /// A process that already ended, but whose handle is still open, can still be counted, so the
    /// caller releases its own process handle first. Without a job only the leader can be
    /// observed, and that is never taken as proof that its descendants ended.
    #[cfg(windows)]
    pub(crate) fn is_empty(&self) -> std::io::Result<bool> {
        if let Some(job) = &self.inner.job {
            return Ok(job.active_processes()? == 0);
        }
        Ok(self.has_exited() || !pid_alive(self.inner.pid))
    }

    /// End the tree and wait (blocking) until the job reports it empty.
    ///
    /// Only for cleanup that already runs off the async workers, such as the abandoned-command
    /// guard thread. The normal command path polls [`KillHandle::is_empty`] asynchronously.
    #[cfg(windows)]
    pub(crate) fn kill_tree_and_wait(&self, timeout: std::time::Duration) -> std::io::Result<bool> {
        if let Some(job) = &self.inner.job {
            return job.terminate_and_wait(timeout);
        }
        if !self.has_exited() {
            super::windows_processes::terminate_tree(self.inner.pid);
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if self.has_exited() || !pid_alive(self.inner.pid) {
                return Ok(true);
            }
            if std::time::Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Ask the tree to end: `SIGTERM` to the group on POSIX; on Windows there is no softer
    /// option, so the tree is ended.
    pub fn kill_tree(&self) {
        self.end_tree(false);
    }

    /// End the tree for good: `SIGKILL` to the group on POSIX.
    pub fn kill_tree_force(&self) {
        self.end_tree(true);
    }

    fn end_tree(&self, force: bool) {
        #[cfg(windows)]
        {
            let _ = force;
            if let Some(job) = &self.inner.job {
                // The job's identity is the handle, not a pid: safe even after the root exited,
                // and it is what reaches the workers that left the process tree.
                job.terminate();
            } else if !self.has_exited() {
                super::windows_processes::terminate_tree(self.inner.pid);
            }
        }
        #[cfg(unix)]
        {
            if self.has_exited() {
                return;
            }
            if force {
                super::posix::kill_group(self.inner.pid);
            } else {
                super::posix::terminate_group(self.inner.pid);
            }
        }
    }
}
