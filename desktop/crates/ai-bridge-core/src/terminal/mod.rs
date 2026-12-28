//! The user's own terminals: a real PTY shell per tab, in the project folder.
//!
//! This is the user typing on their own machine, not an agent tool: the shell is
//! not sandboxed and the model never sees it. One window owns its terminals; the
//! window closing (its connection going away) and the app quitting end them.
//!
//! Output is batched: the PTY reader pushes text into a buffer and one thread per
//! terminal sends it to that window at most every [`FLUSH_INTERVAL`], in chunks
//! of at most [`MAX_PUSH`] bytes. A program that prints in a tight loop therefore
//! cannot turn every read into an IPC message.

pub mod programs;

use crate::mcp::pty::{PortablePtyModule, PtyArgs, PtyModule, PtyProcess, PtySpawnOptions};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// How often a terminal's buffered output is flushed to its window.
const FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
/// The largest single output message.
const MAX_PUSH: usize = 64 * 1024;
/// Shells one window may have running, of all its projects together. One that ended does not count.
pub const MAX_PER_WINDOW: usize = 16;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Terminal {
    connection: String,
    process: Arc<dyn PtyProcess>,
    batch: Arc<Batch>,
    exited: Arc<Mutex<Option<i32>>>,
    /// It runs one command of the user's and ends with it.
    runs_command: bool,
}

/// The text waiting to be sent, and whether the shell ended.
#[derive(Default)]
struct Batch {
    text: Mutex<String>,
    closed: AtomicBool,
}

impl Batch {
    fn push(&self, text: &str) {
        lock(&self.text).push_str(text);
    }

    /// Take at most `limit` bytes, cut back to a character boundary.
    fn take(&self, limit: usize) -> Option<String> {
        let mut text = lock(&self.text);
        if text.is_empty() {
            return None;
        }
        let mut end = text.len().min(limit);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Some(text.drain(..end).collect())
    }
}

pub struct Terminals {
    module: Arc<dyn PtyModule>,
    sink: Arc<dyn Sink>,
    terminals: Mutex<HashMap<String, Terminal>>,
}

impl Terminals {
    pub fn new(sink: Arc<dyn Sink>) -> Self {
        Self::with_module(sink, Arc::new(PortablePtyModule))
    }

    /// A terminal facility other than the real one (tests).
    pub fn with_module(sink: Arc<dyn Sink>, module: Arc<dyn PtyModule>) -> Self {
        Self {
            module,
            sink,
            terminals: Mutex::new(HashMap::new()),
        }
    }

    /// Open one shell in `working_dir` for `connection`. With `command` the shell runs that one line
    /// of the user's and ends with its exit code, instead of waiting for them to type.
    pub fn open(
        &self,
        connection: &str,
        working_dir: &str,
        shell_setting: Option<&str>,
        command: Option<&str>,
        cols: u16,
        rows: u16,
    ) -> Result<Value, String> {
        // The shell must be started in a path it prints and accepts: `std::fs::canonicalize`
        // returns the verbatim `\\?\` form on Windows, which PowerShell displays as
        // `Microsoft.PowerShell.Core\FileSystem::\\?\C:\...`. This is the repository's one
        // canonical spelling (`\\?\C:\x` → `C:\x`, `\\?\UNC\server\share` → `\\server\share`).
        let cwd = crate::native::sandbox::plain_canonical(
            std::fs::canonicalize(working_dir).map_err(|e| format!("Invalid folder: {e}"))?,
        );
        if !cwd.is_dir() {
            return Err("Invalid folder: not a directory".into());
        }
        {
            let terminals = lock(&self.terminals);
            if terminals
                .values()
                .filter(|terminal| {
                    terminal.connection == connection && lock(&terminal.exited).is_none()
                })
                .count()
                >= MAX_PER_WINDOW
            {
                return Err(format!(
                    "At most {MAX_PER_WINDOW} running terminals per window"
                ));
            }
        }
        let (program, args) = match command {
            Some(command) => shell_running(shell_setting, command)?,
            None => shell(shell_setting).map(|(program, args)| (program, PtyArgs::list(args)))?,
        };
        let process = self.module.spawn(
            &program,
            args,
            PtySpawnOptions {
                cols: cols.max(2),
                rows: rows.max(2),
                cwd: Some(cwd.to_string_lossy().into_owned()),
                // The user's own environment, exactly as this process has it.
                env: std::env::vars_os()
                    .map(|(key, value)| {
                        (
                            key.to_string_lossy().into_owned(),
                            value.to_string_lossy().into_owned(),
                        )
                    })
                    .collect(),
                // The panel's xterm receives the console's cursor query through the output push and
                // answers with the real position. Answering here too would send a second reply,
                // which the console reads as F3 and PSReadLine's CharacterSearch then eats the next
                // keystroke (the first character of the first command).
                answer_cursor_queries: false,
            },
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        let batch = Arc::new(Batch::default());
        let exited = Arc::new(Mutex::new(None));
        {
            let batch = Arc::clone(&batch);
            let _ = process.on_data(Arc::new(move |text| batch.push(&text)));
        }
        {
            let batch = Arc::clone(&batch);
            let exited = Arc::clone(&exited);
            let _ = process.on_exit(Arc::new(move |code| {
                *lock(&exited) = Some(code);
                batch.closed.store(true, Ordering::SeqCst);
            }));
        }
        let terminal = Terminal {
            connection: connection.to_owned(),
            process,
            batch,
            exited,
            runs_command: command.is_some(),
        };
        spawn_flusher(
            Arc::clone(&self.sink),
            connection.to_owned(),
            id.clone(),
            terminal.batch.clone(),
            terminal.exited.clone(),
        );
        lock(&self.terminals).insert(id.clone(), terminal);
        Ok(json!({
            "id": id,
            "shell": program,
            "title": title_of(Path::new(working_dir), &cwd),
        }))
    }

    /// Type into one of this window's terminals.
    pub fn write(&self, connection: &str, id: &str, data: &str) -> Result<(), String> {
        if data.len() > 1024 * 1024 {
            return Err("Terminal input is too large".into());
        }
        let process = {
            let terminals = lock(&self.terminals);
            let terminal = terminals
                .get(id)
                .filter(|terminal| terminal.connection == connection)
                .ok_or("No such terminal in this window")?;
            Arc::clone(&terminal.process)
        };
        process.write(data)
    }

    pub fn resize(&self, connection: &str, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let process = {
            let terminals = lock(&self.terminals);
            let terminal = terminals
                .get(id)
                .filter(|terminal| terminal.connection == connection)
                .ok_or("No such terminal in this window")?;
            Arc::clone(&terminal.process)
        };
        process.resize(cols.max(2), rows.max(2))
    }

    pub fn close(&self, connection: &str, id: &str) -> bool {
        let terminal = {
            let mut terminals = lock(&self.terminals);
            match terminals.get(id) {
                Some(terminal) if terminal.connection == connection => terminals.remove(id),
                _ => None,
            }
        };
        match terminal {
            Some(terminal) => {
                terminal.process.kill();
                terminal.batch.closed.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// A window went away: every terminal it owned ends with it.
    pub fn close_connection(&self, connection: &str) {
        let owned: Vec<Terminal> = {
            let mut terminals = lock(&self.terminals);
            let ids: Vec<String> = terminals
                .iter()
                .filter(|(_, terminal)| terminal.connection == connection)
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| terminals.remove(&id))
                .collect()
        };
        for terminal in owned {
            terminal.process.kill();
            terminal.batch.closed.store(true, Ordering::SeqCst);
        }
    }

    /// The process ids of the shells that have not ended, of every window (the automatic update
    /// install looks for programs running in them: [`programs::running_in`]).
    pub fn shell_pids(&self) -> Vec<u32> {
        lock(&self.terminals)
            .values()
            .filter(|terminal| lock(&terminal.exited).is_none())
            .map(|terminal| terminal.process.pid())
            .filter(|pid| *pid != 0)
            .collect()
    }

    /// Whether a command the user started is still running, of any window. It counts whatever it is:
    /// a shell may have replaced itself with the program, or run a script of its own.
    pub fn runs_command(&self) -> bool {
        lock(&self.terminals)
            .values()
            .any(|terminal| terminal.runs_command && lock(&terminal.exited).is_none())
    }

    /// The app is quitting: no shell outlives it.
    pub fn shutdown(&self) {
        let all: Vec<Terminal> = {
            let mut terminals = lock(&self.terminals);
            terminals.drain().map(|(_, terminal)| terminal).collect()
        };
        for terminal in all {
            terminal.process.kill();
            terminal.batch.closed.store(true, Ordering::SeqCst);
        }
    }
}

fn spawn_flusher(
    sink: Arc<dyn Sink>,
    connection: String,
    id: String,
    batch: Arc<Batch>,
    exited: Arc<Mutex<Option<i32>>>,
) {
    let spawned = std::thread::Builder::new()
        .name("ai-bridge-terminal".into())
        .spawn(move || loop {
            std::thread::sleep(FLUSH_INTERVAL);
            let exit = *lock(&exited);
            while let Some(data) = batch.take(MAX_PUSH) {
                push(&sink, &connection, &id, data, exit);
            }
            // One last message carries the exit code, then the thread ends.
            if batch.closed.load(Ordering::SeqCst) {
                let rest = batch.take(MAX_PUSH).unwrap_or_default();
                push(&sink, &connection, &id, rest, exit);
                break;
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "terminal output thread could not start");
    }
}

fn push(sink: &Arc<dyn Sink>, connection: &str, id: &str, data: String, exit: Option<i32>) {
    let mut payload = Map::new();
    payload.insert("terminalId".into(), json!(id));
    payload.insert("data".into(), json!(data));
    payload.insert(
        "exitCode".into(),
        exit.map_or(Value::Null, |code| json!(code)),
    );
    if let Err(error) = sink.send_to(
        connection,
        Envelope::to_connection(MessageType::TERMINAL_OUTPUT, payload, None),
    ) {
        // Normal for the last flush of a window that just closed.
        tracing::debug!(%error, "terminal output could not be delivered");
    }
}

/// The shell to start: the configured program, else this platform's own.
fn shell(setting: Option<&str>) -> Result<(String, Vec<String>), String> {
    if let Some(configured) = setting.map(str::trim).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(configured);
        if !path.is_absolute() || !path.is_file() {
            return Err(
                "terminalShell must be the absolute path of an installed shell program".into(),
            );
        }
        return Ok((path.to_string_lossy().into_owned(), Vec::new()));
    }
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from);
        if let Some(root) = root {
            let powershell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
            if powershell.is_file() {
                return Ok((
                    powershell.to_string_lossy().into_owned(),
                    vec!["-NoLogo".into()],
                ));
            }
        }
        let cmd = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
        Ok((cmd, Vec::new()))
    }
    #[cfg(not(windows))]
    {
        Ok((
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()),
            Vec::new(),
        ))
    }
}

/// How a shell is given one line to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellKind {
    Cmd,
    PowerShell,
    Posix,
}

fn shell_kind(program: &str) -> Option<ShellKind> {
    let name = Path::new(program).file_stem()?.to_str()?.to_lowercase();
    Some(match name.as_str() {
        "cmd" => ShellKind::Cmd,
        "powershell" | "pwsh" => ShellKind::PowerShell,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => ShellKind::Posix,
        _ => return None,
    })
}

/// The program and arguments that run one command line and end with its exit code.
///
/// The configured shell runs it when it is one whose option for that is known. Otherwise Windows
/// uses `cmd.exe`, not the PowerShell an interactive terminal starts: Windows PowerShell finds
/// `npm.ps1` before `npm.cmd` and its default policy refuses scripts, and it does not know `&&`.
fn shell_running(setting: Option<&str>, command: &str) -> Result<(String, PtyArgs), String> {
    let configured = setting.map(str::trim).filter(|value| !value.is_empty());
    let known = match configured {
        Some(_) => {
            let (program, _) = shell(configured)?;
            shell_kind(&program).map(|kind| (program, kind))
        }
        None => None,
    };
    let (program, kind) = known.unwrap_or_else(|| {
        if cfg!(windows) {
            let cmd = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
            (cmd, ShellKind::Cmd)
        } else {
            std::env::var("SHELL")
                .ok()
                .filter(|shell| shell_kind(shell) == Some(ShellKind::Posix))
                .map_or(("/bin/sh".into(), ShellKind::Posix), |shell| {
                    (shell, ShellKind::Posix)
                })
        }
    });
    Ok((program, run_args(kind, command)))
}

fn run_args(kind: ShellKind, command: &str) -> PtyArgs {
    let list = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    match kind {
        // A line with quotes must reach cmd unescaped (see `PtyArgs::verbatim_last`, whose outer
        // pair of quotes is taken off again). A line without them goes as an ordinary argument,
        // in which cmd still expands `%NAME%`.
        ShellKind::Cmd if command.contains('"') => PtyArgs {
            list: list(&["/d", "/s", "/c", &format!("\"{command}\"")]),
            verbatim_last: true,
        },
        ShellKind::Cmd => PtyArgs::list(list(&["/d", "/s", "/c", command])),
        // On a line of its own, so a comment at the end of the command does not swallow it.
        ShellKind::PowerShell => PtyArgs::list(list(&[
            "-NoLogo",
            "-Command",
            &format!("{command}\nexit $LASTEXITCODE"),
        ])),
        ShellKind::Posix => PtyArgs::list(list(&["-c", command])),
    }
}

fn title_of(working_dir: &Path, cwd: &Path) -> String {
    // A folder name is a title; nothing (a drive root) lets the panel use its own
    // translated label instead of an English word from here.
    cwd.file_name()
        .or_else(|| working_dir.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
