//! Starting an editor, a terminal or a helper that outlives the call.
//!
//! The Node bridge used `spawn(..., { detached: true })` and `execFile`. A [`Launch`] is the same
//! thing as data: what to run, with which arguments, where, and what kind of window it gets. The
//! planning code ([`super::open`]) builds `Launch` values and never starts anything itself, so it
//! is tested without a process; [`OsLauncher`] is the one place that does.
//!
//! These processes are deliberately **not** put in the kill-on-close job object the chat CLIs run
//! in (`cli::spawn`): an editor or a terminal the user asked for must stay when the app closes.
//! [`crate::cli::command::Command`] stays the runner for short commands whose output is wanted.

use async_trait::async_trait;
use std::path::PathBuf;
use std::process::Stdio;

/// What kind of window the new process gets (Windows; other systems ignore it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMode {
    /// No console window of its own: editors and helpers.
    Hidden,
    /// A console window of its own: a terminal running the shell or `claude`.
    NewConsole,
}

/// One process to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// Windows: the last argument is a pre-quoted `cmd` line and goes to `CreateProcess` as is.
    pub verbatim_last_arg: bool,
    pub cwd: Option<PathBuf>,
    /// Extra environment variables on top of ours.
    pub env: Vec<(String, String)>,
    pub window: WindowMode,
    /// Wait for it to exit and fail on a non-zero status. For helpers that finish at once
    /// (`open`, `osascript`); an editor or a terminal keeps running and is never waited for.
    pub wait: bool,
}

impl Launch {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            verbatim_last_arg: false,
            cwd: None,
            env: Vec::new(),
            window: WindowMode::Hidden,
            wait: false,
        }
    }

    pub fn in_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    pub fn in_new_console(mut self) -> Self {
        self.window = WindowMode::NewConsole;
        self
    }

    pub fn waiting(mut self) -> Self {
        self.wait = true;
        self
    }

    pub fn with_env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    pub fn verbatim(mut self) -> Self {
        self.verbatim_last_arg = true;
        self
    }
}

/// Why a process did not start (or, for a waited one, did not succeed).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LaunchError(pub String);

#[async_trait]
pub trait Launcher: Send + Sync {
    async fn launch(&self, launch: Launch) -> Result<(), LaunchError>;
}

/// Starts real processes.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsLauncher;

#[async_trait]
impl Launcher for OsLauncher {
    async fn launch(&self, launch: Launch) -> Result<(), LaunchError> {
        tokio::task::spawn_blocking(move || spawn(&launch))
            .await
            .map_err(|e| LaunchError(e.to_string()))?
    }
}

/// `CREATE_NO_WINDOW`
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// `CREATE_NEW_CONSOLE`
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
/// `CREATE_NEW_PROCESS_GROUP`: a Ctrl+C aimed at the app does not reach the editor.
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

fn spawn(launch: &Launch) -> Result<(), LaunchError> {
    let mut command = std::process::Command::new(&launch.program);
    match launch.args.split_last() {
        #[cfg(windows)]
        Some((last, rest)) if launch.verbatim_last_arg => {
            use std::os::windows::process::CommandExt;
            command.args(rest);
            command.raw_arg(last);
        }
        _ => {
            command.args(&launch.args);
        }
    }
    if let Some(cwd) = &launch.cwd {
        command.current_dir(cwd);
    }
    for (name, value) in &launch.env {
        command.env(name, value);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let window = match launch.window {
            WindowMode::Hidden => CREATE_NO_WINDOW,
            WindowMode::NewConsole => CREATE_NEW_CONSOLE,
        };
        command.creation_flags(window | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group: closing the app does not signal it.
        command.process_group(0);
    }

    let mut child = command.spawn().map_err(|e| {
        // "not found" is spelled by us, so callers (the Linux sound player falling back from
        // paplay to aplay) do not depend on the wording of the operating system.
        if e.kind() == std::io::ErrorKind::NotFound {
            LaunchError(format!("could not start {}: not found", launch.program))
        } else {
            LaunchError(format!("could not start {}: {e}", launch.program))
        }
    })?;
    if launch.wait {
        let status = child
            .wait()
            .map_err(|e| LaunchError(format!("{} did not finish: {e}", launch.program)))?;
        if !status.success() {
            let code = status
                .code()
                .map_or_else(|| "a signal".to_owned(), |c| format!("exit code {c}"));
            return Err(LaunchError(format!(
                "{} failed with {code}",
                launch.program
            )));
        }
    } else {
        // Reap it when it ends so it does not linger as a zombie on Unix.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

/// A [`Launcher`] that records and starts nothing.
#[cfg(test)]
#[derive(Default)]
pub struct RecordingLauncher {
    launches: std::sync::Mutex<Vec<Launch>>,
    failure: std::sync::Mutex<Option<LaunchError>>,
}

#[cfg(test)]
impl RecordingLauncher {
    pub fn launches(&self) -> Vec<Launch> {
        self.launches.lock().unwrap().clone()
    }

    pub fn fail_with(&self, error: &str) {
        *self.failure.lock().unwrap() = Some(LaunchError(error.to_owned()));
    }
}

#[cfg(test)]
#[async_trait]
impl Launcher for RecordingLauncher {
    async fn launch(&self, launch: Launch) -> Result<(), LaunchError> {
        self.launches.lock().unwrap().push(launch);
        match self.failure.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_built_up_from_its_program_and_arguments() {
        let launch = Launch::new("code", vec!["--goto".into(), "a.ts:1".into()])
            .in_dir("/p")
            .in_new_console()
            .waiting()
            .with_env("PATH", "/x")
            .verbatim();
        assert_eq!(launch.program, "code");
        assert_eq!(launch.cwd, Some(PathBuf::from("/p")));
        assert_eq!(launch.window, WindowMode::NewConsole);
        assert!(launch.wait && launch.verbatim_last_arg);
        assert_eq!(launch.env, vec![("PATH".to_owned(), "/x".to_owned())]);
        assert_eq!(
            Launch::new("x", vec![]).window,
            WindowMode::Hidden,
            "a window-less launch is the default"
        );
    }

    #[tokio::test]
    async fn a_program_that_does_not_exist_is_a_launch_error_naming_it() {
        let error = OsLauncher
            .launch(Launch::new(
                "definitely-not-a-real-program-ai-bridge",
                vec![],
            ))
            .await
            .unwrap_err();
        assert!(
            error
                .0
                .contains("could not start definitely-not-a-real-program-ai-bridge"),
            "{error}"
        );
    }

    /// A program every machine this test runs on has, with arguments that make it succeed or fail.
    fn shell(script: &str) -> Launch {
        if cfg!(windows) {
            Launch::new(
                "cmd",
                vec!["/d".into(), "/s".into(), "/c".into(), script.into()],
            )
        } else {
            Launch::new("sh", vec!["-c".into(), script.into()])
        }
    }

    #[tokio::test]
    async fn a_waited_launch_succeeds_on_a_zero_exit() {
        OsLauncher.launch(shell("exit 0").waiting()).await.unwrap();
    }

    #[tokio::test]
    async fn a_waited_launch_reports_a_non_zero_exit() {
        let error = OsLauncher
            .launch(shell("exit 3").waiting())
            .await
            .unwrap_err();
        assert!(error.0.contains("exit code 3"), "{error}");
    }

    #[tokio::test]
    async fn an_unwaited_launch_returns_once_started_and_does_not_report_the_exit() {
        OsLauncher.launch(shell("exit 3")).await.unwrap();
    }

    #[tokio::test]
    async fn the_working_directory_and_environment_reach_the_process() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.txt");
        let script = if cfg!(windows) {
            format!(
                "cd > {} & echo %AIB_LAUNCH_TEST%>> {}",
                out.display(),
                out.display()
            )
        } else {
            format!(
                "pwd > '{}'; echo $AIB_LAUNCH_TEST >> '{}'",
                out.display(),
                out.display()
            )
        };
        OsLauncher
            .launch(
                shell(&script)
                    .in_dir(dir.path())
                    .with_env("AIB_LAUNCH_TEST", "hello-env")
                    .waiting(),
            )
            .await
            .unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains("hello-env"), "{text}");
        let first = text.lines().next().unwrap().trim().to_lowercase();
        assert!(
            first.ends_with(
                &dir.path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_lowercase()
            ),
            "{first}"
        );
    }
}
