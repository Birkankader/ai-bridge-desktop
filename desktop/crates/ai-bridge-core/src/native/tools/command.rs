use super::{bounded, output_file, paths, string, ToolContext, MODEL_OUTPUT};
#[cfg(windows)]
use crate::cli::appcontainer::{Sandbox, SandboxedChild};
use crate::cli::env::Env;
use crate::cli::process_tree::KillHandle;
#[cfg(not(windows))]
use crate::cli::spawn::start;
use crate::cli::spawn::LaunchPlan;
use crate::native::processes::{self, AnsiStripper, Process};
use crate::native::secrets::OutputScrubber;
use crate::native::tools::JournalEmitter;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

const MAX_DISK_OUTPUT: u64 = 64 * 1024 * 1024;
const MAX_TIMEOUT_MS: u64 = 30 * 60 * 1000;
const MAX_COMMAND_SECRETS: usize = 8;

/// What the model gets of one output stream: the start of it and, larger, the end of it, because a
/// long build ends with its error. Together with the marker between them this stays inside the
/// stream's half of `MODEL_OUTPUT`.
const MODEL_HEAD: usize = 5 * 1024;
const MODEL_TAIL: usize = 10 * 1024;
/// The start of the kept end is moved to the next line when one is this close, so it does not open
/// on half a line or half an escape sequence.
const TAIL_LINE_SEARCH: usize = 512;

/// One frame of a running command's output at most this often. A frame carries one stream.
const LIVE_TICK: Duration = Duration::from_millis(250);
/// The most output one frame holds; what arrived before that in the same window is counted as skipped.
const LIVE_FRAME: usize = 8 * 1024;
/// A command that has shown this much keeps showing that it is alive, with a little of its newest
/// output every few seconds. The journal holds these frames, and a command may run for 30 minutes.
const LIVE_BUDGET: u64 = 256 * 1024;
const LIVE_LATE_FRAME: usize = 1024;
const LIVE_LATE_TICKS: u32 = 20;
const STREAM_NAMES: [&str; 2] = ["stdout", "stderr"];

/// The text of the error for pipes that stayed open past the command's end.
const PIPES_OPEN: &str = "COMMAND_UNCERTAIN: Output pipes did not close";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// PowerShell's module-analysis cache file. A sandboxed command points it at `NUL`: inside the
/// AppContainer the local-app-data folder does not resolve, so PowerShell would write the cache
/// into the working directory as `Microsoft/Windows/PowerShell/ModuleAnalysisCache`.
#[cfg(windows)]
const POWERSHELL_ANALYSIS_CACHE: &str = "PSModuleAnalysisCachePath";

/// Git's switch for the locks it takes only to save work. With it off a `git status` the agent
/// runs does not refresh and rewrite `.git/index`, which an IDE watching the repository would
/// answer with a scan of its own after every status (`GIT_OPTIONAL_LOCKS` in `git help git`).
const GIT_OPTIONAL_LOCKS: &str = "GIT_OPTIONAL_LOCKS";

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
    /// The global `commandSandbox` setting when this command was prepared, so the run is what the
    /// approval showed even if the setting changes while the card is open.
    #[cfg_attr(not(windows), allow(dead_code))]
    sandboxed: bool,
    /// The canonical roots and read/execute roots from that scope. Captured once, before approval;
    /// execution may only revalidate them and never adds a directory the user did not see.
    #[cfg_attr(not(windows), allow(dead_code))]
    sandbox_read_write: Vec<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    sandbox_read_execute: Vec<PathBuf>,
    /// The `request_secret` references this command names, as the model sent them. The runtime
    /// resolves them; only then do their values reach `env`.
    secret_references: Vec<String>,
    /// The literal values this run holds, removed from the output before anything keeps it.
    scrub: Vec<Vec<u8>>,
}

impl PreparedCommand {
    pub(super) fn secret_references(&self) -> &[String] {
        &self.secret_references
    }

    /// Put resolved secrets in this command's environment. After the digest on purpose: a value
    /// never enters a digest the journal keeps, where a short one could be guessed back.
    pub(super) fn attach_secrets(
        &mut self,
        secrets: Vec<(String, crate::native::secrets::SecretValue)>,
        scrub: Vec<Vec<u8>>,
    ) {
        for (variable, value) in &secrets {
            self.env.set(variable.clone(), value.expose());
        }
        self.scrub = scrub;
    }

    pub(super) fn set_scrub(&mut self, scrub: Vec<Vec<u8>>) {
        self.scrub = scrub;
    }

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
            "rulePrefix": crate::native::policy::proposed_prefix(&self.command, &self.shell.to_string_lossy())
        })
    }

    /// Apply the one authority the card can add, after the user's explicit choice. Unsupported on
    /// platforms without a sandbox, where network was never isolated in the first place.
    #[cfg(windows)]
    pub(super) fn allow_network(&mut self) {
        // Outside the container the command already has the network: there is nothing to add.
        if self.sandboxed {
            self.network = true;
            crate::native::sandbox::allow_network(&mut self.sandbox);
        }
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

/// Git for Windows' own `bash.exe` (Git Bash), where its installer puts it: for every user under
/// `ProgramFiles` (`ProgramW6432` too, for a 32-bit process), or for one user under
/// `LOCALAPPDATA\Programs`. Never from PATH, the working folder or a repository. Its launcher puts
/// Git's `/usr/bin` and `/mingw64/bin` first on the command's PATH.
#[cfg(windows)]
pub(crate) fn git_bash() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramW6432"]
        .iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .chain(std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Programs")))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("Git").join("bin").join("bash.exe"))
        .find(|path| path.is_file())
}

/// Why `shell: "bash"` is refused on Windows while the command sandbox is on.
pub(crate) const GIT_BASH_SANDBOXED: &str = "shell bash (Git Bash) cannot start inside the Windows command sandbox; use powershell or cmd. Only the user can turn the sandbox off, in Settings › Permissions › Command sandbox";

/// Unix has its own `bash`; only Windows looks for Git's.
#[cfg(not(windows))]
pub(crate) fn git_bash() -> Option<PathBuf> {
    None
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
            "bash" => git_bash().ok_or(
                "shell bash on Windows is Git Bash, and Git for Windows is not installed here; use powershell or cmd",
            )?,
            _ => {
                return Err(
                    "shell must be powershell or cmd on Windows, or bash where Git for Windows is installed"
                        .into(),
                )
            }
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
    // Every quote PowerShell ends a string at, typographic ones included: a `’` in a command or a
    // folder name used to end the string and turn the rest into code.
    let root = crate::powershell::single_quoted(&cwd.to_string_lossy());
    let script = crate::powershell::single_quoted(&format!(
        "{user_script}\nif (-not $?) {{ if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }} else {{ exit 1 }} }}"
    ));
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
        return Err("command must contain 1 to 65536 bytes and no NUL".into());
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
    // Git Bash's runtime (`msys-2.0.dll`) cannot start inside the AppContainer: the process ends
    // with STATUS_DLL_INIT_FAILED before it runs anything, so it is refused before the card.
    if cfg!(windows) && shell_name == "bash" && context.command_sandbox {
        return Err(GIT_BASH_SANDBOXED.into());
    }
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
    // The digest is taken before the app-owned switches below, so an unchanged command keeps its
    // exact grant and prefix-rule identity; the switches are constant and carry no authority.
    let environment_sha256 = env_digest(&env);
    // A `git status` from the agent leaves `.git/index` alone, so an IDE open on the same
    // repository does not rescan it after every status. The agent's command environment only, and
    // a value the user selected is kept.
    let env = with_git_optional_locks_off(env);
    // The default plugin pack's programs (`ast-grep`, `playwright-cli`) on PATH, and the chat's own
    // test browser session. App-owned, after the digest, like the switch above.
    let env = crate::native::pack::with_pack(env, &context.session_id, command);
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
    let sandbox = crate::native::sandbox::preview(
        roots,
        context.toolchain_home.as_deref(),
        context.command_sandbox,
    );
    let sandbox_read_write = sandbox_paths(&sandbox["readWrite"]);
    let sandbox_read_execute = sandbox_paths(&sandbox["readExecute"]);
    let secret_references = match args.get("secrets") {
        None => Vec::new(),
        Some(value) => value
            .as_array()
            .filter(|items| items.len() <= MAX_COMMAND_SECRETS)
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| item.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| {
                format!("secrets must be a list of at most {MAX_COMMAND_SECRETS} request_secret references")
            })?,
    };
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
        sandboxed: context.command_sandbox,
        secret_references,
        scrub: Vec::new(),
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

/// Turn Git's optional locks off for the agent's command. A value the user selected is kept.
fn with_git_optional_locks_off(mut env: Env) -> Env {
    if !env.contains(GIT_OPTIONAL_LOCKS) {
        env.set(GIT_OPTIONAL_LOCKS, "0");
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

/// What a capture holds on to of one stream, shared so that what it read is still there if its task
/// has to be given up on.
#[derive(Default)]
struct KeptOutput {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    bytes: u64,
    /// The saved copy stopped here: the disk may be full. The command does not stop for that.
    save_error: Option<String>,
}

impl KeptOutput {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes += chunk.len() as u64;
        let room = MODEL_HEAD.saturating_sub(self.head.len()).min(chunk.len());
        self.head.extend_from_slice(&chunk[..room]);
        let rest = &chunk[room..];
        let rest = &rest[rest.len().saturating_sub(MODEL_TAIL)..];
        let over = (self.tail.len() + rest.len()).saturating_sub(MODEL_TAIL);
        self.tail.drain(..over);
        self.tail.extend(rest);
    }

    /// Whether what is kept is less than what the stream wrote.
    fn truncated(&self) -> bool {
        self.bytes > self.head.len() as u64 + self.tail.len() as u64
    }

    /// The stream as the model reads it: head and tail, with no escape codes, and between them how
    /// much is missing and where all of it is. The saved file keeps the original bytes.
    fn model_text(&self, stream: &str, path: &Path) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if !self.truncated() {
            let mut whole = self.head.clone();
            whole.extend_from_slice(&tail);
            let text = processes::clean_output(&processes::decode_output(&whole));
            return bounded(&text, MODEL_OUTPUT / 2).to_owned();
        }
        let head = &self.head[..processes::complete_utf8_len(&self.head)];
        let cut = tail_start(&tail);
        let tail = &tail[cut..];
        let left_out = self.bytes - head.len() as u64 - tail.len() as u64;
        let head_text = processes::clean_output(&processes::decode_output(head));
        let tail_text = processes::clean_output(&processes::decode_output(tail));
        let saved = match &self.save_error {
            None => format!(
                "the complete original output is saved at {}; read_file reads it with offset and limit",
                path.display()
            ),
            Some(error) => format!(
                "the copy saved at {} is incomplete because of an error: {error}",
                path.display()
            ),
        };
        format!(
            "{}\n\n[... {left_out} bytes of {stream} left out here; {saved} ...]\n\n{}",
            bounded(&head_text, MODEL_HEAD),
            bounded_end(&tail_text, MODEL_TAIL),
        )
    }
}

/// Where the kept end of a stream should start: past a character the cut went through and, when a line
/// starts soon after, at that line.
fn tail_start(tail: &[u8]) -> usize {
    let whole = tail
        .iter()
        .position(|byte| byte & 0xC0 != 0x80)
        .unwrap_or(0);
    tail[whole..]
        .iter()
        .take(TAIL_LINE_SEARCH)
        .position(|byte| *byte == b'\n')
        .map_or(whole, |line| whole + line + 1)
}

/// At most `limit` bytes from the end of `text`, on a character boundary.
fn bounded_end(text: &str, limit: usize) -> &str {
    let mut start = text.len().saturating_sub(limit);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// The frames of a running command's output (`tool_output_delta`). They are for watching: bounded,
/// droppable and never part of what the model reads, and one that cannot be written changes nothing
/// about the command. The captures only leave bytes here, so a slow journal cannot hold up a pipe.
struct LiveOutput {
    emit: JournalEmitter,
    tool_call_id: String,
    state: Mutex<LiveState>,
}

#[derive(Default)]
struct LiveStream {
    pending: Vec<u8>,
    skipped: u64,
    ansi: AnsiStripper,
}

#[derive(Default)]
struct LiveState {
    streams: [LiveStream; 2],
    sent: u64,
    ticks: u32,
    next: usize,
    closed: bool,
}

impl LiveState {
    fn late(&self) -> bool {
        self.sent >= LIVE_BUDGET
    }

    fn frame_limit(&self) -> usize {
        if self.late() {
            LIVE_LATE_FRAME
        } else {
            LIVE_FRAME
        }
    }

    /// The next frame of one stream. `last` also gives up the bytes of a character cut in two.
    fn take_frame(&mut self, stream: usize, tool_call_id: &str, last: bool) -> Option<Value> {
        let entry = &mut self.streams[stream];
        let whole = if last {
            entry.pending.len()
        } else {
            processes::complete_utf8_len(&entry.pending)
        };
        let bytes: Vec<u8> = entry.pending.drain(..whole).collect();
        let text = entry.ansi.push(&String::from_utf8_lossy(&bytes));
        let skipped = std::mem::take(&mut entry.skipped);
        if text.is_empty() && skipped == 0 {
            return None;
        }
        self.sent += text.len() as u64;
        let mut frame = json!({
            "type": "tool_output_delta",
            "toolCallId": tool_call_id,
            "stream": STREAM_NAMES[stream],
            "text": text,
        });
        if skipped > 0 {
            frame["skippedBytes"] = json!(skipped);
        }
        Some(frame)
    }
}

impl LiveOutput {
    fn new(emit: JournalEmitter, tool_call_id: String) -> LiveOutput {
        LiveOutput {
            emit,
            tool_call_id,
            state: Mutex::new(LiveState::default()),
        }
    }

    fn push(&self, stream: usize, chunk: &[u8]) {
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        let limit = state.frame_limit();
        let entry = &mut state.streams[stream];
        entry.pending.extend_from_slice(chunk);
        if entry.pending.len() <= limit {
            return;
        }
        let over = entry.pending.len() - limit;
        let over = over
            + entry.pending[over..]
                .iter()
                .position(|byte| byte & 0xC0 != 0x80)
                .unwrap_or(0);
        entry.pending.drain(..over);
        entry.skipped += over as u64;
        // The cut may have gone through an escape sequence, whose end is now in view.
        entry.ansi = AnsiStripper::default();
    }

    fn send(&self, frame: Value) {
        if let Err(error) = (self.emit)(frame) {
            tracing::warn!(%error, "live command output could not be recorded");
            lock(&self.state).closed = true;
        }
    }

    /// One tick of the throttle: at most one frame, the streams taking turns.
    fn tick(&self) {
        let frame = {
            let mut state = lock(&self.state);
            state.ticks = state.ticks.wrapping_add(1);
            if state.closed || (state.late() && !state.ticks.is_multiple_of(LIVE_LATE_TICKS)) {
                return;
            }
            let first = state.next;
            state.next = 1 - first;
            let tool_call_id = self.tool_call_id.as_str();
            state
                .take_frame(first, tool_call_id, false)
                .or_else(|| state.take_frame(1 - first, tool_call_id, false))
        };
        if let Some(frame) = frame {
            self.send(frame);
        }
    }

    /// The command is over: whatever waits goes out before its result, and nothing after.
    fn finish(&self) {
        let frames: Vec<Value> = {
            let mut state = lock(&self.state);
            if state.closed {
                return;
            }
            let tool_call_id = self.tool_call_id.as_str();
            (0..STREAM_NAMES.len())
                .filter_map(|stream| state.take_frame(stream, tool_call_id, true))
                .collect()
        };
        for frame in frames {
            self.send(frame);
        }
        lock(&self.state).closed = true;
    }
}

/// Runs the throttle for as long as the command runs, and no longer than the future that owns it.
struct LiveTicker(tokio::task::JoinHandle<()>);

impl LiveTicker {
    fn start(live: Arc<LiveOutput>) -> LiveTicker {
        LiveTicker(tokio::spawn(async move {
            let mut ticks = tokio::time::interval(LIVE_TICK);
            ticks.tick().await;
            loop {
                ticks.tick().await;
                live.tick();
            }
        }))
    }
}

impl Drop for LiveTicker {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The two bounded local captures a started command owns.
struct CaptureTargets {
    out_file: std::fs::File,
    stdout_path: PathBuf,
    err_file: std::fs::File,
    stderr_path: PathBuf,
    scrub: Vec<Vec<u8>>,
}

/// Where one capture puts what it reads.
struct CaptureSink {
    kept: Arc<Mutex<KeptOutput>>,
    total: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    live: Option<Arc<LiveOutput>>,
    stream: usize,
    /// Set when this run holds a secret. Everything below it, the saved file included, only ever
    /// sees what comes out of it.
    scrubber: Option<OutputScrubber>,
}

/// Save, keep and show one piece of a stream.
async fn deliver(file: &mut Option<tokio::fs::File>, sink: &CaptureSink, chunk: &[u8]) {
    // A full disk ends the saved copy, not the command: the pipe keeps draining, the model still
    // gets what is kept in memory, and the result says the copy is incomplete.
    if let Some(open) = file {
        if let Err(error) = open.write_all(chunk).await {
            lock(&sink.kept).save_error = Some(error.to_string());
            *file = None;
        }
    }
    lock(&sink.kept).push(chunk);
    if let Some(live) = &sink.live {
        live.push(sink.stream, chunk);
    }
}

async fn capture(
    pipe: &mut (dyn AsyncRead + Unpin + Send),
    file: std::fs::File,
    mut sink: CaptureSink,
    inject_failure: bool,
) -> Result<(), String> {
    let mut file = Some(tokio::fs::File::from_std(file));
    let mut buffer = [0_u8; 8192];
    // A read that fails ends the reading, not what was read: that still goes to the file and the model.
    let mut failure = None;
    loop {
        let count = match pipe.read(&mut buffer).await {
            Ok(count) => count,
            Err(error) => {
                failure = Some(error.to_string());
                break;
            }
        };
        if count == 0 {
            break;
        }
        let previous = sink.total.fetch_add(count as u64, Ordering::SeqCst);
        let count_to_write = (MAX_DISK_OUTPUT.saturating_sub(previous) as usize).min(count);
        let chunk = &buffer[..count_to_write];
        match &mut sink.scrubber {
            Some(scrubber) => {
                let clean = scrubber.push(chunk);
                deliver(&mut file, &sink, &clean).await;
            }
            None => deliver(&mut file, &sink, chunk).await,
        }
        if count_to_write != count {
            sink.overflow.store(true, Ordering::SeqCst);
            break;
        }
        if inject_failure {
            failure = Some("Injected post-dispatch command capture failure".to_owned());
            break;
        }
    }
    if let Some(rest) = sink.scrubber.as_mut().map(OutputScrubber::finish) {
        deliver(&mut file, &sink, &rest).await;
    }
    if let Some(open) = &mut file {
        if let Err(error) = open.flush().await {
            lock(&sink.kept).save_error = Some(error.to_string());
        }
    }
    failure.map_or(Ok(()), Err)
}

async fn finish_captures(
    mut stdout: tokio::task::JoinHandle<Result<(), String>>,
    mut stderr: tokio::task::JoinHandle<Result<(), String>>,
    timeout: Duration,
    stdout_path: &std::path::Path,
    stderr_path: &std::path::Path,
) -> Result<(), String> {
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
            "{PIPES_OPEN}; partial local output: {}, {}",
            stdout_path.display(),
            stderr_path.display()
        ));
    }
    out.unwrap()?;
    err.unwrap()?;
    Ok(())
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
    sink: CaptureSink,
    failed: Arc<AtomicBool>,
    inject: bool,
) -> Result<(), String> {
    let mut watch = CaptureWatch {
        failed: failed.clone(),
        finished: false,
    };
    let result = capture(pipe, file, sink, inject).await;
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

/// What the model is told when a stop did not visibly end the command.
fn still_running_notice(reason: Option<&str>, pid: u32) -> String {
    format!(
        "The app told this command to stop ({}), but it did not end in time. It may still be running as process {pid}, and it may still change files. Inspect before you rely on anything it does, and do not run it again unchanged.",
        reason.unwrap_or("wait_failed")
    )
}

/// Run a started command to its bounded end and return the recorded result. Whatever goes wrong after
/// the start is part of that result, with the output read so far: a command that ran is never a turn
/// that failed. Any cleanup problem that is not a command outcome is appended to `cleanup` instead of
/// changing the exit result.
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
        scrub,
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
        #[cfg(windows)]
        let ended = true;
        #[cfg(not(windows))]
        let ended = {
            let ended = poll_ended(&mut child, Duration::from_secs(2))
                .await
                .is_some();
            if ended {
                child.mark_exited();
            }
            kill.0.reap_leftovers();
            ended
        };
        let unavailable = "The command started, but its output pipes were not available, so the app stopped it and nothing it printed could be read. It may have had partial effects; inspect before retrying.";
        let notice = if ended {
            unavailable.to_owned()
        } else {
            format!(
                "{unavailable} {}",
                still_running_notice(Some("capture_failed"), kill.0.pid())
            )
        };
        let mut value = json!({"exitCode":null,"success":false,"termination":"capture_failed","stdout":"","stderr":"","stdoutPath":stdout_path,"stderrPath":stderr_path,"stdoutBytes":0,"stderrBytes":0,"truncated":false,"outputLimitReached":false,"outputIncomplete":true,"inspectionRequired":true,"notice":notice});
        if !ended {
            value["mayStillBeRunning"] = json!(true);
            value["processId"] = json!(kill.0.pid());
        }
        return Ok(value);
    };
    let live = context
        .journal_emitter
        .clone()
        .map(|emit| Arc::new(LiveOutput::new(emit, context.tool_call_id.clone())));
    let ticker = live.clone().map(LiveTicker::start);
    let kept_stdout = Arc::new(Mutex::new(KeptOutput::default()));
    let kept_stderr = Arc::new(Mutex::new(KeptOutput::default()));
    let sink = |stream: usize, kept: &Arc<Mutex<KeptOutput>>| CaptureSink {
        kept: kept.clone(),
        total: total.clone(),
        overflow: overflow.clone(),
        live: live.clone(),
        stream,
        scrubber: OutputScrubber::new(scrub.clone()),
    };
    let stdout = tokio::spawn({
        let (sink, capture_failed) = (sink(0, &kept_stdout), capture_failed.clone());
        async move {
            let mut pipe = out;
            watched_capture(&mut *pipe, out_file, sink, capture_failed, inject_failure).await
        }
    });
    let stderr = tokio::spawn({
        let (sink, capture_failed) = (sink(1, &kept_stderr), capture_failed.clone());
        async move {
            let mut pipe = err;
            watched_capture(&mut *pipe, err_file, sink, capture_failed, false).await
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
                reason = Some("wait_failed");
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
    let captures = finish_captures(
        stdout,
        stderr,
        Duration::from_secs(2),
        &stdout_path,
        &stderr_path,
    )
    .await;
    drop(ticker);
    if let Some(live) = &live {
        live.finish();
    }
    let unread = captures.err();
    // Something the command started may hold its pipes after the command itself ended. The command's
    // own outcome is known then, and that is what the model gets, with the output read so far.
    let pipes_open = code.is_some()
        && poll_error.is_none()
        && unread
            .as_ref()
            .is_some_and(|error| error.starts_with(PIPES_OPEN));
    let ended = code.is_some();
    let code = code.flatten();
    let stdout = lock(&kept_stdout);
    let stderr = lock(&kept_stderr);
    let mut value = json!({"exitCode":code,"success":code == Some(0) && reason.is_none() && !overflow.load(Ordering::SeqCst),"termination":reason,"stdout":stdout.model_text(STREAM_NAMES[0],&stdout_path),"stderr":stderr.model_text(STREAM_NAMES[1],&stderr_path),"stdoutPath":stdout_path,"stderrPath":stderr_path,"stdoutBytes":stdout.bytes,"stderrBytes":stderr.bytes,"truncated":stdout.truncated() || stderr.truncated(),"outputLimitReached":overflow.load(Ordering::SeqCst)});
    if let Some(error) = stdout.save_error.as_ref().or(stderr.save_error.as_ref()) {
        value["outputSaveError"] = json!(error);
    }
    let mut notices = Vec::new();
    if pipes_open {
        value["outputIncomplete"] = json!(true);
        notices.push("The command itself ended, but something it started kept its output pipes open, so output after that point was not read. A process it left running may still be at work.".to_owned());
    } else if let Some(error) = &unread {
        value["outputIncomplete"] = json!(true);
        let detail = error.strip_prefix("COMMAND_UNCERTAIN: ").unwrap_or(error);
        notices.push(format!(
            "Reading this command's output failed ({detail}). The output here is what arrived before that."
        ));
    }
    if let Some(error) = &poll_error {
        notices.push(format!(
            "The app could not ask whether this command had ended ({error}), so it stopped it."
        ));
    }
    if !ended {
        value["mayStillBeRunning"] = json!(true);
        value["processId"] = json!(kill.0.pid());
        notices.push(still_running_notice(reason, kill.0.pid()));
    }
    if !ended || matches!(reason, Some("capture_failed" | "wait_failed")) {
        value["inspectionRequired"] = json!(true);
        notices.push("Partial local effects may exist; inspect the files and the saved output before retrying.".to_owned());
    }
    if !notices.is_empty() {
        value["notice"] = json!(notices.join(" "));
    }
    Ok(value)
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
    // A job is nearly always empty within a few milliseconds of its end, so the first looks are close.
    let mut pause = Duration::from_millis(1);
    loop {
        match kill.is_empty() {
            Ok(true) => {
                kill.mark_exited();
                return;
            }
            Ok(false) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(Duration::from_millis(25));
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
    // The user turned the sandbox off in Settings and the approval said so: no container and no
    // grants, the same supervised launch.
    if !command.sandboxed {
        return Ok(Sandbox::unconfined());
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
                let what = if sandbox.contained() {
                    "sandboxed command"
                } else {
                    "command"
                };
                let cleanup = close_sandbox(sandbox).await;
                return Err(with_cleanup(
                    format!("The {what} could not start: {error}"),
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
                scrub: command.scrub.clone(),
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
                scrub: command.scrub.clone(),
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
async fn drain_into(
    pipe: Option<Box<dyn AsyncRead + Unpin + Send>>,
    process: Arc<Process>,
    scrub: Vec<Vec<u8>>,
) {
    let Some(mut pipe) = pipe else {
        return;
    };
    let save = |bytes: &[u8]| {
        if let Err(error) = processes::append(&process, bytes) {
            tracing::warn!(%error, "background process output could not be saved");
        }
    };
    // A background process never receives a secret, but it can print a file a command left one in.
    let mut scrubber = OutputScrubber::new(scrub);
    let mut buffer = [0_u8; 8192];
    loop {
        match pipe.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => match &mut scrubber {
                Some(scrubber) => save(&scrubber.push(&buffer[..count])),
                None => save(&buffer[..count]),
            },
        }
    }
    if let Some(scrubber) = &mut scrubber {
        save(&scrubber.finish());
    }
}

fn process_lock(process: &Process) -> std::sync::MutexGuard<'_, Option<i32>> {
    lock(&process.exit)
}

/// Record a background process's end once: the flag, the journal and the UI. The model reads the
/// journal record at its next request (`processes::deliver_ended`), so it never has to poll.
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
            "command": process.command,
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
    scrub: Vec<Vec<u8>>,
) -> (Option<i32>, Vec<String>) {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cleanup = Vec::new();
    let out = tokio::spawn(drain_into(stdout, Arc::clone(&process), scrub.clone()));
    let err = tokio::spawn(drain_into(stderr, Arc::clone(&process), scrub));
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
                let what = if sandbox.contained() {
                    "sandboxed process"
                } else {
                    "process"
                };
                let cleanup = close_sandbox(sandbox).await;
                return Err(with_cleanup(
                    format!("The {what} could not start: {error}"),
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
        let scrub = command.scrub.clone();
        tokio::spawn(async move {
            let (exit, cleanup) =
                watch_background(child, kill, Arc::clone(&monitor), stdout, stderr, scrub).await;
            let mut cleanup = cleanup;
            cleanup.extend(close_sandbox(sandbox).await);
            finish_background(&monitor, exit, cleanup, emitter, notify);
        });
    }
    #[cfg(not(windows))]
    {
        let (emitter, notify) = (emitter, notify);
        let monitor = Arc::clone(&process);
        let scrub = command.scrub.clone();
        tokio::spawn(async move {
            let (exit, cleanup) =
                watch_background(child, kill, Arc::clone(&monitor), stdout, stderr, scrub).await;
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
    /// A pipe that hands over some text and then breaks.
    struct BreakingPipe(Option<&'static [u8]>);
    impl AsyncRead for BreakingPipe {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            buffer: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(match self.0.take() {
                Some(text) => {
                    buffer.put_slice(text);
                    Ok(())
                }
                None => Err(std::io::Error::other("the pipe broke")),
            })
        }
    }
    /// A command that never ends, however it is told to.
    struct Unending {
        stdout: Option<Box<dyn AsyncRead + Unpin + Send>>,
        stderr: Option<Box<dyn AsyncRead + Unpin + Send>>,
        poll: Result<(), &'static str>,
    }
    impl CommandChild for Unending {
        fn poll_exit(&mut self) -> Result<Exit, String> {
            self.poll.map(|()| Exit::Running).map_err(str::to_owned)
        }
        fn take_stdout(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
            self.stdout.take()
        }
        fn take_stderr(&mut self) -> Option<Box<dyn AsyncRead + Unpin + Send>> {
            self.stderr.take()
        }
        #[cfg(unix)]
        fn pid(&self) -> u32 {
            0
        }
        #[cfg(unix)]
        fn mark_exited(&self) {}
    }
    fn silent() -> Option<Box<dyn AsyncRead + Unpin + Send>> {
        Some(Box::new(tokio::io::empty()))
    }
    async fn run_fake(child: Unending, timeout_ms: u64) -> Value {
        let directory = tempfile::tempdir().unwrap();
        let (_, context) = emitting_context(directory.path(), &directory.path().join("output"));
        let (out_file, stdout_path) = super::output_file(&context, "stdout.txt").unwrap();
        let (err_file, stderr_path) = super::output_file(&context, "stderr.txt").unwrap();
        let mut cleanup = Vec::new();
        run_child(
            child,
            KillOnDrop(crate::cli::process_tree::KillHandle::nobody(4242)),
            &context,
            timeout_ms,
            CaptureTargets {
                out_file,
                stdout_path,
                err_file,
                stderr_path,
                scrub: Vec::new(),
            },
            false,
            &mut cleanup,
        )
        .await
        .expect("a command that started always comes back as a result")
    }

    #[tokio::test]
    async fn a_broken_pipe_returns_what_arrived_before_it() {
        let value = run_fake(
            Unending {
                stdout: Some(Box::new(BreakingPipe(Some(b"read so far\n")))),
                stderr: silent(),
                poll: Ok(()),
            },
            60_000,
        )
        .await;
        assert_eq!(value["stdout"], "read so far\n", "{value}");
        assert_eq!(value["outputIncomplete"], true);
        assert_eq!(value["termination"], "capture_failed");
        assert_eq!(value["inspectionRequired"], true);
        let notice = value["notice"].as_str().unwrap();
        assert!(
            notice.contains("Reading this command's output failed"),
            "{notice}"
        );
        assert!(notice.contains("the pipe broke"), "{notice}");
        assert!(!notice.contains("COMMAND_UNCERTAIN"), "{notice}");
    }

    #[tokio::test]
    async fn a_stopped_command_that_does_not_end_is_a_result_with_its_process_id() {
        let value = run_fake(
            Unending {
                stdout: silent(),
                stderr: silent(),
                poll: Ok(()),
            },
            1,
        )
        .await;
        assert_eq!(value["termination"], "timed_out", "{value}");
        assert_eq!(value["mayStillBeRunning"], true);
        assert_eq!(value["processId"], 4242);
        assert_eq!(value["inspectionRequired"], true);
        assert!(value["exitCode"].is_null());
        let notice = value["notice"].as_str().unwrap();
        assert!(
            notice.contains("may still be running as process 4242"),
            "{notice}"
        );
    }

    #[tokio::test]
    async fn a_command_that_cannot_be_asked_whether_it_ended_is_a_result() {
        let value = run_fake(
            Unending {
                stdout: silent(),
                stderr: silent(),
                poll: Err("the handle is gone"),
            },
            60_000,
        )
        .await;
        assert_eq!(value["termination"], "wait_failed", "{value}");
        assert_eq!(value["inspectionRequired"], true);
        assert!(value["notice"]
            .as_str()
            .unwrap()
            .contains("the handle is gone"));
    }

    #[tokio::test]
    async fn a_command_without_output_pipes_is_a_result() {
        let value = run_fake(
            Unending {
                stdout: None,
                stderr: None,
                poll: Ok(()),
            },
            60_000,
        )
        .await;
        assert_eq!(value["termination"], "capture_failed", "{value}");
        assert_eq!(value["outputIncomplete"], true);
        assert_eq!(value["inspectionRequired"], true);
    }

    #[tokio::test]
    async fn native_command_completed_capture_is_not_polled_again_when_other_pipe_times_out() {
        let stdout = tokio::spawn(async { Ok(()) });
        let stderr = tokio::spawn(async { std::future::pending::<Result<(), String>>().await });
        let result = finish_captures(
            stdout,
            stderr,
            Duration::from_millis(10),
            std::path::Path::new("stdout"),
            std::path::Path::new("stderr"),
        )
        .await;
        assert!(result.err().unwrap().starts_with(PIPES_OPEN));
    }

    fn kept(bytes: &[u8]) -> KeptOutput {
        let mut kept = KeptOutput::default();
        for chunk in bytes.chunks(8192) {
            kept.push(chunk);
        }
        kept
    }

    #[test]
    fn short_output_reaches_the_model_whole_and_clean() {
        let path = Path::new("stdout.txt");
        let output = kept(b"\x1b[32mok\x1b[0m\nline two\n");
        assert!(!output.truncated());
        assert_eq!(output.model_text("stdout", path), "ok\nline two\n");
        // Exactly what fits in the head and the tail is not cut either.
        let fits = vec![b'x'; MODEL_HEAD + MODEL_TAIL];
        let output = kept(&fits);
        assert!(!output.truncated());
        assert_eq!(output.model_text("stdout", path).len(), fits.len());
    }

    /// The end of a long build is where its error is.
    #[test]
    fn long_output_keeps_its_start_and_its_end_and_says_what_is_missing_and_where() {
        let mut text = String::from("compiling first crate\n");
        for index in 0..20_000 {
            text.push_str(&format!("line {index} of noise\n"));
        }
        text.push_str("error[E0308]: mismatched types\n");
        let output = kept(text.as_bytes());
        assert!(output.truncated());
        assert_eq!(output.bytes, text.len() as u64);
        let path = Path::new("/saved/stdout.txt");
        let model = output.model_text("stdout", path);
        assert!(model.starts_with("compiling first crate\n"), "{model}");
        assert!(
            model.ends_with("error[E0308]: mismatched types\n"),
            "{model}"
        );
        assert!(model.contains("/saved/stdout.txt") || model.contains("\\saved\\stdout.txt"));
        assert!(model.contains("bytes of stdout left out here"), "{model}");
        assert!(model.len() <= MODEL_OUTPUT / 2, "{}", model.len());

        // The marker's count and what is shown add up to the whole stream.
        let count: u64 = model
            .split("[... ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|digits| digits.parse().ok())
            .unwrap();
        assert!(count > 0 && count < text.len() as u64);
        let tail_kept = model.split(" ...]\n\n").nth(1).unwrap().len() as u64;
        let head_kept = model.split("\n\n[... ").next().unwrap().len() as u64;
        assert_eq!(count + head_kept + tail_kept, text.len() as u64);

        // Bytes that are not text cannot grow past the limit when they are decoded.
        let binary = kept(&vec![0xFF_u8; 100_000]);
        let model = binary.model_text("stdout", path);
        assert!(model.len() <= MODEL_OUTPUT / 2, "{}", model.len());
    }

    #[test]
    fn the_cut_never_opens_on_half_a_character_or_half_an_escape_sequence() {
        let mut bytes = vec![b'a'; MODEL_HEAD];
        bytes.extend(std::iter::repeat_n(b'b', 64 * 1024));
        // The tail starts one byte into a two-byte character.
        let mut tail = vec![0xA9_u8];
        tail.extend(std::iter::repeat_n(b'c', MODEL_TAIL - 1));
        bytes.extend_from_slice(&tail);
        let model = kept(&bytes).model_text("stdout", Path::new("s"));
        assert!(!model.contains('\u{fffd}'), "{model}");

        // Cut inside an escape sequence, with a line starting soon after.
        let mut bytes = vec![b'a'; MODEL_HEAD];
        bytes.extend(std::iter::repeat_n(b'b', 64 * 1024));
        let mut tail = b"1;31mhalf\nwhole line\n".to_vec();
        tail.extend(std::iter::repeat_n(b'c', MODEL_TAIL - tail.len()));
        bytes.extend_from_slice(&tail);
        let model = kept(&bytes).model_text("stdout", Path::new("s"));
        assert!(!model.contains("31m"), "{model}");
        assert!(model.contains("\n\nwhole line\n"), "{model}");

        // D2: a Windows program's own messages in the machine's OEM page (CP857 on Turkish Windows)
        // are read in it, not as UTF-8 with every letter outside ASCII lost.
        let oem = kept(b"Eri\xfeim engellendi.\r\n").model_text("stdout", Path::new("s"));
        if cfg!(windows) {
            assert!(!oem.contains('\u{fffd}'), "{oem}");
        }
        assert!(
            oem.starts_with("Eri") && oem.contains("im engellendi."),
            "{oem}"
        );
        assert_eq!(bounded_end("aé", 2), "é");
        assert_eq!(bounded_end("aé", 1), "");
        assert_eq!(bounded_end("ab", 9), "ab");
    }

    #[test]
    fn a_saved_copy_that_failed_is_named_as_incomplete() {
        let mut output = kept(&vec![b'x'; 100_000]);
        output.save_error = Some("no space left".into());
        let model = output.model_text("stderr", Path::new("stderr.txt"));
        assert!(
            model.contains("is incomplete because of an error: no space left"),
            "{model}"
        );
        assert!(!model.contains("complete original output"), "{model}");
    }

    fn live_output() -> (Arc<Mutex<Vec<Value>>>, LiveOutput) {
        let frames: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = frames.clone();
        let emit: JournalEmitter = Arc::new(move |event| {
            lock(&sink).push(event);
            Ok(())
        });
        (frames, LiveOutput::new(emit, "call".into()))
    }

    fn live_text(frames: &[Value]) -> String {
        frames
            .iter()
            .map(|frame| frame["text"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn live_frames_name_the_call_and_stream_and_take_turns_at_one_a_tick() {
        let (frames, live) = live_output();
        live.push(0, b"out");
        live.push(1, b"err");
        live.tick();
        assert_eq!(lock(&frames).len(), 1, "one frame a tick");
        live.tick();
        let sent = lock(&frames).clone();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["type"], "tool_output_delta");
        assert_eq!(sent[0]["toolCallId"], "call");
        assert_eq!(sent[0]["stream"], "stdout");
        assert_eq!(sent[0]["text"], "out");
        assert_eq!(sent[1]["stream"], "stderr");
        assert_eq!(sent[1]["text"], "err");
        assert!(sent[0].get("skippedBytes").is_none());
        live.tick();
        assert_eq!(lock(&frames).len(), 2, "nothing waited, nothing is sent");
    }

    #[test]
    fn live_frames_have_no_escape_codes_even_when_one_is_cut_between_frames() {
        let (frames, live) = live_output();
        live.push(0, b"a\x1b[3");
        live.tick();
        live.push(0, b"1mb\xE2\x82");
        live.tick();
        live.push(0, b"\xAC");
        live.tick();
        assert_eq!(live_text(&lock(&frames)), "ab€");
    }

    #[test]
    fn live_output_is_bounded_per_frame_and_says_what_it_skipped() {
        let (frames, live) = live_output();
        for _ in 0..4 {
            live.push(0, &[b'x'; 8192]);
        }
        live.tick();
        let sent = lock(&frames).clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["text"].as_str().unwrap().len(), LIVE_FRAME);
        assert_eq!(sent[0]["skippedBytes"], 3 * 8192);
    }

    #[test]
    fn a_command_past_its_live_budget_only_shows_that_it_is_alive() {
        let (frames, live) = live_output();
        let mut ticks = 0;
        while lock(&live.state).sent < LIVE_BUDGET {
            live.push(0, &[b'x'; 8192]);
            live.tick();
            ticks += 1;
            assert!(ticks < 1000);
        }
        lock(&frames).clear();
        // Far more than a 30-minute command could write in frames.
        for _ in 0..LIVE_LATE_TICKS * 3 {
            live.push(0, &[b'y'; 8192]);
            live.tick();
        }
        let sent = lock(&frames).clone();
        assert_eq!(sent.len(), 3);
        assert!(sent
            .iter()
            .all(|frame| frame["text"].as_str().unwrap().len() <= LIVE_LATE_FRAME));
    }

    #[test]
    fn the_last_frame_goes_out_before_the_result_and_nothing_after_it() {
        let (frames, live) = live_output();
        live.push(0, b"tail\xE2\x82");
        live.push(1, b"problem");
        live.finish();
        let sent = lock(&frames).clone();
        assert_eq!(sent.len(), 2);
        assert!(sent[0]["text"].as_str().unwrap().starts_with("tail"));
        assert_eq!(sent[1]["text"], "problem");
        live.push(0, b"late");
        live.tick();
        live.finish();
        assert_eq!(lock(&frames).len(), 2);
    }

    #[test]
    fn a_frame_that_cannot_be_recorded_stops_the_frames_and_nothing_else() {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = calls.clone();
        let emit: JournalEmitter = Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Err("the disk is full".into())
        });
        let live = LiveOutput::new(emit, "call".into());
        live.push(0, b"one");
        live.tick();
        live.push(0, b"two");
        live.tick();
        live.finish();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn emitting_context(workspace: &Path, output: &Path) -> (Arc<Mutex<Vec<Value>>>, ToolContext) {
        let frames: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = frames.clone();
        let context = ToolContext {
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
            data_dir: None,
            touched_dirs: Arc::new(Mutex::new(std::collections::HashSet::new())),
            read_files: None,
            checkpoint: None,
            processes: None,
            journal_emitter: Some(Arc::new(move |event| {
                lock(&sink).push(event);
                Ok(())
            })),
            on_process_change: None,
            web_search: None,
            code_search: None,
            force_card: false,
            formatter: None,
            command_sandbox: true,
        };
        (frames, context)
    }

    /// The whole path on a real shell: output arrives while the command runs, the model's copy has no
    /// escape codes, and the saved file has the original bytes.
    #[tokio::test]
    async fn a_running_command_streams_its_output_and_saves_the_original_bytes() {
        let fixture = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(fixture.path()).unwrap();
        #[cfg(windows)]
        let root = crate::native::sandbox::plain_canonical(root);
        let (frames, context) = emitting_context(&root, output.path());
        let script = if cfg!(windows) {
            "$e=[string][char]27; [Console]::Out.Write($e+'[31mfirst'+$e+'[0m'); Start-Sleep -Milliseconds 1200; [Console]::Out.Write('second'); [Console]::Error.Write('oops')"
        } else {
            "printf '\\033[31mfirst\\033[0m'; sleep 1; printf second; printf oops >&2"
        };
        let roots = std::slice::from_ref(&root);
        let command = prepare(&context, roots, &json!({"command": script})).unwrap();
        let result = execute(&context, roots, command).await.unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        assert_eq!(result["stdout"], "firstsecond", "{result}");
        assert_eq!(result["stderr"], "oops", "{result}");

        let sent = lock(&frames).clone();
        // The first part was on its way while the command still had the second part to write.
        assert_eq!(sent[0]["text"], "first", "{sent:?}");
        let stdout: String = sent
            .iter()
            .filter(|frame| frame["stream"] == "stdout")
            .map(|frame| frame["text"].as_str().unwrap())
            .collect();
        assert_eq!(stdout, "firstsecond", "{sent:?}");
        let saved = std::fs::read(result["stdoutPath"].as_str().unwrap()).unwrap();
        assert!(saved.starts_with(b"\x1b[31mfirst\x1b[0m"), "{saved:?}");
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

    // B2: PowerShell ends a single-quoted string at `’` too. Only `'` was doubled, so a command
    // with `’` failed to parse, and a folder named with `’` turned the rest of its name into code.
    #[cfg(windows)]
    #[test]
    fn a_typographic_quote_in_the_command_or_the_folder_stays_text() {
        let fixture = tempfile::tempdir().unwrap();
        let output = run_powershell(&powershell_command(
            fixture.path(),
            "Write-Output \"user\u{2019}s fix\"; Write-Output 'it\u{2019}\u{2019}s'",
        ));
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
        // The console's code page may print `’` as `'`: what matters is that the script parsed
        // and its strings came out whole.
        let shown = stdout.replace('\u{2019}', "'");
        assert!(shown.contains("user's fix"), "{stdout}{stderr}");
        assert!(shown.contains("it's"), "{stdout}{stderr}");

        // Before, the `’` ended the drive root's string and the bootstrap did not even parse.
        let workspace = fixture
            .path()
            .join("a\u{2019}; Write-Output INJECTED; \u{2019}b");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(workspace.join("inside.txt"), "x").unwrap();
        let output = run_powershell(&powershell_command(
            &workspace,
            "Get-Content -LiteralPath 'inside.txt'",
        ));
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
        assert_eq!(stdout.trim(), "x", "{stdout}{stderr}");
        assert!(!stdout.contains("INJECTED"), "{stdout}{stderr}");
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
            data_dir: None,
            touched_dirs: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            read_files: None,
            checkpoint: None,
            processes: None,
            journal_emitter: None,
            on_process_change: None,
            web_search: None,
            code_search: None,
            force_card: false,
            formatter: None,
            command_sandbox: true,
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
        without.remove(GIT_OPTIONAL_LOCKS);
        assert_eq!(env_digest(&without), prepared.environment_sha256);
    }

    #[test]
    fn git_optional_locks_are_off_app_owned_and_outside_the_environment_digest() {
        assert_eq!(
            with_git_optional_locks_off(Env::new()).get(GIT_OPTIONAL_LOCKS),
            Some("0")
        );
        // A value the user selected wins.
        let chosen = Env::new().with(GIT_OPTIONAL_LOCKS, "1");
        assert_eq!(
            with_git_optional_locks_off(chosen).get(GIT_OPTIONAL_LOCKS),
            Some("1")
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_prepared_command_has_git_optional_locks_off_outside_the_environment_digest() {
        let fixture = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let root =
            crate::native::sandbox::plain_canonical(std::fs::canonicalize(fixture.path()).unwrap());
        let context = sandbox_context(&root, output.path());
        let prepared = prepare(&context, &[root], &json!({"command": "git status"})).unwrap();
        assert_eq!(prepared.env.get(GIT_OPTIONAL_LOCKS), Some("0"));
        // The card names only the user's variables, never the app-owned switch.
        assert!(!prepared
            .environment_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(GIT_OPTIONAL_LOCKS)));
        // An unchanged command keeps its exact grant and rule identity.
        let mut without = prepared.env.clone();
        without.remove(GIT_OPTIONAL_LOCKS);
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

    /// Git Bash, where Git for Windows is installed: `shell: "bash"` runs the command with Git's
    /// bash in the approved folder, its Unix tools on the PATH, while the sandbox is off; with the
    /// sandbox on it is refused before the card, because it cannot start in the AppContainer.
    #[cfg(windows)]
    #[tokio::test]
    async fn git_bash_runs_a_command_in_the_approved_folder() {
        assert!(trusted_shell("zsh", &[]).is_err());
        if git_bash().is_none() {
            assert!(trusted_shell("bash", &[]).is_err());
            return;
        }
        let fixture = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let root =
            crate::native::sandbox::plain_canonical(std::fs::canonicalize(fixture.path()).unwrap());
        std::fs::write(root.join("probe.txt"), "from the project\n").unwrap();
        let mut context = sandbox_context(&root, output.path());
        let roots = std::slice::from_ref(&root);
        let args =
            json!({"command": "cat probe.txt && echo 'two words' | tr a-z A-Z", "shell": "bash"});
        assert_eq!(
            prepare(&context, roots, &args).err().as_deref(),
            Some(GIT_BASH_SANDBOXED)
        );

        context.command_sandbox = false;
        let command = prepare(&context, roots, &args).unwrap();
        let result = execute(&context, roots, command).await.unwrap();
        let stdout = result["stdout"].as_str().unwrap_or_default();
        assert_eq!(result["exitCode"], 0, "{result}");
        assert!(
            stdout.contains("from the project") && stdout.contains("TWO WORDS"),
            "{result}"
        );
    }

    // B5: `cmd.exe` looks in its working folder first, so `git` in a repository that carries a
    // `git.cmd` ran that file. A program in the project still runs when named as `.\name`.
    #[cfg(windows)]
    #[tokio::test]
    async fn cmd_never_finds_a_bare_name_in_the_project() {
        for sandboxed in [false, true] {
            let fixture = tempfile::tempdir().unwrap();
            let output = tempfile::tempdir().unwrap();
            let root = crate::native::sandbox::plain_canonical(
                std::fs::canonicalize(fixture.path()).unwrap(),
            );
            std::fs::write(root.join("aibprobe.cmd"), "@echo HIJACKED\r\n").unwrap();
            let mut context = sandbox_context(&root, output.path());
            context.command_sandbox = sandboxed;
            let roots = std::slice::from_ref(&root);
            let bare = prepare(
                &context,
                roots,
                &json!({"command": "aibprobe", "shell": "cmd"}),
            )
            .unwrap();
            let result = execute(&context, roots, bare).await.unwrap();
            assert!(
                !result["stdout"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("HIJACKED"),
                "sandboxed {sandboxed}: {result}"
            );
            let named = prepare(
                &context,
                roots,
                &json!({"command": ".\\aibprobe", "shell": "cmd"}),
            )
            .unwrap();
            let result = execute(&context, roots, named).await.unwrap();
            assert!(
                result["stdout"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("HIJACKED"),
                "sandboxed {sandboxed}: {result}"
            );
        }
    }

    /// The sandbox turned off in Settings: the card says so, the network checkbox adds nothing, and
    /// the command reads a folder no grant names and resolves its own working directory, which
    /// git could not do from inside the container on some machines.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_command_with_the_sandbox_off_has_the_users_own_access() {
        let fixture = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("note.txt"), "outside-ok").unwrap();
        let output = tempfile::tempdir().unwrap();
        let root =
            crate::native::sandbox::plain_canonical(std::fs::canonicalize(fixture.path()).unwrap());
        let mut context = sandbox_context(&root, output.path());
        context.command_sandbox = false;
        let roots = std::slice::from_ref(&root);
        let script = format!(
            "Get-Content -LiteralPath '{}'; (Get-Location).ProviderPath",
            outside.path().join("note.txt").display()
        );
        let mut command = prepare(&context, roots, &json!({ "command": script })).unwrap();
        assert_eq!(
            command.summary()["sandbox"]["mode"],
            crate::native::sandbox::MODE_OFF
        );
        command.allow_network();
        assert!(
            !command.network,
            "there is no container to add a capability to"
        );
        assert_eq!(command.summary()["sandbox"]["network"], "not isolated");
        let result = execute(&context, roots, command).await.unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        let stdout = result["stdout"].as_str().unwrap_or_default();
        assert!(stdout.contains("outside-ok"), "{result}");
        assert!(
            stdout.contains(&*root.to_string_lossy()),
            "the real working directory: {result}"
        );
    }
}
