//! Running a command once, with a timeout, and decoding what it printed.
//!
//! Ports `backend/src/core/command.ts` and its tests, and the `execFile` half of
//! `Claude.runExecFile` / `execViaCmdArgv` (`claude.ts`, `win-exec.ts`): this is the ONE place the
//! platform differences of a short-lived command are decided (Windows `cmd.exe` quoting, the
//! unix login shell, the augmented PATH, PATHEXT launcher resolution). Callers describe WHAT to
//! run; [`Command`] decides HOW. It holds no tool-specific policy: auth-token stripping,
//! `CLAUDE_CONFIG_DIR`, the `--version` probe all belong to the adapters that build a command.
//!
//! The timeout kills the whole tree (the process runs in its job / process group like a chat CLI
//! does), and a failure carries the captured output, so callers can classify it by what the
//! command said (an install that failed for permissions, a version that is not installed).
//! Output is decoded with [`super::console_encoding::decode_console_output`].

use super::augmented_path::augmented_env;
use super::console_encoding::decode_console_output;
use super::env::{Env, Platform};
use super::locator;
use super::process_tree::KillHandle;
use super::spawn::{start, LaunchPlan};
use super::win_exec::LaunchRefused;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// `DEFAULT_TIMEOUT_MS` of `command.ts`.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// Node's `execFile` default `maxBuffer`.
pub const DEFAULT_MAX_BUFFER: usize = 1024 * 1024;
/// How long the readers get to drain after the process was killed. An inherited pipe may never
/// close; `Claude.runExecFile` bounded the same wait at five seconds.
const DRAIN_AFTER_KILL: Duration = Duration::from_secs(5);

/// How to invoke the command's process. The distinction only matters on unix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellKind {
    /// Non-interactive. Windows: through `cmd.exe` as an argv array (no shell tokenization; the
    /// launcher resolves via PATHEXT). Unix: the binary directly, no shell.
    #[default]
    Direct,
    /// Unix only: inside an interactive login shell (`$SHELL -l -i -c`) so the command sees the
    /// PATH the user's rc files export (nvm, volta, ...). Windows has no equivalent and treats it
    /// as `Direct`.
    LoginInteractive,
}

#[derive(Debug, Clone, Default)]
pub struct CommandOptions {
    pub cwd: Option<PathBuf>,
    /// Default [`DEFAULT_TIMEOUT`].
    pub timeout: Option<Duration>,
    /// Bytes of output kept per stream; default [`DEFAULT_MAX_BUFFER`].
    pub max_buffer: Option<usize>,
    /// Extra environment, layered on top of the augmented one (these win on conflict).
    pub env: Option<Env>,
    /// Variables of the app's own environment the command must not inherit, removed after
    /// [`Self::env`] is layered on (a name in both is removed).
    pub env_remove: Vec<String>,
    pub shell: ShellKind,
    /// Bytes the command reads on stdin, closed after them. `None` is no stdin at all.
    pub input: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    pub stdout: String,
    pub stderr: String,
}

/// Exact subprocess bytes for protocols such as Git's NUL-delimited path lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawCommandResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum CommandErrorKind {
    /// An argument cannot be passed to `cmd.exe` intact.
    #[error("{0}")]
    Refused(#[from] LaunchRefused),
    #[error("{0}")]
    Spawn(io::Error),
    #[error("Command timed out.")]
    TimedOut,
    #[error("Command failed{}", match .0 { Some(code) => format!(" with exit code {code}"), None => String::new() })]
    Exited(Option<i32>),
    #[error("Command output exceeded the buffer.")]
    OutputTooLarge,
}

/// A command that did not succeed, with whatever it printed before.
#[derive(Debug, thiserror::Error)]
#[error("{kind}")]
pub struct CommandError {
    pub kind: CommandErrorKind,
    pub stdout: String,
    pub stderr: String,
}

impl CommandError {
    fn bare(kind: CommandErrorKind) -> Self {
        Self {
            kind,
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    pub fn timed_out(&self) -> bool {
        matches!(self.kind, CommandErrorKind::TimedOut)
    }
}

/// A single external-command invocation.
#[derive(Debug, Clone)]
pub struct Command {
    pub bin: String,
    pub args: Vec<String>,
    pub options: CommandOptions,
}

impl Command {
    pub fn new(bin: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            bin: bin.into(),
            args,
            options: CommandOptions::default(),
        }
    }

    pub fn with_options(mut self, options: CommandOptions) -> Self {
        self.options = options;
        self
    }

    /// Env = the augmented PATH with the caller's overrides layered on top, minus the variables
    /// the caller asked not to inherit.
    fn env(&self) -> Env {
        let mut env = augmented_env(self.options.env.as_ref());
        for name in &self.options.env_remove {
            env.remove(name);
        }
        env
    }

    /// What to execute, for `platform`.
    ///
    /// * Windows: [`plan_launch`] (`execViaCmdArgv`): `.exe` directly, `.cmd` as one pre-quoted
    ///   `cmd /c` line, anything else through `cmd /c <name>` with the unsafe values refused.
    /// * Unix, `Direct`: the binary itself.
    /// * Unix, `LoginInteractive`: `$SHELL -l -i -c "<bin> <args>"`; fish rejects `-i` in this
    ///   form, so a fish user gets `/bin/sh`. The line is the plain join of the words, as it was.
    pub fn plan_exec(
        &self,
        platform: Platform,
        env: &Env,
        shell_env: Option<&str>,
    ) -> Result<LaunchPlan, LaunchRefused> {
        match platform {
            Platform::Windows => {
                let launch = super::win_exec::plan_windows_launch(
                    &self.bin,
                    &self.args,
                    env.get_non_empty("ComSpec"),
                )?;
                Ok(LaunchPlan {
                    program: launch.file,
                    args: launch.args,
                    verbatim_last_arg: launch.verbatim_arguments,
                })
            }
            Platform::Unix if self.options.shell == ShellKind::LoginInteractive => {
                let user_shell = shell_env.filter(|s| !s.is_empty()).unwrap_or("/bin/sh");
                let shell = if user_shell.ends_with("/fish") {
                    "/bin/sh"
                } else {
                    user_shell
                };
                let line = std::iter::once(self.bin.as_str())
                    .chain(self.args.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(" ");
                Ok(LaunchPlan {
                    program: shell.to_owned(),
                    args: vec!["-l".into(), "-i".into(), "-c".into(), line],
                    verbatim_last_arg: false,
                })
            }
            Platform::Unix => Ok(LaunchPlan {
                program: self.bin.clone(),
                args: self.args.clone(),
                verbatim_last_arg: false,
            }),
        }
    }

    /// Run once and capture stdout and stderr. Fails on a non-zero exit, a timeout, an
    /// unstartable program or too much output, always with the captured text attached.
    pub async fn exec(&self) -> Result<CommandResult, CommandError> {
        let result = self.exec_raw().await?;
        Ok(CommandResult {
            stdout: decode_console_output(&result.stdout),
            stderr: decode_console_output(&result.stderr),
        })
    }

    /// Run with the same process limits and cleanup, preserving stdout bytes exactly.
    pub async fn exec_raw(&self) -> Result<RawCommandResult, CommandError> {
        let env = self.env();
        let platform = Platform::current();
        // A bare name is turned into the file PATH finds before anything is planned: see
        // [`resolve_bare_command`].
        let plan = self
            .resolved(&env, platform)
            .plan_exec(platform, &env, std::env::var("SHELL").ok().as_deref())
            .map_err(|e| CommandError::bare(e.into()))?;
        run_plan_input(
            &plan,
            &env,
            self.options.cwd.as_deref(),
            self.options.timeout.unwrap_or(DEFAULT_TIMEOUT),
            self.options.max_buffer.unwrap_or(DEFAULT_MAX_BUFFER),
            self.options.input.clone(),
        )
        .await
    }

    /// This command with a bare program name replaced by the file PATH resolves it to.
    fn resolved(&self, env: &Env, platform: Platform) -> Command {
        // The login shell looks the name up itself, with the PATH the user's rc files export.
        let bin = match self.options.shell {
            ShellKind::Direct => resolve_bare_command(&self.bin, env, platform),
            ShellKind::LoginInteractive => self.bin.clone(),
        };
        Command {
            bin,
            ..self.clone()
        }
    }

    /// Absolute path of the binary that will ACTUALLY run, or `None` when it is not found. On
    /// Windows the extension-less MSYS script next to a `.cmd` is skipped (see
    /// [`super::which_launcher`]).
    pub fn which(&self) -> Option<PathBuf> {
        locator::which(&self.bin, &self.env(), Platform::current())
    }
}

/// The file a bare program name stands for, found on `env`'s PATH and nowhere else.
///
/// On Windows a bare name given to `cmd /c` is looked for in the current directory first, and the
/// current directory of a command is often a project: a repository carrying a `git.bat` would have
/// it run the first time the app lists its files. The name is resolved here instead, in process, with
/// the same PATH and PATHEXT rules `where` has but without the current directory, and the file that
/// comes back is started directly (`.exe`) or as a full path through `cmd.exe` (`.cmd`, `.bat`).
///
/// A name that is already a path, a lookup that finds nothing, and a file that is neither an
/// executable nor a batch file all come back as they are; those take the legacy route, which
/// `win_exec::cwd_search_guard` keeps out of the working directory. Unchanged off Windows, where a
/// program is looked up on PATH alone.
pub fn resolve_bare_command(bin: &str, env: &Env, platform: Platform) -> String {
    if platform != Platform::Windows || locator::is_path_like(bin) {
        return bin.to_owned();
    }
    match locator::which(bin, env, platform) {
        // A relative PATH entry would resolve against whatever directory the child starts in.
        Some(found)
            if found.is_absolute()
                && super::win_exec::assert_resolved_windows_launcher(&found.to_string_lossy())
                    .is_ok() =>
        {
            found.to_string_lossy().into_owned()
        }
        _ => bin.to_owned(),
    }
}

/// Start `plan` and collect its output. The shared runner of [`Command::exec`] and of the
/// Claude-specific short commands.
pub async fn run_plan(
    plan: &LaunchPlan,
    env: &Env,
    cwd: Option<&Path>,
    timeout: Duration,
    max_buffer: usize,
) -> Result<CommandResult, CommandError> {
    let result = run_plan_raw(plan, env, cwd, timeout, max_buffer).await?;
    Ok(CommandResult {
        stdout: decode_console_output(&result.stdout),
        stderr: decode_console_output(&result.stderr),
    })
}

/// The same bounded process runner without console decoding of successful output.
pub async fn run_plan_raw(
    plan: &LaunchPlan,
    env: &Env,
    cwd: Option<&Path>,
    timeout: Duration,
    max_buffer: usize,
) -> Result<RawCommandResult, CommandError> {
    run_plan_input(plan, env, cwd, timeout, max_buffer, None).await
}

/// The same runner, feeding `input` to the command's stdin and closing it.
async fn run_plan_input(
    plan: &LaunchPlan,
    env: &Env,
    cwd: Option<&Path>,
    timeout: Duration,
    max_buffer: usize,
    input: Option<Vec<u8>>,
) -> Result<RawCommandResult, CommandError> {
    let started = start(
        plan,
        env,
        cwd,
        if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        },
        Stdio::piped(),
        Stdio::piped(),
        false,
    )
    .map_err(|e| CommandError::bare(CommandErrorKind::Spawn(e)))?;
    let super::spawn::Started { mut child, kill } = started;

    // Written beside the readers, so a command that fills its stdout before it has read all of its
    // stdin cannot deadlock. A command that stops reading ends the write with a broken pipe.
    let writer = input.zip(child.stdin.take()).map(|(input, mut stdin)| {
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        })
    });
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out = tokio::spawn(collect(stdout, max_buffer, kill.clone()));
    let err = tokio::spawn(collect(stderr, max_buffer, kill.clone()));
    // A run that is dropped before it ends (its request was cancelled) takes the tree with it.
    let mut cancelled = EndOnDrop {
        kill: Some(kill.clone()),
        readers: [out.abort_handle(), err.abort_handle()],
    };

    let waited = tokio::time::timeout(timeout, child.wait()).await;
    let (status, timed_out) = match waited {
        Ok(status) => (status, false),
        Err(_) => {
            // The tree, not just the root: a shell wrapper's child would outlive it.
            kill.kill_tree_force();
            let status = tokio::time::timeout(DRAIN_AFTER_KILL, child.wait())
                .await
                .ok()
                .and_then(Result::ok);
            (status.ok_or_else(|| io::Error::other("did not stop")), true)
        }
    };
    kill.mark_exited();
    kill.reap_leftovers();

    // The pipes close with the process (and with its job); an inherited one gets a bounded wait.
    let (stdout, out_overflow) = drain(out).await;
    let (stderr, err_overflow) = drain(err).await;
    cancelled.disarm();
    if let Some(writer) = writer {
        writer.abort();
    }
    let fail = |kind| CommandError {
        kind,
        stdout: decode_console_output(&stdout),
        stderr: decode_console_output(&stderr),
    };

    if timed_out {
        return Err(fail(CommandErrorKind::TimedOut));
    }
    if out_overflow || err_overflow {
        return Err(fail(CommandErrorKind::OutputTooLarge));
    }
    match status {
        Ok(status) if status.success() => Ok(RawCommandResult { stdout, stderr }),
        Ok(status) => Err(fail(CommandErrorKind::Exited(status.code()))),
        Err(error) => Err(fail(CommandErrorKind::Spawn(error))),
    }
}

/// Ends the whole tree of a run whose future was dropped before it finished, and stops the tasks
/// that read its pipes.
///
/// Dropping the future drops the `Child`, and `kill_on_drop` ends the root process only. The two
/// reader tasks are spawned, so they outlive the future, and each holds a [`KillHandle`]: the
/// Windows job, whose close kills what is in it, would live until both pipes reach end of file,
/// which a grandchild that inherited them never lets happen. So the tree is ended here, and the
/// readers with it.
struct EndOnDrop {
    kill: Option<KillHandle>,
    readers: [tokio::task::AbortHandle; 2],
}

impl EndOnDrop {
    /// The run finished: nothing is left to end.
    fn disarm(&mut self) {
        self.kill = None;
    }
}

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        if let Some(kill) = self.kill.take() {
            kill.kill_tree_force();
            for reader in &self.readers {
                reader.abort();
            }
        }
    }
}

/// Read a pipe to its end, keeping at most `max` bytes. Going over ends the tree (what Node does
/// on `ERR_CHILD_PROCESS_STDIO_MAXBUFFER`) and is reported.
async fn collect<R: tokio::io::AsyncRead + Unpin>(
    pipe: Option<R>,
    max: usize,
    kill: KillHandle,
) -> (Vec<u8>, bool) {
    let Some(mut pipe) = pipe else {
        return (Vec::new(), false);
    };
    let mut kept = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => return (kept, false),
            Ok(read) => {
                let room = max.saturating_sub(kept.len());
                kept.extend_from_slice(&chunk[..read.min(room)]);
                if read > room {
                    kill.kill_tree_force();
                    return (kept, true);
                }
            }
        }
    }
}

async fn drain(task: tokio::task::JoinHandle<(Vec<u8>, bool)>) -> (Vec<u8>, bool) {
    match tokio::time::timeout(DRAIN_AFTER_KILL, task).await {
        Ok(Ok(result)) => result,
        _ => (Vec::new(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn exposes_bin_args_and_options_as_constructed() {
        let command = Command::new("npm", words(&["view", "x"])).with_options(CommandOptions {
            timeout: Some(Duration::from_millis(1000)),
            ..CommandOptions::default()
        });
        assert_eq!(command.bin, "npm");
        assert_eq!(command.args, words(&["view", "x"]));
        assert_eq!(command.options.timeout, Some(Duration::from_millis(1000)));
    }

    // `env_remove` is how a caller keeps something of the app's own environment from a child
    // (the git builder strips `GIT_DIR` and the like): gone from what the child gets, and from
    // `which`'s view of it, whatever layers set it.
    #[test]
    fn a_variable_the_caller_asked_not_to_inherit_is_not_in_the_environment() {
        std::env::set_var("AI_BRIDGE_TEST_ENV_REMOVE_INHERITED", "from the app");
        let command = Command::new("tool", vec![]).with_options(CommandOptions {
            env: Some(Env::new().with("AI_BRIDGE_TEST_ENV_REMOVE_LAYERED", "from the caller")),
            env_remove: words(&[
                "AI_BRIDGE_TEST_ENV_REMOVE_INHERITED",
                "AI_BRIDGE_TEST_ENV_REMOVE_LAYERED",
            ]),
            ..CommandOptions::default()
        });
        let env = command.env();
        assert_eq!(env.get("AI_BRIDGE_TEST_ENV_REMOVE_INHERITED"), None);
        assert_eq!(env.get("AI_BRIDGE_TEST_ENV_REMOVE_LAYERED"), None);
        assert!(env.get("PATH").is_some(), "the rest is inherited");
        // Without the request the same variable is inherited.
        let plain = Command::new("tool", vec![]);
        assert_eq!(
            plain.env().get("AI_BRIDGE_TEST_ENV_REMOVE_INHERITED"),
            Some("from the app")
        );
    }

    #[test]
    fn windows_runs_through_cmd_exe_with_the_bin_as_an_argv_element() {
        let command = Command::new("npm", words(&["view", "x"]));
        let env = Env::new().with("ComSpec", "C:\\Windows\\System32\\cmd.exe");
        let plan = command.plan_exec(Platform::Windows, &env, None).unwrap();
        assert!(plan.program.to_lowercase().ends_with("cmd.exe"));
        assert_eq!(plan.args, words(&["/d", "/s", "/c", "npm", "view", "x"]));
        assert!(!plan.verbatim_last_arg);
    }

    #[test]
    fn windows_treats_a_login_shell_request_as_direct() {
        let command = Command::new("ccb", words(&["x"])).with_options(CommandOptions {
            shell: ShellKind::LoginInteractive,
            ..CommandOptions::default()
        });
        let plan = command
            .plan_exec(Platform::Windows, &Env::new(), None)
            .unwrap();
        assert_eq!(plan.args, words(&["/d", "/s", "/c", "ccb", "x"]));
    }

    #[test]
    fn unix_direct_runs_the_binary_directly() {
        let command = Command::new("ccb", words(&["oauth", "usage"]));
        let plan = command
            .plan_exec(Platform::Unix, &Env::new(), None)
            .unwrap();
        assert_eq!(plan.program, "ccb");
        assert_eq!(plan.args, words(&["oauth", "usage"]));
    }

    #[test]
    fn unix_login_interactive_wraps_the_command_in_the_users_shell() {
        let command = Command::new("ccb", words(&["oauth", "usage", "--json"])).with_options(
            CommandOptions {
                shell: ShellKind::LoginInteractive,
                ..CommandOptions::default()
            },
        );
        let plan = command
            .plan_exec(Platform::Unix, &Env::new(), Some("/bin/zsh"))
            .unwrap();
        assert_eq!(plan.program, "/bin/zsh");
        assert_eq!(plan.args[..3], ["-l", "-i", "-c"]);
        assert_eq!(plan.args[3], "ccb oauth usage --json");
    }

    #[test]
    fn unix_login_interactive_falls_back_to_bin_sh_when_the_shell_is_fish() {
        let command = Command::new("ccb", words(&["x"])).with_options(CommandOptions {
            shell: ShellKind::LoginInteractive,
            ..CommandOptions::default()
        });
        let plan = command
            .plan_exec(Platform::Unix, &Env::new(), Some("/usr/bin/fish"))
            .unwrap();
        assert_eq!(plan.program, "/bin/sh");
        let plan = command
            .plan_exec(Platform::Unix, &Env::new(), None)
            .unwrap();
        assert_eq!(plan.program, "/bin/sh");
    }

    #[test]
    fn which_returns_none_when_the_binary_is_not_found() {
        assert_eq!(
            Command::new("definitely-not-a-real-binary-xyz-4711", vec![]).which(),
            None
        );
    }

    #[test]
    fn a_refused_argument_is_reported_before_anything_runs() {
        let command = Command::new("npm.cmd", words(&["view", "%PKG%"]));
        let env = Env::new();
        assert!(command.plan_exec(Platform::Windows, &env, None).is_err());
    }

    #[cfg(windows)]
    fn touch(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    // The lookup `where` does, minus the current directory.
    #[cfg(windows)]
    #[test]
    fn a_bare_name_on_windows_becomes_the_file_path_resolves_it_to() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        touch(&bin.join("exetool.exe"));
        touch(&bin.join("batchtool.cmd"));
        touch(&bin.join("scripttool.vbs"));
        let env = Env::new()
            .with("PATH", bin.display().to_string())
            .with("PATHEXT", ".EXE;.CMD;.VBS");
        let resolved = |name: &str| resolve_bare_command(name, &env, Platform::Windows);

        assert_eq!(
            resolved("exetool"),
            bin.join("exetool.exe").to_string_lossy()
        );
        assert_eq!(
            resolved("batchtool"),
            bin.join("batchtool.cmd").to_string_lossy()
        );
        // Neither an executable nor a batch file: left for the guarded legacy route.
        assert_eq!(resolved("scripttool"), "scripttool");
        // Not on the PATH: the name as it was, never a file next to the caller.
        assert_eq!(resolved("nowhere"), "nowhere");
    }

    #[cfg(windows)]
    #[test]
    fn the_working_directory_is_not_where_a_bare_name_is_looked_for() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        touch(&project.join("git.cmd"));
        touch(&project.join("git.bat"));
        let bin = dir.path().join("bin");
        touch(&bin.join("git.exe"));
        // The project is not on the PATH, so only the real git can be the answer.
        let env = Env::new().with("PATH", bin.display().to_string());
        assert_eq!(
            resolve_bare_command("git", &env, Platform::Windows),
            bin.join("git.exe").to_string_lossy()
        );
        // And with no git on the PATH at all, the planted ones are not found either.
        let empty = Env::new().with("PATH", dir.path().join("empty").display().to_string());
        assert_eq!(
            resolve_bare_command("git", &empty, Platform::Windows),
            "git"
        );
    }

    #[test]
    fn names_that_are_paths_and_other_platforms_are_left_alone() {
        let env = Env::new().with("PATH", "/bin");
        for bin in ["C:\\tools\\git.exe", "./git", "..\\git.cmd", "/usr/bin/git"] {
            assert_eq!(resolve_bare_command(bin, &env, Platform::Windows), bin);
        }
        assert_eq!(resolve_bare_command("git", &env, Platform::Unix), "git");
    }

    #[test]
    fn errors_name_what_happened() {
        assert_eq!(CommandErrorKind::TimedOut.to_string(), "Command timed out.");
        assert_eq!(
            CommandErrorKind::Exited(Some(3)).to_string(),
            "Command failed with exit code 3"
        );
        assert_eq!(CommandErrorKind::Exited(None).to_string(), "Command failed");
    }

    #[tokio::test]
    async fn a_program_that_cannot_start_is_a_spawn_error() {
        let result = run_plan(
            &LaunchPlan {
                program: "definitely-not-a-real-binary-xyz-4711".into(),
                args: vec![],
                verbatim_last_arg: false,
            },
            &Env::from_process(),
            None,
            Duration::from_secs(5),
            1024,
        )
        .await;
        let error = result.unwrap_err();
        assert!(matches!(error.kind, CommandErrorKind::Spawn(_)), "{error}");
    }
}
