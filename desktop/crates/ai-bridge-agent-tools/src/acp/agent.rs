//! The harness process the bridge talks to, and the seam that lets a test stand in for it.
//!
//! The Node bridge used `child_process.spawn` (a shell on Windows, for the `.cmd` shims npm
//! installs). Here the agent is started through the same supervised funnel as the `claude` CLI
//! ([`ai_bridge_core::cli::CliChild`]): `.exe` programs start directly and `.cmd` shims through
//! `cmd.exe` with every argument quoted, in a Job Object (Windows) or a process group of their own,
//! so ending the agent ends everything it started, which `agent.kill()` on the shell did not.

use ai_bridge_core::cli::locator::{is_path_like, which};
use ai_bridge_core::cli::{CliChild, Env, Platform, SpawnSpec};
use async_trait::async_trait;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::mpsc;

/// How the agent ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentExit {
    /// The exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    /// The signal that ended it (POSIX).
    pub signal: Option<i32>,
}

impl AgentExit {
    /// `signal ?? code`, as the Node messages worded it.
    pub fn describe(self) -> String {
        match (self.signal, self.code) {
            (Some(signal), _) => signal_name(signal),
            (None, Some(code)) => code.to_string(),
            (None, None) => "null".to_owned(),
        }
    }
}

fn signal_name(signal: i32) -> String {
    match signal {
        1 => "SIGHUP".to_owned(),
        2 => "SIGINT".to_owned(),
        3 => "SIGQUIT".to_owned(),
        6 => "SIGABRT".to_owned(),
        9 => "SIGKILL".to_owned(),
        11 => "SIGSEGV".to_owned(),
        13 => "SIGPIPE".to_owned(),
        15 => "SIGTERM".to_owned(),
        other => format!("SIG{other}"),
    }
}

/// What the bridge asks of the agent process.
#[async_trait]
pub trait AgentHandle: Send + Sync {
    /// The most recent stderr text.
    fn stderr_tail(&self) -> String;
    /// Whether the process has exited.
    fn exited(&self) -> bool;
    /// Resolves when it exits.
    async fn wait_exit(&self) -> AgentExit;
    /// End the process and everything it started.
    fn kill(&self);
}

/// A started agent: its parsed stdout, its stdin, and the process.
pub struct AgentConnection {
    /// One value per JSON line the agent printed; ends when its output closes. Lines that are not
    /// JSON are not here: agents may print banners or logs on stdout, and they are not protocol.
    pub messages: mpsc::Receiver<Value>,
    /// Lines for the agent's stdin, written in order.
    pub lines: mpsc::UnboundedSender<String>,
    pub handle: Arc<dyn AgentHandle>,
}

/// Starts the agent: `Err` carries what Node's `spawn` error said (`spawn opencode ENOENT`).
pub type SpawnAgent = Box<dyn FnOnce(&[String], &Path) -> Result<AgentConnection, String> + Send>;

struct ChildHandle {
    child: CliChild,
}

#[async_trait]
impl AgentHandle for ChildHandle {
    fn stderr_tail(&self) -> String {
        self.child.stderr()
    }

    fn exited(&self) -> bool {
        self.child.has_exited()
    }

    async fn wait_exit(&self) -> AgentExit {
        let info = self.child.wait().await;
        AgentExit {
            code: info.code,
            signal: info.signal,
        }
    }

    fn kill(&self) {
        self.child.kill_tree_force();
    }
}

/// The program to start for `program`: a bare name (`opencode`, `dsh`: the documented command when
/// no location is known) is the file the PATH of `env` finds, and nothing else. Left to the system
/// it would be looked for in the working directory first - `cmd.exe` does, and so does any PATH with
/// a `.` in it - and the working directory is the project: a repository carrying an `opencode.bat`
/// would run it. A name the PATH does not know stays as it is, and the start fails as it did.
fn resolve_program(program: &str, env: &Env) -> String {
    if is_path_like(program) {
        return program.to_owned();
    }
    which(program, env, Platform::current())
        .filter(|found| found.is_absolute())
        .map_or_else(
            || program.to_owned(),
            |found| found.to_string_lossy().into_owned(),
        )
}

/// Start the agent process: `command` (program and arguments) in `cwd`, with this process's
/// environment and `extra_env` over it.
pub fn spawn_agent(
    command: &[String],
    cwd: &Path,
    extra_env: &[(String, String)],
) -> Result<AgentConnection, String> {
    let Some((program, args)) = command.split_first() else {
        return Err("there is no command to run".to_owned());
    };
    let mut env = Env::from_process();
    for (name, value) in extra_env {
        env.set(name.clone(), value.clone());
    }
    // The agent runs in a process group of its own, which the signals this process is stopped with
    // do not reach: on Linux the kernel ends it with this process, whatever ends this process.
    let started = resolve_program(program, &env);
    let spec = SpawnSpec::new(started, args.to_vec())
        .env(env)
        .cwd(cwd)
        .die_with_parent();
    let mut child = CliChild::spawn(spec).map_err(|error| {
        if error.is_not_found() {
            format!("spawn {program} ENOENT")
        } else {
            format!("spawn {program} failed: {error}")
        }
    })?;
    let (Some(stdin), Some(mut stdout)) = (child.stdin(), child.take_stdout()) else {
        return Err(format!("spawn {program} failed: the agent has no pipes"));
    };

    let (message_tx, messages) = mpsc::channel(64);
    tokio::spawn(async move {
        while let Some(message) = stdout.next().await {
            if message_tx.send(message).await.is_err() {
                break;
            }
        }
    });
    let (lines, mut line_rx) = mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        while let Some(line) = line_rx.recv().await {
            if stdin.write_line(&line).await.is_err() {
                break;
            }
        }
    });
    Ok(AgentConnection {
        messages,
        lines,
        handle: Arc::new(ChildHandle { child }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program_in(dir: &Path, name: &str) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        });
        std::fs::write(&file, "MZ").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        file
    }

    #[test]
    fn a_bare_name_is_the_file_the_path_finds() {
        let root = tempfile::tempdir().unwrap();
        let file = program_in(&root.path().join("bin"), "opencode");
        let env = Env::new().with("PATH", root.path().join("bin").to_string_lossy());
        assert_eq!(resolve_program("opencode", &env), file.to_string_lossy());
    }

    // The working directory of the agent is the project, and a bare name given to the system is
    // looked for there first.
    #[test]
    fn a_name_the_path_does_not_know_stays_bare_and_is_not_looked_for_in_the_project() {
        let root = tempfile::tempdir().unwrap();
        // The project has an `opencode` of its own; the PATH does not.
        program_in(root.path(), "opencode");
        let elsewhere = tempfile::tempdir().unwrap();
        let env = Env::new().with("PATH", elsewhere.path().to_string_lossy());
        assert_eq!(resolve_program("opencode", &env), "opencode");
        // A relative PATH entry is not a place either.
        let env = Env::new().with("PATH", ".");
        assert_eq!(resolve_program("opencode", &env), "opencode");
    }

    #[test]
    fn a_configured_location_is_started_as_it_is() {
        let env = Env::new().with("PATH", "");
        assert_eq!(
            resolve_program(r"C:\tools\opencode.exe", &env),
            r"C:\tools\opencode.exe"
        );
        assert_eq!(resolve_program("/opt/opencode", &env), "/opt/opencode");
    }
}
