use super::{bounded, output_file, paths, string, ToolContext, MODEL_OUTPUT};
#[cfg(windows)]
use crate::cli::appcontainer::{Sandbox, SandboxedChild};
use crate::cli::env::Env;
use crate::cli::process_tree::KillHandle;
#[cfg(not(windows))]
use crate::cli::spawn::start;
use crate::cli::spawn::LaunchPlan;
use crate::native::processes::{self, Process};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

const MAX_DISK_OUTPUT: u64 = 64 * 1024 * 1024;
const MAX_TIMEOUT_MS: u64 = 30 * 60 * 1000;

/// PowerShell's module-analysis cache file. A sandboxed command points it at `NUL`: inside the
/// AppContainer the local-app-data folder does not resolve, so PowerShell would write the cache
/// into the working directory as `Microsoft/Windows/PowerShell/ModuleAnalysisCache`.
#[cfg(windows)]
const POWERSHELL_ANALYSIS_CACHE: &str = "PSModuleAnalysisCachePath";

pub(super) struct PreparedCommand {
    shell: PathBuf,
    shell_name: String,
    command: String,
    cwd: PathBuf,
    timeout_ms: u64,
    env: Env,
    environment_names: Vec<String>,
    environment_sha256: String,
    /// The enforced scope this approval covers, as the user and the model see it.
    sandbox: Value,
    /// Whether the user allowed network for this exact run. Always false elsewhere; it is set only
    /// after an explicit approval and is part of the grant identity through `sandbox.network`.
    #[cfg_attr(not(windows), allow(dead_code))]
    network: bool,
    /// The canonical roots and read/execute roots from that scope. Captured once, before approval;
    /// execution may only revalidate them and never adds a directory the user did not see.
    #[cfg_attr(not(windows), allow(dead_code))]
    sandbox_read_write: Vec<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    sandbox_read_execute: Vec<PathBuf>,
}

impl PreparedCommand {
    pub(super) fn summary(&self) -> Value {
        json!({
            "tool": "run_command",
            "shell": self.shell,
            "command": self.command,
            "cwd": self.cwd,
            "timeoutMs": self.timeout_ms,
            "environment": self.environment_names,
            "environmentSha256": self.environment_sha256,
            "sandbox": self.sandbox,
            // What the approval card proposes as "always allow commands starting with …"; `None`
            // means this command is not one simple command and no rule is offered.
            "rulePrefix": crate::native::policy::proposed_prefix(&self.command)
        })
    }

    /// Apply the one authority the card can add, after the user's explicit choice. Unsupported on
    /// platforms without a sandbox, where network was never isolated in the first place.
    #[cfg(windows)]
    pub(super) fn allow_network(&mut self) {
        self.network = true;
        crate::native::sandbox::allow_network(&mut self.sandbox);
    }

    #[cfg(not(windows))]
    pub(super) fn allow_network(&mut self) {
        // No sandbox exists here, so network was never isolated and the grant changes nothing.
    }
}

/// Whether the final shell command line has a conservative chance to fit.
///
/// `CreateProcessW` refuses a line above 32767 UTF-16 units. A byte count is an upper bound for
/// UTF-16 units in UTF-8, and CRT quoting can roughly double an argument, so this rejects the
/// clearly oversized scripts with a real error instead of letting Windows refuse or truncate a
/// partially built line. It is a pre-check, not a guarantee; the primitive's launch path must
/// still validate the assembled line.
#[cfg(windows)]
fn command_line_fits(program: &Path, command: &str) -> bool {
    const LIMIT: usize = 32_767;
    const SWITCHES_AND_QUOTES: usize = 1_024;
    program
        .to_string_lossy()
        .len()
        .saturating_add(SWITCHES_AND_QUOTES)
        .saturating_add(command.len().saturating_mul(2))
        <= LIMIT
}

pub(crate) fn trusted_shell(name: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let candidate = {
        // Fixed system locations, never cwd, PATH, ComSpec or a repository-provided binary.
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("SystemRoot is not configured")?;
        match name {
            "powershell" => system.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            "cmd" => system.join("System32/cmd.exe"),
            _ => return Err("shell must be powershell or cmd on Windows".into()),
        }
    };
    #[cfg(not(windows))]
    let candidate = match name {
        "sh" => PathBuf::from("/bin/sh"),
        "bash" => PathBuf::from("/bin/bash"),
        _ => return Err("shell must be sh or bash on Unix".into()),
    };
    let canonical = std::fs::canonicalize(&candidate)
        .map_err(|e| format!("Trusted shell is unavailable: {e}"))?;
    if !canonical.is_file()
        || roots
            .iter()
            .any(|root| canonical.starts_with(root) || candidate.starts_with(root))
    {
        return Err("Shell must be a globally installed executable outside workspace roots".into());
    }
    Ok(canonical)
}

/// The path list of a sandbox policy field, as prepared from our own canonical roots.
fn sandbox_paths(value: &Value) -> Vec<PathBuf> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The ordinary executable path for `CreateProcess`.
///
/// [`trusted_shell`] returns the canonical `\\?\` form. Keeping that form for the approval identity
/// is correct, but CLR/PowerShell configuration discovery rejects it as an image path (as `cmd.exe`
/// rejected a verbatim working directory). Normalize only this already trusted, canonical launch
/// path; a form without a DOS equivalent is refused, never guessed.
fn launch_program(shell: &Path) -> Result<String, String> {
    let text = shell.to_string_lossy();
    let Some(local) = text.strip_prefix(r"\\?\") else {
        return Ok(text.into_owned());
    };
    if local.starts_with("UNC\\") {
        return Err("Trusted shell has no shell-compatible path".into());
    }
    let mut chars = local.chars();
    if matches!((chars.next(), chars.next()), (Some(letter), Some(':')) if letter.is_ascii_alphabetic())
    {
        return Ok(local.to_owned());
    }
    Err("Trusted shell has no shell-compatible path".into())
}

/// The PowerShell `-Command` text for one approved command.
///
/// The private drive gives the shell its approved cwd even on a volume whose root lacks the
/// volume capability ACE. The bootstrap is its own `try/catch`: a failure exits before the user's
/// script, never after. The user's text is parsed as a separate `ScriptBlock` (so a leading
/// `param()` or `using` stays first) and only single quotes are doubled for safe embedding; the
/// exact proposal recorded for approval is never changed.
///
/// PowerShell itself exits 0 whatever a native command returned, so `node test.js` failing would
/// read as success here and in every hook. The last line of the scriptblock reports the native
/// exit code, or 1 for a failed statement, without touching the user's own `exit`.
///
/// The basic modules are imported by name first. One module folder an AppContainer cannot read
/// (seen on a Windows Server image) is enough for PowerShell to find no command by its name, not
/// even `New-PSDrive`, while importing a module by name still works. A module that cannot be
/// imported is left to fail on use.
pub(crate) fn powershell_command(cwd: &Path, user_script: &str) -> String {
    let root = cwd.to_string_lossy().replace('\'', "''");
    let script = format!(
        "{user_script}\nif (-not $?) {{ if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }} else {{ exit 1 }} }}"
    )
    .replace('\'', "''");
    format!(
        "try {{ Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility, Microsoft.PowerShell.Security -ErrorAction SilentlyContinue; New-PSDrive -Name AIBridgeApprovedWorkspace -PSProvider FileSystem -Root '{root}' -ErrorAction Stop | Out-Null; Set-Location AIBridgeApprovedWorkspace:\\ -ErrorAction Stop }} catch {{ [Console]::Error.WriteLine('AI Bridge: the approved workspace could not be opened: ' + $_.Exception.Message); exit 125 }}; & ([ScriptBlock]::Create('{script}'))"
    )
}

/// The shell text to start: the PowerShell bootstrap or the unchanged script for other shells.
fn shell_script(shell_name: &str, cwd: &Path, user_script: &str) -> String {
    if shell_name == "powershell" {
        powershell_command(cwd, user_script)
    } else {
        user_script.to_owned()
    }
}

pub(super) fn prepare(
    context: &ToolContext,
    roots: &[PathBuf],
    args: &Value,
) -> Result<PreparedCommand, String> {
    let command = string(args, "command")?;
    if command.is_empty() || command.len() > 64 * 1024 || command.contains('\0') {
        return Err("command must contain 1Ã¢â‚¬â€œ65536 bytes and no NUL".into());
    }
    let shell_name = match args.get("shell") {
        None => {
            if cfg!(windows) {
                "powershell"
            } else {
                "sh"
            }
        }
        Some(v) => v.as_str().ok_or("shell must be a string")?,
    };
    let shell = trusted_shell(shell_name, roots)?;
    let cwd = paths::resolve(
        roots,
        match args.get("cwd") {
            None => ".",
            Some(v) => v.as_str().ok_or("cwd must be a string")?,
        },
        false,
    )?;
    if !cwd.is_dir() {
        return Err("cwd must be an existing workspace directory".into());
    }
    paths::record_touched(context, roots, &cwd);
    // `CreateProcessW` caps the final assembled line at 32767 UTF-16 units. The CRT quoting of an
    // argument can about double its length, so this is a conservative pre-check with headroom for
    // the shell switches and the program path; the bootstrap text (including the private drive) is
    // part of it. It does not promise every accepted script can start; the final assembled line
    // must still fit before `CreateProcess`.
    #[cfg(windows)]
    {
        let text = shell_script(shell_name, &cwd, command);
        if !command_line_fits(&shell, &text) {
            return Err("command is too long for the Windows process command line: worst-case quoting could exceed the 32767 UTF-16 unit limit. Split the script.".into());
        }
    }
    let timeout_ms = match args.get("timeout_ms") {
        None => 120000,
        Some(v) => v
            .as_u64()
            .filter(|v| (1..=MAX_TIMEOUT_MS).contains(v))
            .ok_or("timeout_ms must be between 1 and 1800000")?,
    };
    // The environment is captured from this process and the user's global selection only.
    // Project files (including an env.json) are never read for it, and the provider credential
    // variable is always excluded.
    let env = command_env(context.credential_env.as_deref(), &context.command_env);
    // The preview names the variables the child actually receives: the selected names matched the
    // same case-insensitive way `command_env_from` matches them, spelled as captured. Only names
    // reach the preview, never their values.
    let environment_names = env
        .iter()
        .filter(|(key, _)| {
            context
                .command_env
                .iter()
                .any(|name| name.eq_ignore_ascii_case(key))
        })
        .map(|(key, _)| key.to_owned())
        .collect();
    // The digest is taken before the app-owned switch below, so an unchanged command keeps its
    // exact grant and prefix-rule identity; the switch is constant and carries no authority.
    let environment_sha256 = env_digest(&env);
    // A sandboxed PowerShell keeps a module-analysis cache a while after it starts. Inside the
    // AppContainer its local-app-data folder does not resolve, so the cache lands in the working
    // directory as `Microsoft/Windows/PowerShell/ModuleAnalysisCache`. `NUL` is PowerShell's
    // documented way to turn that file cache off. This is the agent's command environment only:
    // the terminal panel's own shells are built elsewhere and never get it. A value the user
    // selected is kept.
    #[cfg(windows)]
    let env = with_powershell_cache(env);
    // Only the host-selected home can name a toolchain. `None` means no toolchain grants at all:
    // there is deliberately no `dirs::home_dir` fallback, so a missing host value can never reach
    // the real user's `.cargo`/`.rustup`.
    let sandbox = crate::native::sandbox::preview(roots, context.toolchain_home.as_deref());
    let sandbox_read_write = sandbox_paths(&sandbox["readWrite"]);
    let sandbox_read_execute = sandbox_paths(&sandbox["readExecute"]);
    Ok(PreparedCommand {
        shell,
        shell_name: shell_name.into(),
        command: command.into(),
        cwd,
        timeout_ms,
        env,
        environment_names,
        environment_sha256,
        sandbox,
        sandbox_read_write,
        sandbox_read_execute,
        network: false,
    })
}

/// The selected names are the user's authority; the provider credential name never passes.
pub(crate) fn command_env_from(
    credential_env: Option<&str>,
    selected: &[String],
    source: impl IntoIterator<Item = (String, String)>,
) -> Env {
    const ALLOWED: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "HOME",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TERM",
        "TZ",
        "OS",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "USERNAME",
        "USER",
        "XDG_RUNTIME_DIR",
    ];
    source
        .into_iter()
        .filter(|(key, _)| {
            let upper = key.to_ascii_uppercase();
            let selected = selected.iter().any(|name| name.eq_ignore_ascii_case(key));
            (ALLOWED.contains(&upper.as_str()) || selected)
                && !credential_env.is_some_and(|secret| secret.eq_ignore_ascii_case(key))
        })
        .collect()
}

fn command_env(credential_env: Option<&str>, selected: &[String]) -> Env {
    command_env_from(
        credential_env,
        selected,
        std::env::vars_os().map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        }),
    )
}

/// Turn PowerShell's module-analysis cache file off for a sandboxed command. A value the user
/// selected is kept; `NUL` is PowerShell's documented way to disable the file.
#[cfg(windows)]
fn with_powershell_cache(mut env: Env) -> Env {
    if !env.contains(POWERSHELL_ANALYSIS_CACHE) {
        env.set(POWERSHELL_ANALYSIS_CACHE, "NUL");
    }
    env
}

fn env_digest(env: &Env) -> String {
    let mut items = env
        .iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect::<Vec<_>>();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (name, value) in items {
        hasher.update(name.as_bytes());
        hasher.update([0]);
        hasher.update(value.as_bytes());
        hasher.update([0]);
    }
    format!("{:x}", hasher.finalize())
}

struct KillOnDrop(KillHandle);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        self.0.kill_tree_force();
    }
}

struct Captured {
    preview: Vec<u8>,
    bytes: u64,
}

/// The two bounded local captures a started command owns.
struct CaptureTargets {
    out_file: std::fs::File,
    stdout_path: PathBuf,
    err_file: std::fs::File,
    stderr_path: PathBuf,
}

async fn capture(
    pipe: &mut (dyn AsyncRead + Unpin + Send),
    file: std::fs::File,
    total: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    inject_failure: bool,
) -> Result<Captured, String> {
    let mut file = tokio::fs::File::from_std(file);
    let mut preview = Vec::new();
    let mut bytes = 0;
    let mut buffer = [0_u8; 8192];
    loop {
        let count = pipe.read(&mut buffer).await.map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        if inject_failure {
            return Err("Injected post-dispatch command capture failure".into());
        }
        let previous = total.fetch_add(count as u64, Ordering::SeqCst);
        let count_to_write = (MAX_DISK_OUTPUT.saturating_sub(previous) as usize).min(count);
        file.write_all(&buffer[..count_to_write])
            .await
            .map_err(|e| e.to_string())?;
        bytes += count_to_write as u64;
        let preview_count = (MODEL_OUTPUT / 2)
            .saturating_sub(preview.len())
            .min(count_to_write);
        preview.extend_from_slice(&buffer[..preview_count]);
        if count_to_write != count {
            overflow.store(true, Ordering::SeqCst);
            break;
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(Captured { preview, bytes })
}

async fn finish_captures(
    mut stdout: tokio::task::JoinHandle<Result<Captured, String>>,
    mut stderr: tokio::task::JoinHandle<Result<Captured, String>>,
    timeout: Duration,
    stdout_path: &std::path::Path,
    stderr_path: &std::path::Path,
) -> Result<(Captured, Captured), String> {
    let (mut out, mut err) = (None, None);
    let completed=tokio::time::timeout(timeout,async{
        while out.is_none()||err.is_none(){tokio::select!{value=&mut stdout,if out.is_none()=>out=Some(value.map_err(|e|e.to_string()).and_then(|v|v)),value=&mut stderr,if err.is_none()=>err=Some(value.map_err(|e|e.to_string()).and_then(|v|v))}}
    }).await;
    if completed.is_err() {
        if out.is_none() {
            stdout.abort();
            let _ = stdout.await;
        }
        if err.is_none() {
            stderr.abort();
            let _ = stderr.await;
        }
        return Err(format!(
            "COMMAND_UNCERTAIN: Output pipes did not close; partial local output: {}, {}",
            stdout_path.display(),
            stderr_path.display()
        ));
    }
    Ok((
        out.unwrap()
            .map_err(|e| format!("COMMAND_UNCERTAIN: command capture failed after spawn: {e}"))?,
        err.unwrap()
            .map_err(|e| format!("COMMAND_UNCERTAIN: command capture failed after spawn: {e}"))?,
    ))
}

struct CaptureWatch {
    failed: Arc<AtomicBool>,
    finished: bool,
}
impl Drop for CaptureWatch {
    fn drop(&mut self) {
        if !self.finished {
            self.failed.store(true, Ordering::SeqCst);
        }
    }
}
async fn watched_capture(
    pipe: &mut (dyn AsyncRead + Unpin + Send),
    file: std::fs::File,
    total: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    inject: bool,
) -> Result<Captured, String> {
    let mut watch = CaptureWatch {
        failed: failed.clone(),
        finished: false,
    };
    let result = capture(pipe, file, total, overflow, inject).await;
    if result.is_err() {
        failed.store(true, Ordering::SeqCst);
    }
    watch.finished = true;
    result
}

/// Whether the started command has ended. The one lifecycle difference between the Windows
/// AppContainer child and the direct child used elsewhere.
enum Exit {
    Running,
    Ended(Option<i32>),
}

/// The small platform adapter the command lifecycle needs: ask about the exit, take the two pipes
/// and end the tree. Everything else (limits, capture, receipts) is shared.
trait CommandChild {
    fn poll_exit(&mut self) -> Result<Exit, String>;
    fn take_stdout(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>>;
    fn take_stderr(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>>;
    #[cfg(unix)]
    fn pid(&self) -> u32;
    #[cfg(unix)]
    fn mark_exited(&self);
}

#[cfg(windows)]
struct WindowsChild(SandboxedChild);

#[cfg(windows)]
impl Drop for WindowsChild {
    fn drop(&mut self) {
        // Fast, identity-based kill only. Waiting for the job to empty and removing the ACLs is
        // bounded work the caller or the sandbox guard does explicitly; Drop must stay quick.
        self.0.kill.kill_tree_force();
    }
}

#[cfg(windows)]
impl CommandChild for WindowsChild {
    fn poll_exit(&mut self) -> Result<Exit, String> {
        match self.0.try_exit_code().map_err(|e| e.to_string())? {
            Some(code) => Ok(Exit::Ended(Some(code as i32))),
            None => Ok(Exit::Running),
        }
    }
    fn take_stdout(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
        self.0.take_stdout().map(|file| {
            Box::new(tokio::fs::File::from_std(file)) as Box<dyn AsyncRead + Unpin + Send>
        })
    }
    fn take_stderr(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
        self.0.take_stderr().map(|file| {
            Box::new(tokio::fs::File::from_std(file)) as Box<dyn AsyncRead + Unpin + Send>
        })
    }
}

#[cfg(not(windows))]
struct DirectChild {
    child: tokio::process::Child,
    kill: KillHandle,
}

#[cfg(not(windows))]
impl CommandChild for DirectChild {
    fn poll_exit(&mut self) -> Result<Exit, String> {
        match self.child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => Ok(Exit::Ended(status.code())),
            None => Ok(Exit::Running),
        }
    }
    fn take_stdout(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
        self.child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn AsyncRead + Unpin + Send>)
    }
    fn take_stderr(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
        self.child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn AsyncRead + Unpin + Send>)
    }
    #[cfg(unix)]
    fn pid(&self) -> u32 {
        self.kill.pid()
    }
    #[cfg(unix)]
    fn mark_exited(&self) {
        self.kill.mark_exited();
    }
}

/// Run a started command to its bounded end and return the recorded result. Any cleanup problem
/// that is not a command outcome is appended to `cleanup` instead of changing the exit result.
async fn run_child(
    mut child: impl CommandChild,
    kill: KillOnDrop,
    context: &ToolContext,
    timeout_ms: u64,
    captures: CaptureTargets,
    inject_failure: bool,
    cleanup: &mut Vec<String>,
) -> Result<Value, String> {
    // The direct path has no job accounting to report; only the Windows path pushes here.
    #[cfg(not(windows))]
    let _ = &cleanup;
    let CaptureTargets {
        out_file,
        stdout_path,
        err_file,
        stderr_path,
    } = captures;
    let total = Arc::new(AtomicU64::new(0));
    let overflow = Arc::new(AtomicBool::new(false));
    let capture_failed = Arc::new(AtomicBool::new(false));
    let stdout = child.take_stdout();
    let stderr = child.take_stderr();
    let (Some(out), Some(err)) = (stdout, stderr) else {
        kill.0.kill_tree_force();
        #[cfg(windows)]
        {
            // Release the root handle before asking the job, then let the job account for the tree.
            drop(child);
            wait_job_empty(&kill.0, cleanup).await;
        }
        #[cfg(not(windows))]
        {
            if poll_ended(&mut child, Duration::from_secs(2))
                .await
                .is_some()
            {
                child.mark_exited();
            }
            kill.0.reap_leftovers();
        }
        return Err("COMMAND_UNCERTAIN: command output pipes unavailable after spawn".into());
    };
    let stdout = tokio::spawn({
        let (total, overflow, capture_failed) =
            (total.clone(), overflow.clone(), capture_failed.clone());
        async move {
            let mut pipe = out;
            watched_capture(
                &mut *pipe,
                out_file,
                total,
                overflow,
                capture_failed,
                inject_failure,
            )
            .await
        }
    });
    let stderr = tokio::spawn({
        let (total, overflow, capture_failed) =
            (total.clone(), overflow.clone(), capture_failed.clone());
        async move {
            let mut pipe = err;
            watched_capture(&mut *pipe, err_file, total, overflow, capture_failed, false).await
        }
    });
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut reason = None;
    let mut poll_error: Option<String> = None;
    let code = loop {
        match child.poll_exit() {
            Ok(Exit::Ended(code)) => break Some(code),
            Ok(Exit::Running) => {
                reason = if context.cancelled.load(Ordering::SeqCst) {
                    Some("cancelled")
                } else if tokio::time::Instant::now() >= deadline {
                    Some("timed_out")
                } else if overflow.load(Ordering::SeqCst) {
                    Some("output_limit")
                } else if capture_failed.load(Ordering::SeqCst) {
                    Some("capture_failed")
                } else {
                    None
                };
                if reason.is_some() {
                    kill.0.kill_tree_force();
                    break poll_ended(&mut child, Duration::from_secs(2)).await;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(error) => {
                poll_error = Some(error);
                kill.0.kill_tree_force();
                break poll_ended(&mut child, Duration::from_secs(2)).await;
            }
        }
    };
    // Kill background workers even after the shell exits; a tool command cannot leave an
    // untracked daemon or an inherited output pipe running beyond the tool's lifetime.
    #[cfg(unix)]
    {
        if code.is_some() {
            // The leader was reaped, so its pid could already name another process. Address only
            // its process group here: KillHandle/posix must never fall back to a raw pid after a
            // reap, or a recycled pid could be signalled.
            let pid = child.pid();
            if pid > 1 && pid <= i32::MAX as u32 {
                // SAFETY: a validated negative process-group id, never pid 0 or -1.
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                }
            }
        }
        kill.0.reap_leftovers();
        if code.is_some() {
            child.mark_exited();
        }
        drop(child);
    }
    #[cfg(windows)]
    {
        // The job identity, not the pid, is safe to terminate even after the root exited.
        kill.0.kill_tree_force();
        // The root's exit code is already known. Release its handle before asking the job:
        // `ActiveProcesses` is job accounting, and the primitive's own child handle may otherwise
        // keep a terminated process in the count. The wait is an async poll, not a blocked worker.
        drop(child);
        wait_job_empty(&kill.0, cleanup).await;
    }
    let (stdout, stderr) = finish_captures(
        stdout,
        stderr,
        Duration::from_secs(2),
        &stdout_path,
        &stderr_path,
    )
    .await?;
    if let Some(error) = poll_error {
        return Err(format!(
            "COMMAND_UNCERTAIN: command wait failed after spawn: {error}"
        ));
    }
    let Some(code) = code else {
        return Err(format!(
            "COMMAND_UNCERTAIN: the stopped command did not end; partial local output: {}, {}",
            stdout_path.display(),
            stderr_path.display()
        ));
    };
    let out = String::from_utf8_lossy(&stdout.preview);
    let err = String::from_utf8_lossy(&stderr.preview);
    Ok(
        json!({"exitCode":code,"success":code == Some(0) && reason.is_none() && !overflow.load(Ordering::SeqCst),"termination":reason,"stdout":bounded(&out,MODEL_OUTPUT/2),"stderr":bounded(&err,MODEL_OUTPUT/2),"stdoutPath":stdout_path,"stderrPath":stderr_path,"stdoutBytes":stdout.bytes,"stderrBytes":stderr.bytes,"truncated":stdout.bytes>stdout.preview.len() as u64 || stderr.bytes>stderr.preview.len() as u64,"outputLimitReached":overflow.load(Ordering::SeqCst)}),
    )
}

/// Wait, without blocking a worker, for a stopped command to be reaped.
async fn poll_ended(child: &mut impl CommandChild, limit: Duration) -> Option<Option<i32>> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        match child.poll_exit() {
            Ok(Exit::Ended(code)) => return Some(code),
            _ if tokio::time::Instant::now() >= deadline => return None,
            _ => tokio::time::sleep(Duration::from_millis(25)).await,
        }
    }
}

/// Poll the job's own accounting until it reports no active process, so cleanup never claims
/// success from the root exit alone. The query is a fast syscall and the wait is an async sleep,
/// so no Tokio worker is blocked.
#[cfg(windows)]
async fn wait_job_empty(kill: &KillHandle, cleanup: &mut Vec<String>) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        match kill.is_empty() {
            Ok(true) => {
                kill.mark_exited();
                return;
            }
            Ok(false) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Ok(false) => {
                cleanup.push(
                    "the command's job still reported active processes 2 s after termination"
                        .into(),
                );
                return;
            }
            Err(error) => {
                cleanup.push(format!(
                    "the command's job state could not be queried: {error}"
                ));
                return;
            }
        }
    }
}

/// The canonical form the sandbox records, revalidated against the path the user approved.
///
/// The preview carries the shell-compatible path; the access-control APIs need the verbatim one.
/// Both sides are produced by the same canonicalize + [`crate::native::sandbox::plain_canonical`]
/// normalization and are compared exactly. A case-only change is refused too: NTFS directories can
/// be configured case-sensitive, so `Foo` and `foo` may be different objects. Failing closed is
/// preferred over granting the wrong directory.
///
/// Scope: this is path authority, not object authority. A different real directory placed at the
/// exact same spelling between approval and launch is not distinguishable here; the primitive's
/// owned records are the place for an object-identity bind. Nothing here claims that replacement is
/// detected.
#[cfg(windows)]
fn grant_root(approved: &Path) -> Result<PathBuf, String> {
    let canonical = std::fs::canonicalize(approved).map_err(|error| {
        format!(
            "{} changed after approval: {error}; the command was not started",
            approved.display()
        )
    })?;
    let comparable = crate::native::sandbox::plain_canonical(canonical.clone());
    if !same_canonical_path(approved, &comparable) {
        return Err(format!(
            "{} no longer resolves to its approved canonical path (now {}); the command was not started",
            approved.display(),
            comparable.display()
        ));
    }
    Ok(canonical)
}

/// Exact comparison of the canonical spelling captured for the approval and the one observed at
/// launch. Deliberately not a case-folded comparison: a directory configured case-sensitive can
/// hold a differently-cased sibling, which must fail closed rather than inherit this grant.
#[cfg(windows)]
fn same_canonical_path(captured: &Path, current: &Path) -> bool {
    captured == current
}

/// Create the AppContainer and grant exactly the approved scope. Runs on a blocking thread: the
/// recursive access-control work must never hold a Tokio worker, and cancellation interrupts it.
/// Every failure after the sandbox exists is closed here and its cleanup messages are appended, so
/// a partial grant is never reported as a clean cancellation.
#[cfg(windows)]
async fn prepare_sandbox(
    context: &ToolContext,
    command: &PreparedCommand,
) -> Result<Sandbox, String> {
    // Test-only injection point, the same shape as `.fail-command-capture`: proves that a setup
    // failure after approval never starts the command.
    if cfg!(test) && context.output_dir.join(".fail-sandbox-prepare").is_file() {
        return Err(
            "Injected Windows sandbox preparation failure; the command was not started".into(),
        );
    }
    let cancelled = Arc::clone(&context.cancelled);
    // If the awaiting future is dropped, this sets the same flag the blocking walk polls, so the
    // already-running blocking task stops at its next entry instead of granting a wider tree.
    let mut abort = AbortOnDrop::new(Arc::clone(&context.cancelled));
    let read_write = command.sandbox_read_write.clone();
    let read_execute = command.sandbox_read_execute.clone();
    let network = command.network;
    let prepared = tokio::task::spawn_blocking(move || {
        let read_write = read_write
            .iter()
            .map(|root| grant_root(root))
            .collect::<Result<Vec<_>, _>>()?;
        let read_execute = read_execute
            .iter()
            .map(|root| grant_root(root))
            .collect::<Result<Vec<_>, _>>()?;
        let mut sandbox = Sandbox::new_with_network(network)
            .map_err(|error| format!("The Windows sandbox could not be created: {error}"))?;
        // Read/execute is granted first: a later read/write grant on an overlapping workspace root
        // widens access. The reverse order would rewrite the same inherited ACEs as read-only and
        // silently downgrade the approved workspace. Nothing outside the approved read/write roots
        // ever receives write access.
        let mut failure = None;
        for root in &read_execute {
            if let Err(error) = sandbox.grant_read_execute(root, &cancelled) {
                failure = Some(error);
                break;
            }
        }
        if failure.is_none() {
            for root in &read_write {
                if let Err(error) = sandbox.grant_read_write(root, &cancelled) {
                    failure = Some(error);
                    break;
                }
            }
        }
        match failure {
            None => Ok(sandbox),
            Some(error) => {
                // Dropping the sandbox would run the same close, but silently. Report it instead.
                let cleanup = sandbox.close();
                Err(with_cleanup(error, cleanup))
            }
        }
    })
    .await;
    abort.disarm();
    prepared.map_err(|error| format!("The Windows sandbox preparation task failed: {error}"))?
}

/// Set a flag when the guarded future is dropped, unless the operation finished normally.
#[cfg(windows)]
struct AbortOnDrop {
    flag: Arc<AtomicBool>,
    armed: bool,
}

#[cfg(windows)]
impl AbortOnDrop {
    fn new(flag: Arc<AtomicBool>) -> AbortOnDrop {
        AbortOnDrop { flag, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(windows)]
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Owns the sandbox until the normal path has closed it. If the command future is abandoned
/// (engine shutdown rather than the cancellation flag), Drop ends the job and finishes the ACL and
/// profile cleanup on a short-lived thread, so a runtime worker is not blocked by recursive ACL
/// work. Failures there can only be logged; the normal path reports them in the result.
#[cfg(windows)]
struct SandboxGuard {
    sandbox: Option<Sandbox>,
    kill: KillHandle,
}

#[cfg(windows)]
impl SandboxGuard {
    fn new(sandbox: Sandbox, kill: KillHandle) -> SandboxGuard {
        SandboxGuard {
            sandbox: Some(sandbox),
            kill,
        }
    }

    fn take(&mut self) -> Option<Sandbox> {
        self.sandbox.take()
    }
}

#[cfg(windows)]
impl Drop for SandboxGuard {
    fn drop(&mut self) {
        let Some(sandbox) = self.sandbox.take() else {
            return;
        };
        // End the job immediately: the handoff must not leave processes running while the cleanup
        // thread is created. The thread only waits for the job to empty and removes the ACLs.
        self.kill.kill_tree_force();
        let kill = self.kill.clone();
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(sandbox)));
        let thread_slot = std::sync::Arc::clone(&slot);
        let spawned = std::thread::Builder::new()
            .name("ai-bridge-sandbox-cleanup".into())
            .spawn(move || {
                let Some(mut sandbox) = thread_slot
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take()
                else {
                    return;
                };
                finish_abandoned_cleanup(&kill, &mut sandbox);
            });
        if let Err(error) = spawned {
            tracing::warn!(
                %error,
                "abandoned command: cleanup thread could not start; finishing on this thread"
            );
            if let Some(mut sandbox) = slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                finish_abandoned_cleanup(&self.kill, &mut sandbox);
            }
        }
    }
}

/// Bounded job wait, then ACL/profile cleanup, for the abandoned-command path. Failures can only
/// be logged: the turn that owned the command is gone.
#[cfg(windows)]
fn finish_abandoned_cleanup(kill: &KillHandle, sandbox: &mut Sandbox) {
    match kill.kill_tree_and_wait(Duration::from_secs(2)) {
        Ok(true) => {}
        Ok(false) => tracing::warn!("abandoned command: its job still had active processes"),
        Err(error) => {
            tracing::warn!(%error, "abandoned command: the job state could not be queried")
        }
    }
    let errors = sandbox.close();
    if !errors.is_empty() {
        tracing::warn!(
            ?errors,
            "abandoned command: sandbox cleanup reported errors"
        );
    }
}

/// Remove the sandbox on a blocking thread, after the process tree has ended.
#[cfg(windows)]
async fn close_sandbox(mut sandbox: Sandbox) -> Vec<String> {
    tokio::task::spawn_blocking(move || sandbox.close())
        .await
        .unwrap_or_else(|error| vec![format!("the cleanup task failed: {error}")])
}

#[cfg(windows)]
fn with_cleanup(error: String, cleanup: Vec<String>) -> String {
    if cleanup.is_empty() {
        error
    } else {
        format!(
            "{error}; Windows sandbox cleanup reported: {}",
            cleanup.join("; ")
        )
    }
}

#[cfg(windows)]
fn report_cleanup(outcome: Result<Value, String>, cleanup: Vec<String>) -> Result<Value, String> {
    match outcome {
        Ok(mut value) => {
            if cleanup.is_empty() {
                value["sandboxCleanupErrors"] = json!([]);
                return Ok(value);
            }
            // The command did run: keep exitCode/stdout/stderr and only make the status honest.
            // NativeProjection::toolStatus reads content.success, so leaving it true would show a
            // green "done" badge while ACLs or the job were left behind.
            value["success"] = json!(false);
            value["sandboxCleanupErrors"] = json!(cleanup);
            value["sandboxCleanupNotice"] = json!(
                "The command did execute, but Windows sandbox cleanup reported errors. It must not be treated as a not-started command or retried as if nothing ran; inspect the workspace and the saved output."
            );
            Ok(value)
        }
        Err(error) => Err(with_cleanup(error, cleanup)),
    }
}

/// The exact program, arguments and verbatim flag an approved command launches.
fn launch_plan(command: &PreparedCommand) -> Result<LaunchPlan, String> {
    launch_plan_for(
        &command.shell_name,
        &command.shell,
        &command.cwd,
        &command.command,
    )
}

/// The same plan for a shell command that is not an approved `run_command`, such as a hook.
pub(crate) fn launch_plan_for(
    shell_name: &str,
    shell: &Path,
    cwd: &Path,
    user_script: &str,
) -> Result<LaunchPlan, String> {
    let command_text = shell_script(shell_name, cwd, user_script);
    let args = match shell_name {
        "powershell" => vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            command_text,
        ],
        "cmd" => vec![
            "/d".into(),
            "/v:off".into(),
            "/s".into(),
            "/c".into(),
            // `/s` strips exactly one outer quote pair from the whole script; the primitive's
            // tests pass the same pre-quoted line. The line is marked verbatim below.
            format!("\"{user_script}\""),
        ],
        _ => vec!["-c".into(), command_text],
    };
    Ok(LaunchPlan {
        program: launch_program(shell)?,
        args,
        verbatim_last_arg: shell_name == "cmd",
    })
}

pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    command: PreparedCommand,
) -> Result<Value, String> {
    context.check_cancelled()?;
    if paths::revalidate(roots, &command.cwd, false)? != command.cwd || !command.cwd.is_dir() {
        return Err("Command directory changed during approval".into());
    }
    if trusted_shell(&command.shell_name, roots)? != command.shell {
        return Err("Trusted shell changed during approval".into());
    }
    let (stdout_file, stdout_path) = output_file(context, "stdout.txt")?;
    let (stderr_file, stderr_path) = output_file(context, "stderr.txt")?;
    let plan = launch_plan(&command)?;
    let inject_failure = cfg!(test) && context.output_dir.join(".fail-command-capture").is_file();
    context.check_cancelled()?;

    #[cfg(windows)]
    {
        let sandbox = prepare_sandbox(context, &command).await?;
        if let Err(error) = context.check_cancelled() {
            let cleanup = close_sandbox(sandbox).await;
            return Err(with_cleanup(error, cleanup));
        }
        // TEMP/TMP/LOCALAPPDATA are passed as captured and Windows rewrites them for the
        // AppContainer's own profile storage; there is no custom temporary-path promise in the
        // preview. The sandbox's own directory is app-owned cleanup, not the child's TEMP.
        let env = &command.env;
        let launched = sandbox.launch(
            std::ffi::OsStr::new(&plan.program),
            &plan.args,
            plan.verbatim_last_arg,
            env,
            Some(&command.cwd),
        );
        let child = match launched {
            Ok(child) => child,
            Err(error) => {
                // `launch` returns only before the child has executed: it is suspended until the
                // job and the container are in place, so this is not a dispatched command.
                let cleanup = close_sandbox(sandbox).await;
                return Err(with_cleanup(
                    format!("The sandboxed command could not start: {error}"),
                    cleanup,
                ));
            }
        };
        let kill = KillOnDrop(child.kill.clone());
        let mut guard = SandboxGuard::new(sandbox, child.kill.clone());
        let mut cleanup = Vec::new();
        let outcome = run_child(
            WindowsChild(child),
            kill,
            context,
            command.timeout_ms,
            CaptureTargets {
                out_file: stdout_file,
                stdout_path,
                err_file: stderr_file,
                stderr_path,
            },
            inject_failure,
            &mut cleanup,
        )
        .await;
        // The command ended (or failed) and its job was waited on above; only now remove the ACLs
        // and the profile. `take` disarms the abandoned-future guard for this normal path.
        if let Some(sandbox) = guard.take() {
            cleanup.extend(close_sandbox(sandbox).await);
        }
        // Test-only injection, the same shape as `.fail-sandbox-prepare`: proves that a cleanup
        // failure changes the visible status without losing the recorded command output.
        if cfg!(test) && context.output_dir.join(".fail-sandbox-cleanup").is_file() {
            cleanup.push("Injected Windows sandbox cleanup failure".into());
        }
        report_cleanup(outcome, cleanup)
    }

    #[cfg(not(windows))]
    {
        let started = start(
            &plan,
            &command.env,
            Some(&command.cwd),
            Stdio::null(),
            Stdio::piped(),
            Stdio::piped(),
            true,
        )
        .map_err(|e| e.to_string())?;
        let kill = KillOnDrop(started.kill.clone());
        let mut cleanup = Vec::new();
        run_child(
            DirectChild {
                child: started.child,
                kill: started.kill,
            },
            kill,
            context,
            command.timeout_ms,
            CaptureTargets {
                out_file: stdout_file,
                stdout_path,
                err_file: stderr_file,
                stderr_path,
            },
            inject_failure,
            &mut cleanup,
        )
        .await
    }
}

/// Read a background process's pipe into its saved log until the pipe closes.
///
/// A failed write is reported and the pipe keeps draining: the program must never
/// block because our log could not be written.
async fn drain_into(pipe: Option<Box<dyn AsyncRead + Unpin + Send>>, process: Arc<Process>) {
    let Some(mut pipe) = pipe else {
        return;
    };
    let mut buffer = [0_u8; 8192];
    loop {
        match pipe.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                if let Err(error) = processes::append(&process, &buffer[..count]) {
                    tracing::warn!(%error, "background process output could not be saved");
                }
            }
        }
    }
}

fn process_lock(process: &Process) -> std::sync::MutexGuard<'_, Option<i32>> {
    process
        .exit
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Record a background process's end once: the flag, the journal and the UI.
fn finish_background(
    process: &Arc<Process>,
    exit: Option<i32>,
    mut cleanup: Vec<String>,
    emitter: Option<crate::native::tools::JournalEmitter>,
    notify: Option<crate::native::tools::ChangeNotifier>,
) {
    process.running.store(false, Ordering::SeqCst);
    *process_lock(process) = exit;
    if let Some(emit) = &emitter {
        let event = json!({
            "type": "process_ended",
            "processId": process.id,
            "exitCode": exit,
            "stopped": process.stopped.load(Ordering::SeqCst),
            "bytes": process.bytes.load(Ordering::SeqCst),
            "cleanupErrors": std::mem::take(&mut cleanup),
        });
        if let Err(error) = emit(event) {
            tracing::warn!(%error, "a background process end could not be journaled");
        }
    }
    if let Some(notify) = &notify {
        notify();
    }
}

/// Poll a started background child until it ends or is stopped, then end its tree.
async fn watch_background(
    mut child: Box<dyn CommandChild + Send>,
    kill: KillHandle,
    process: Arc<Process>,
    stdout: Option<Box<dyn AsyncRead + Unpin + Send>>,
    stderr: Option<Box<dyn AsyncRead + Unpin + Send>>,
) -> (Option<i32>, Vec<String>) {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cleanup = Vec::new();
    let out = tokio::spawn(drain_into(stdout, Arc::clone(&process)));
    let err = tokio::spawn(drain_into(stderr, Arc::clone(&process)));
    let mut exit = None;
    loop {
        match child.poll_exit() {
            Ok(Exit::Ended(code)) => {
                exit = code;
                break;
            }
            Ok(Exit::Running) => {
                // `stop_process` (or a chat stop) ends the job; this task only observes it.
                if !process.running.load(Ordering::SeqCst) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) => {
                tracing::warn!(%error, "a background process wait failed");
                break;
            }
        }
    }
    kill.kill_tree_force();
    #[cfg(windows)]
    {
        // Release the root handle before the job accounting is asked, exactly as the
        // foreground path does.
        drop(child);
        wait_job_empty(&kill, &mut cleanup).await;
    }
    #[cfg(not(windows))]
    {
        #[cfg(unix)]
        {
            if exit.is_some() {
                let pid = child.pid();
                if pid > 1 && pid <= i32::MAX as u32 {
                    // SAFETY: a validated negative process-group id, never pid 0 or -1.
                    unsafe {
                        libc::kill(-(pid as i32), libc::SIGKILL);
                    }
                }
            }
        }
        kill.reap_leftovers();
        #[cfg(unix)]
        if exit.is_some() {
            child.mark_exited();
        }
        drop(child);
    }
    // The pipes close when the tree is gone; a wedged pipe must not keep the record alive.
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        let _ = out.await;
        let _ = err.await;
    })
    .await;
    (exit, cleanup)
}

/// `start_process`: the same approval, environment and sandbox as `run_command`,
/// with no timeout, returning as soon as the program started.
pub(super) async fn execute_background(
    context: &ToolContext,
    roots: &[PathBuf],
    command: PreparedCommand,
) -> Result<Value, String> {
    context.check_cancelled()?;
    let processes = context
        .processes
        .clone()
        .ok_or("Background processes are unavailable here")?;
    if paths::revalidate(roots, &command.cwd, false)? != command.cwd || !command.cwd.is_dir() {
        return Err("Command directory changed during approval".into());
    }
    if trusted_shell(&command.shell_name, roots)? != command.shell {
        return Err("Trusted shell changed during approval".into());
    }
    let plan = launch_plan(&command)?;
    context.check_cancelled()?;
    let id = uuid::Uuid::new_v4().to_string();
    let log = processes::log_file(&context.output_dir, &id)?;
    let process = Arc::new(Process::new(
        id.clone(),
        context.session_id.clone(),
        command.command.clone(),
        command.cwd.to_string_lossy().into_owned(),
        command.shell.to_string_lossy().into_owned(),
        log,
    ));
    let emitter = context.journal_emitter.clone();
    let notify = context.on_process_change.clone();

    #[cfg(windows)]
    let (mut child, kill, sandbox) = {
        let sandbox = prepare_sandbox(context, &command).await?;
        let env = &command.env;
        let launched = sandbox.launch(
            std::ffi::OsStr::new(&plan.program),
            &plan.args,
            plan.verbatim_last_arg,
            env,
            Some(&command.cwd),
        );
        let child = match launched {
            Ok(child) => child,
            Err(error) => {
                let cleanup = close_sandbox(sandbox).await;
                return Err(with_cleanup(
                    format!("The sandboxed process could not start: {error}"),
                    cleanup,
                ));
            }
        };
        let kill = child.kill.clone();
        (
            Box::new(WindowsChild(child)) as Box<dyn CommandChild + Send>,
            kill,
            sandbox,
        )
    };
    #[cfg(not(windows))]
    let (mut child, kill) = {
        let started = start(
            &plan,
            &command.env,
            Some(&command.cwd),
            Stdio::null(),
            Stdio::piped(),
            Stdio::piped(),
            true,
        )
        .map_err(|e| e.to_string())?;
        let kill = started.kill.clone();
        (
            Box::new(DirectChild {
                child: started.child,
                kill: started.kill,
            }) as Box<dyn CommandChild + Send>,
            kill,
        )
    };
    let (stdout, stderr) = (child.take_stdout(), child.take_stderr());

    process.set_kill(kill.clone());
    if let Err(error) = processes.register(Arc::clone(&process)) {
        kill.kill_tree_force();
        drop(child);
        #[cfg(windows)]
        {
            let _ = close_sandbox(sandbox).await;
        }
        return Err(error);
    }
    if let Some(emit) = &emitter {
        if let Err(error) = emit(json!({
            "type": "process_started",
            "processId": id,
            "command": command.command,
            "cwd": command.cwd,
            "shell": command.shell,
            "outputCap": processes::MAX_LOG_BYTES,
        })) {
            processes.stop(&context.session_id, &id)?;
            drop(child);
            #[cfg(windows)]
            {
                let _ = close_sandbox(sandbox).await;
            }
            return Err(format!(
                "COMMAND_UNCERTAIN: the process started but its start could not be recorded: {error}"
            ));
        }
    }
    if let Some(notify) = &notify {
        notify();
    }
    #[cfg(windows)]
    {
        let (emitter, notify) = (emitter.clone(), notify.clone());
        let monitor = Arc::clone(&process);
        tokio::spawn(async move {
            let (exit, cleanup) =
                watch_background(child, kill, Arc::clone(&monitor), stdout, stderr).await;
            let mut cleanup = cleanup;
            cleanup.extend(close_sandbox(sandbox).await);
            finish_background(&monitor, exit, cleanup, emitter, notify);
        });
    }
    #[cfg(not(windows))]
    {
        let (emitter, notify) = (emitter, notify);
        let monitor = Arc::clone(&process);
        tokio::spawn(async move {
            let (exit, cleanup) =
                watch_background(child, kill, Arc::clone(&monitor), stdout, stderr).await;
            finish_background(&monitor, exit, cleanup, emitter, notify);
        });
    }
    Ok(json!({
        "processId": id,
        "command": command.command,
        "cwd": command.cwd,
        "shell": command.shell,
        "running": true,
        "keepsRunning": true,
        "outputCap": processes::MAX_LOG_BYTES,
        "notice": "This process keeps running after the turn ends. Read its output with read_process_output, stop it with stop_process; it also ends when the chat is stopped or deleted, or when the app quits.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn selected_environment_reaches_the_child_and_changes_the_digest() {
        let env = command_env_from(
            Some("PROVIDER_KEY"),
            &["CARGO_HOME".into(), "JAVA_HOME".into()],
            source(&[
                ("PATH", "/bin"),
                ("CARGO_HOME", "/tools/cargo"),
                ("JAVA_HOME", "/tools/java"),
                ("PROVIDER_KEY", "secret"),
                ("UNSELECTED", "hidden"),
            ]),
        );
        assert_eq!(env.get("CARGO_HOME"), Some("/tools/cargo"));
        assert_eq!(env.get("JAVA_HOME"), Some("/tools/java"));
        assert!(!env.contains("PROVIDER_KEY"));
        assert!(!env.contains("UNSELECTED"));
        let moved = command_env_from(
            None,
            &["CARGO_HOME".into()],
            source(&[("CARGO_HOME", "/other/cargo")]),
        );
        assert_ne!(env_digest(&env), env_digest(&moved));
    }

    #[test]
    fn subprocess_environment_has_no_credential_variables() {
        let env = command_env(None, &[]);
        for (key, _) in env.iter() {
            let key = key.to_ascii_uppercase();
            assert!(
                !key.contains("TOKEN")
                    && !key.contains("SECRET")
                    && !key.contains("API_KEY")
                    && !key.contains("PASSWORD")
            );
        }
        assert!(!command_env(Some("HOME"), &[]).contains("HOME"));
    }
    #[tokio::test]
    async fn native_command_completed_capture_is_not_polled_again_when_other_pipe_times_out() {
        let stdout = tokio::spawn(async {
            Ok(Captured {
                preview: vec![],
                bytes: 0,
            })
        });
        let stderr =
            tokio::spawn(async { std::future::pending::<Result<Captured, String>>().await });
        let result = finish_captures(
            stdout,
            stderr,
            Duration::from_millis(10),
            std::path::Path::new("stdout"),
            std::path::Path::new("stderr"),
        )
        .await;
        assert!(result.err().unwrap().starts_with("COMMAND_UNCERTAIN:"));
    }

    /// A case-only difference is a different path for this boundary, even on default NTFS: a
    /// directory can be configured case-sensitive, so an approved `Foo` must not accept a sibling
    /// `foo`. Pure comparison regression; no case-sensitive fixture or OS flag is needed.
    #[cfg(windows)]
    #[test]
    fn a_case_changed_root_is_not_the_approved_root() {
        assert!(same_canonical_path(Path::new("C:\\w"), Path::new("C:\\w")));
        assert!(!same_canonical_path(Path::new("C:\\w"), Path::new("C:\\W")));
        assert!(!same_canonical_path(
            Path::new("C:\\Foo"),
            Path::new("C:\\foo")
        ));
        assert!(!same_canonical_path(
            Path::new("C:\\w"),
            Path::new("C:\\other")
        ));
    }

    /// A cleanup failure must change the visible status without losing the command record: the
    /// command did run, so exit code and output remain and the notice says so.
    #[cfg(windows)]
    #[test]
    fn a_cleanup_failure_flips_the_visible_status_and_keeps_the_command_record() {
        let failed = report_cleanup(
            Ok(json!({
                "exitCode": 0,
                "success": true,
                "stdout": "ran",
                "stderr": "",
                "stdoutPath": "stdout.txt"
            })),
            vec!["revoking an access control entry failed".into()],
        )
        .unwrap();
        // The command really ran: output and exit code stay, but the badge must not be green.
        assert_eq!(failed["success"], false);
        assert_eq!(failed["exitCode"], 0);
        assert_eq!(failed["stdout"], "ran");
        assert_eq!(
            failed["sandboxCleanupErrors"],
            json!(["revoking an access control entry failed"])
        );
        let notice = failed["sandboxCleanupNotice"].as_str().unwrap();
        assert!(notice.contains("did execute"));
        assert!(!notice.to_lowercase().contains("not started"));
        // A clean run keeps its recorded success and adds no warning.
        let clean = report_cleanup(
            Ok(json!({"exitCode": 1, "success": false, "stdout": ""})),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(clean["success"], false);
        assert_eq!(clean["exitCode"], 1);
        assert!(clean.get("sandboxCleanupNotice").is_none());
        assert_eq!(clean["sandboxCleanupErrors"], json!([]));
    }

    #[cfg(windows)]
    fn run_powershell(text: &str) -> std::process::Output {
        let shell = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
        std::process::Command::new(shell)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", text])
            .output()
            .expect("PowerShell starts")
    }

    #[cfg(windows)]
    #[test]
    fn the_bootstrap_keeps_the_users_script_as_its_own_scriptblock() {
        let fixture = tempfile::tempdir().unwrap();
        // Spaces and an apostrophe exercise both the shell quoting and the drive root.
        let workspace = fixture.path().join("ws space's");
        std::fs::create_dir_all(&workspace).unwrap();
        let script =
            "param([string]$word='ok') Write-Output $word; Set-Content -LiteralPath 'relative.txt' -Value 'x'; exit 7";
        let output = run_powershell(&powershell_command(&workspace, script));
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(7), "{stdout}{stderr}");
        assert!(stdout.contains("ok"), "{stdout}{stderr}");
        assert_eq!(
            std::fs::read_to_string(workspace.join("relative.txt"))
                .unwrap()
                .trim(),
            "x",
            "the script runs in the approved folder"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_bootstrap_failure_exits_before_the_users_script() {
        let fixture = tempfile::tempdir().unwrap();
        // A file cannot be a PSDrive root: New-PSDrive fails and the user script must not run.
        let not_a_directory = fixture.path().join("file");
        std::fs::write(&not_a_directory, "x").unwrap();
        let output = run_powershell(&powershell_command(
            &not_a_directory,
            "Write-Output 'USER-RAN'",
        ));
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(125), "{stdout}{stderr}");
        assert!(!stdout.contains("USER-RAN"), "{stdout}{stderr}");
        assert!(
            stderr.contains("could not be opened"),
            "the bootstrap reports its own failure: {stdout}{stderr}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_native_command_reports_its_exit_code() {
        let fixture = tempfile::tempdir().unwrap();
        // Measured in a real shell: PowerShell's own exit status hides a native command's failure,
        // and the append-only line at the end of the scriptblock restores it.
        for (script, expected) in [
            ("cmd /c exit 3", 3),
            ("cmd /c exit 3; Write-Output ok", 0),
            ("Write-Output ok; cmd /c exit 3", 3),
            ("Write-Output ok", 0),
            ("# only a comment", 0),
            ("throw 'boom'", 1),
            ("aibridge-no-such-command-xyz", 1),
            (
                "Get-ChildItem -LiteralPath 'C:\\aibridge-no-such-path-xyz' -ErrorAction Stop",
                1,
            ),
            ("exit 2", 2),
        ] {
            let output = run_powershell(&powershell_command(fixture.path(), script));
            assert_eq!(
                output.status.code(),
                Some(expected),
                "{script}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[cfg(windows)]
    fn sandbox_context(workspace: &Path, output: &Path) -> ToolContext {
        ToolContext {
            roots: vec![workspace.to_path_buf()],
            isolated_worktree: false,
            session_id: "session".into(),
            run_id: "run".into(),
            tool_call_id: "call".into(),
            plan_mode: false,
            cancelled: Arc::new(AtomicBool::new(false)),
            output_dir: output.to_path_buf(),
            credential_env: None,
            command_env: Vec::new(),
            toolchain_home: None,
            skills_dir: output.join("skills"),
            touched_dirs: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            checkpoint: None,
            processes: None,
            journal_emitter: None,
            on_process_change: None,
            web_search: None,
            force_card: false,
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_analysis_cache_switch_is_app_owned_and_outside_the_environment_digest() {
        assert_eq!(
            with_powershell_cache(Env::new()).get(POWERSHELL_ANALYSIS_CACHE),
            Some("NUL")
        );
        // A value the user selected wins.
        let chosen = Env::new().with(POWERSHELL_ANALYSIS_CACHE, "D:\\cache");
        assert_eq!(
            with_powershell_cache(chosen).get(POWERSHELL_ANALYSIS_CACHE),
            Some("D:\\cache")
        );

        let fixture = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let root =
            crate::native::sandbox::plain_canonical(std::fs::canonicalize(fixture.path()).unwrap());
        let context = sandbox_context(&root, output.path());
        let prepared = prepare(&context, &[root], &json!({"command": "Write-Output ok"})).unwrap();
        assert_eq!(prepared.env.get(POWERSHELL_ANALYSIS_CACHE), Some("NUL"));
        // The card names only the user's variables, never the app-owned switch.
        assert!(!prepared
            .environment_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(POWERSHELL_ANALYSIS_CACHE)));
        // An unchanged command keeps its exact grant and rule identity.
        let mut without = prepared.env.clone();
        without.remove(POWERSHELL_ANALYSIS_CACHE);
        assert_eq!(env_digest(&without), prepared.environment_sha256);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_sandboxed_powershell_reads_the_cache_switch_and_leaves_no_analysis_cache() {
        let fixture = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let root =
            crate::native::sandbox::plain_canonical(std::fs::canonicalize(fixture.path()).unwrap());
        let context = sandbox_context(&root, output.path());
        let roots = std::slice::from_ref(&root);

        let command = prepare(
            &context,
            roots,
            &json!({"command": "Write-Output \"cache=$env:PSModuleAnalysisCachePath\""}),
        )
        .unwrap();
        let result = execute(&context, roots, command).await.unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        assert!(
            result["stdout"]
                .as_str()
                .unwrap_or_default()
                .contains("cache=NUL"),
            "the child sees the switch: {result}"
        );

        // PowerShell writes the cache a few seconds after it starts. With the switch it never does,
        // so nothing may appear in the project as `Microsoft/Windows/PowerShell/ModuleAnalysisCache`.
        let command = prepare(
            &context,
            roots,
            &json!({"command": "Start-Sleep -Seconds 5"}),
        )
        .unwrap();
        let result = execute(&context, roots, command).await.unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        assert!(
            !root.join("Microsoft").exists(),
            "the module analysis cache landed in the project"
        );
    }
}
