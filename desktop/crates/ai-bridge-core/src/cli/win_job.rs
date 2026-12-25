//! A Windows Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, created in-process.
//!
//! Ports the contract of `backend/src/core/win-job.ts` and the native helper
//! `backend/native/win-job` (`ai-bridge-job.exe`), minus the helper itself: the Node backend could
//! not put a child into a job directly, so it started a wrapper process whose only job was to hold
//! the job handle. The desktop app is native, so it holds the handle itself, and the wrapper, its
//! `--probe` and the PowerShell fallback are gone.
//!
//! Why a job at all: Windows has no process groups. `taskkill /T` walks the LIVE parent-child tree,
//! but git-bash (MSYS) starts its workers under a fork helper that exits at once, so they drop out
//! of the `claude -> bash` tree and survive every tree kill as orphans that keep running (and
//! billing). A job keeps every descendant regardless of reparenting. Closing the last handle to it
//! (this value dropped, or the app dying) makes the kernel end every process in it.
//!
//! The CLI is created suspended, put in its job, and only then resumed ([`resume_process`]),
//! exactly as the helper did, so not even its first child can escape the job. `tokio::process`
//! does not hand back the primary thread, so the new process is resumed whole through its handle
//! (`NtResumeProcess`). Only when that fails is its thread looked for in a Toolhelp snapshot, which
//! lists every thread of the computer: about 80 ms on a busy one, once for every process started.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

/// `CREATE_SUSPENDED` for `CommandExt::creation_flags`.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// `CREATE_NO_WINDOW`: no console flashes for a console program started from a GUI app.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A job whose last closed handle kills every process in it.
#[derive(Debug)]
pub struct Job {
    handle: HANDLE,
}

// SAFETY: a job handle is a kernel object reference; every operation on it is thread safe.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// Create the job, or the OS error when the job API is unavailable.
    pub fn create_kill_on_close() -> io::Result<Job> {
        Self::create(None)
    }

    /// A fresh named job lets a separately approved launcher join the test it belongs to.
    pub fn create_named_kill_on_close(name: &str) -> io::Result<Job> {
        let name: Vec<_> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(Some(0))
            .collect();
        Self::create(Some(&name))
    }

    fn create(name: Option<&[u16]>) -> io::Result<Job> {
        // SAFETY: plain kernel32 calls; `info` is a zeroed, correctly sized struct that outlives
        // the call, and the handle is closed on the failure path.
        unsafe {
            let handle = CreateJobObjectW(
                std::ptr::null(),
                name.map_or(std::ptr::null(), |s| s.as_ptr()),
            );
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            if name.is_some()
                && GetLastError() == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS
            {
                CloseHandle(handle);
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Test job already exists",
                ));
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set == 0 {
                let error = io::Error::last_os_error();
                CloseHandle(handle);
                return Err(error);
            }
            Ok(Job { handle })
        }
    }

    /// Put a process (and so everything it starts from now on) into the job.
    pub fn assign(&self, process: BorrowedHandle<'_>) -> io::Result<()> {
        // SAFETY: a borrowed handle is valid for the duration of the call.
        if unsafe { AssignProcessToJobObject(self.handle, process.as_raw_handle() as HANDLE) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn contains(&self, process: BorrowedHandle<'_>) -> bool {
        let mut member = 0;
        unsafe {
            windows_sys::Win32::System::JobObjects::IsProcessInJob(
                process.as_raw_handle() as HANDLE,
                self.handle,
                &mut member,
            ) != 0
                && member != 0
        }
    }

    /// End every process in the job now.
    pub fn terminate(&self) {
        // SAFETY: our own valid job handle. A job with no live process answers an error, which is
        // fine: there was nothing left to end.
        unsafe { TerminateJobObject(self.handle, 1) };
    }

    /// The processes the job itself accounts as active (`ActiveProcesses`).
    ///
    /// This is the job's own state, not the root pid's: `TerminateJobObject` is documented as
    /// `TerminateProcess` for each member, so the call returning does not prove the members have
    /// finished exiting. A terminated process can also stay counted while a handle to it is open;
    /// callers therefore release their process handles before trusting this count.
    pub fn active_processes(&self) -> io::Result<u32> {
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let mut returned = 0u32;
        // SAFETY: a valid job handle and a correctly sized out struct for this information class.
        let queried = unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                &mut returned,
            )
        };
        if queried == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.ActiveProcesses)
    }

    /// Terminate and wait (blocking) until the job reports no active process.
    ///
    /// Only for work already off the async workers, such as the abandoned-command cleanup thread;
    /// the normal command path polls [`Job::active_processes`] without blocking.
    pub fn terminate_and_wait(&self, timeout: Duration) -> io::Result<bool> {
        self.terminate();
        let deadline = Instant::now() + timeout;
        loop {
            if self.active_processes()? == 0 {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: closed exactly once. If processes are still in the job this is the moment the
        // kernel ends them (KILL_ON_JOB_CLOSE).
        unsafe { CloseHandle(self.handle) };
    }
}

#[link(name = "ntdll")]
extern "system" {
    /// Resumes every thread of a process. Exported since Windows XP, in no SDK header.
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// Resume a process created with [`CREATE_SUSPENDED`], whose id is `pid`.
pub fn resume_process(process: BorrowedHandle<'_>, pid: u32) -> io::Result<()> {
    // SAFETY: the handle is borrowed, so it is open for the whole call.
    let status = unsafe { NtResumeProcess(process.as_raw_handle() as HANDLE) };
    // An NTSTATUS below zero is a failure.
    if status >= 0 {
        return Ok(());
    }
    tracing::debug!(
        pid,
        status,
        "NtResumeProcess failed; looking for the thread instead"
    );
    resume_main_thread(pid)
}

/// Resume the primary thread of a process created with [`CREATE_SUSPENDED`].
///
/// A new suspended process has exactly one thread. Its id is found in a thread snapshot, retried
/// briefly in case the snapshot predates the process.
fn resume_main_thread(pid: u32) -> io::Result<()> {
    for attempt in 0..20 {
        if resume_threads_of(pid)? > 0 {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(5 * (attempt + 1)));
    }
    Err(io::Error::other(format!(
        "no thread found to resume for process {pid}"
    )))
}

/// Resume every thread `pid` owns; returns how many were resumed.
fn resume_threads_of(pid: u32) -> io::Result<usize> {
    // SAFETY: a thread snapshot walked with a correctly sized entry, then closed; every thread
    // handle opened is closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut resumed = 0;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == pid {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                if !thread.is_null() {
                    let previous = ResumeThread(thread);
                    CloseHandle(thread);
                    if previous != u32::MAX {
                        resumed += 1;
                    }
                }
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        let last = GetLastError();
        CloseHandle(snapshot);
        // ERROR_NO_MORE_FILES (18) ends a normal walk.
        if resumed == 0 && last != 0 && last != 18 {
            return Err(io::Error::from_raw_os_error(last as i32));
        }
        Ok(resumed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn a_job_can_be_created_and_dropped() {
        let job = Job::create_kill_on_close().expect("the job API is available");
        job.terminate(); // nothing in it: harmless
        drop(job);
    }

    /// The way back when the process cannot be resumed through its handle.
    #[test]
    fn a_suspended_process_runs_only_after_its_thread_is_resumed() {
        // `ping` with a count of 1 exits by itself; suspended it cannot.
        let mut child = Command::new("ping")
            .args(["-n", "1", "127.0.0.1"])
            .stdout(Stdio::null())
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(child.try_wait().unwrap().is_none(), "still suspended");
        resume_main_thread(child.id()).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success());
    }

    #[test]
    fn closing_the_job_ends_what_is_in_it() {
        let job = Job::create_kill_on_close().unwrap();
        let mut child = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        {
            use std::os::windows::io::AsHandle;
            job.assign(child.as_handle()).unwrap();
            resume_process(child.as_handle(), child.id()).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(child.try_wait().unwrap().is_none(), "running");
        drop(job);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the job did not end ping"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn termination_is_reported_empty_only_after_the_descendant_ends() {
        let job = Job::create_kill_on_close().unwrap();
        // The root `cmd` and the `start /b ping` descendant are both job members.
        let mut child = Command::new("cmd")
            .args([
                "/d",
                "/c",
                "start /b ping -n 60 127.0.0.1 & ping -n 60 127.0.0.1",
            ])
            .stdout(Stdio::null())
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        {
            use std::os::windows::io::AsHandle;
            job.assign(child.as_handle()).unwrap();
            resume_process(child.as_handle(), child.id()).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if job.active_processes().unwrap() >= 2 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the descendant never joined the job"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        job.terminate();
        let _ = child.wait();
        // The job's ActiveProcesses count can keep a terminated process while its handle is open.
        drop(child);
        assert!(
            job.terminate_and_wait(Duration::from_secs(10)).unwrap(),
            "the job must report no active process after termination"
        );
        assert_eq!(job.active_processes().unwrap(), 0);
    }
}
