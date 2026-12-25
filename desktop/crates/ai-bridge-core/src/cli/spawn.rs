//! Starting a process the one way every CLI start goes: platform launch plan, clean environment,
//! no console window, and (Windows) inside a Job Object before it can run.
//!
//! This is the shared funnel of `Claude.spawnWith` and `runExecFile`
//! (`backend/src/core/claude.ts`) for [`super::child::CliChild`] (the long-lived chat CLI) and
//! [`super::command`] (the short-lived commands): the job object, the environment and the process
//! tracking are decided in one place so nothing that keeps a CLI supervised is skipped for either.
//!
//! # Windows: the job before the first instruction
//!
//! The process is created suspended, assigned to its job, and only then resumed
//! ([`super::win_job::resume_process`]). Nothing the CLI starts can therefore escape the job:
//! the window the Node wrapper had (it assigned the CLI after `Process.Start`) does not exist
//! here. Should the job be unavailable (the API refused, or the app itself runs in a job that
//! forbids nesting) the process is started without it, a warning is logged, and killing falls
//! back to walking the process tree ([`super::windows_processes::terminate_tree`]): a missing job
//! only reopens the orphan gap, it must never block a chat.
//!
//! # POSIX: its own process group
//!
//! The child leads a new process group (`detached: true` in the Node spawn), so one signal to the
//! negative pid reaches the CLI plus every descendant.

use super::env::Env;
use super::process_tree::KillHandle;
use super::win_exec::LaunchRefused;
use std::io;
use std::path::Path;
use std::process::Stdio;
use tokio::process::Child;

/// What to execute and how its arguments must be passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    /// Windows only: the last argument is a pre-quoted `cmd` line and goes to `CreateProcess`
    /// verbatim.
    pub verbatim_last_arg: bool,
}

/// Decide how to start `command` with `args` on this platform.
///
/// Windows: [`super::win_exec::plan_windows_launch`]. Elsewhere the command runs directly, with
/// no shell and so no tokenization to defend against.
pub fn plan_launch(command: &str, args: &[String], env: &Env) -> Result<LaunchPlan, LaunchRefused> {
    #[cfg(windows)]
    {
        let launch =
            super::win_exec::plan_windows_launch(command, args, env.get_non_empty("ComSpec"))?;
        Ok(LaunchPlan {
            program: launch.file,
            args: launch.args,
            verbatim_last_arg: launch.verbatim_arguments,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = env;
        Ok(LaunchPlan {
            program: command.to_owned(),
            args: args.to_vec(),
            verbatim_last_arg: false,
        })
    }
}

/// A started process and the handle that ends its whole tree.
pub(crate) struct Started {
    pub child: Child,
    pub kill: KillHandle,
}

/// Start `plan` with exactly `env` (the parent's variables are not inherited), in `cwd`.
pub(crate) fn start(
    plan: &LaunchPlan,
    env: &Env,
    cwd: Option<&Path>,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
    die_with_parent: bool,
) -> io::Result<Started> {
    let mut command = tokio::process::Command::new(&plan.program);
    match plan.args.split_last() {
        #[cfg(windows)]
        Some((last, rest)) if plan.verbatim_last_arg => {
            command.args(rest);
            command.raw_arg(last);
        }
        _ => {
            command.args(&plan.args);
        }
    }
    command.env_clear();
    for (name, value) in env.iter() {
        command.env(name, value);
    }
    // A process that runs in a project must not find a program by searching that project: see
    // `win_exec::cwd_search_guard`. Every route that puts `cmd.exe` between us and a program
    // (the `.cmd` launchers and the bare names) is covered here, whoever built the plan.
    if cfg!(windows) {
        if let Some((name, value)) = super::win_exec::cwd_search_guard(&plan.program, env) {
            command.env(name, value);
        }
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.stdin(stdin).stdout(stdout).stderr(stderr);
    // The tree is ended by the KillHandle; this covers the root if everything else is skipped.
    command.kill_on_drop(true);
    #[cfg(target_os = "linux")]
    {
        if die_with_parent {
            die_with_parent_on_linux(&mut command);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Elsewhere: the Windows job object, and no such call on macOS.
        let _ = die_with_parent;
    }
    start_platform(command)
}

/// `PR_SET_PDEATHSIG` with `SIGKILL`: the kernel ends the child when the thread that started it
/// ends. A child that was started and then lost its parent before the call is not left running.
#[cfg(target_os = "linux")]
fn die_with_parent_on_linux(command: &mut tokio::process::Command) {
    let parent = std::process::id();
    // SAFETY: the closure runs between fork and exec and calls only `prctl` and `getppid`, both
    // async-signal-safe, and allocates nothing.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGKILL as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            ) == -1
            {
                return Err(io::Error::last_os_error());
            }
            // The parent may already be gone: the signal only follows a death after this call.
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

#[cfg(windows)]
fn start_platform(mut command: tokio::process::Command) -> io::Result<Started> {
    use super::win_job::{resume_process, Job, CREATE_NO_WINDOW, CREATE_SUSPENDED};
    use std::os::windows::io::BorrowedHandle;

    command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    let mut child = command.spawn()?;
    let pid = child
        .id()
        .ok_or_else(|| io::Error::other("the process ended before it could be supervised"))?;

    let handle = child
        .raw_handle()
        .ok_or_else(|| io::Error::other("the process ended before it could be supervised"))?;
    // SAFETY: the handle belongs to `child`, which outlives this borrow.
    let handle = unsafe { BorrowedHandle::borrow_raw(handle) };
    let job = match Job::create_kill_on_close() {
        Ok(job) => match job.assign(handle) {
            Ok(()) => Some(job),
            Err(error) => {
                tracing::warn!(pid, %error, "could not put the CLI in a job object; running without the orphan guard");
                None
            }
        },
        Err(error) => {
            tracing::warn!(pid, %error, "job objects are unavailable; running without the orphan guard");
            None
        }
    };
    let kill = KillHandle::new(pid, job);

    if let Err(error) = resume_process(handle, pid) {
        kill.kill_tree_force();
        let _ = child.start_kill();
        return Err(io::Error::other(format!(
            "could not resume the CLI after putting it in its job: {error}"
        )));
    }
    Ok(Started { child, kill })
}

#[cfg(unix)]
fn start_platform(mut command: tokio::process::Command) -> io::Result<Started> {
    command.process_group(0);
    let child = command.spawn()?;
    let pid = child
        .id()
        .ok_or_else(|| io::Error::other("the process ended before it could be supervised"))?;
    Ok(Started {
        child,
        kill: KillHandle::new(pid),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_keeps_the_arguments_as_given_off_windows_and_plans_cmd_on_windows() {
        let env = Env::new().with("ComSpec", "C:\\Windows\\System32\\cmd.exe");
        let args = vec!["--version".to_owned()];
        let plan = plan_launch("claude.exe", &args, &env).unwrap();
        // An .exe is started directly on every platform.
        assert_eq!(plan.program, "claude.exe");
        assert_eq!(plan.args, args);
        assert!(!plan.verbatim_last_arg);

        let cmd_plan = plan_launch("claude.cmd", &args, &env).unwrap();
        if cfg!(windows) {
            assert_eq!(cmd_plan.program, "C:\\Windows\\System32\\cmd.exe");
            assert!(cmd_plan.verbatim_last_arg);
            assert_eq!(cmd_plan.args[..4], ["/d", "/v:off", "/s", "/c"]);
        } else {
            assert_eq!(cmd_plan.program, "claude.cmd");
        }
    }

    #[test]
    fn a_refused_argument_fails_the_plan_on_windows() {
        let env = Env::new();
        let args = vec!["--x".to_owned(), "%PATH%".to_owned()];
        let plan = plan_launch("claude.cmd", &args, &env);
        assert_eq!(plan.is_err(), cfg!(windows));
    }
}
