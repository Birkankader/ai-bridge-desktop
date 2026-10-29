//! `CliChild`: one running `claude` (or a stand-in that speaks its protocol), supervised.
//!
//! This is the generic spawn the session driver (R1a2, `claude-process.ts`) is built on. It owns
//! everything that is the same for every CLI start and nothing that is chat-specific (the argv of
//! a chat session belongs to the driver):
//!
//! * spawn with argv, a complete environment, a working directory and a `CLAUDE_CONFIG_DIR`,
//!   inside a Job Object (Windows) or its own process group (POSIX), see [`super::spawn`];
//! * an async stdin writer that writes one JSON line ([`CliStdin`]);
//! * the stdout lines as [`serde_json::Value`], each exactly as the CLI wrote it (original data
//!   preservation: nothing is renamed, filtered or re-modelled), with the backpressure of
//!   [`super::jsonl_stream`];
//! * the captured stderr, bounded ([`super::diagnostics::CliDiagnostics`]);
//! * the pid, ending the whole tree ([`CliChild::kill_tree`]), and the exit ([`CliChild::wait`]).
//!
//! Dropping a `CliChild` ends the process tree: a driver that forgets one cannot leak a `claude`.
//! The same holds when the app dies (the job handle closes) or exits ([`LiveChildren::kill_all`],
//! called from `Services::shutdown`).
//!
//! What Node did with events of the stdout stream that are not JSON: a blank line is skipped and a
//! line that does not parse is logged (rate limited) as "Non-JSON CLI output" and skipped. It is
//! the same here, so the receiver only ever sees parsed values.

use super::diagnostics::{now_ms, CliDiagnostics};
use super::env::Env;
use super::jsonl_stream::pump_lines;
use super::process_tree::KillHandle;
use super::registry::CliRegistry;
use super::spawn::{plan_launch, start};
use super::win_exec::LaunchRefused;
use serde_json::Value;
use std::any::Any;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, watch, Mutex as AsyncMutex};

/// Parsed stdout lines buffered between the pipe and the driver. When the driver is slower the
/// buffer fills and the pipe stops being read: the CLI is slowed down, memory does not grow.
const STDOUT_BUFFER_LINES: usize = 64;
/// After the process exits, how long its stdout/stderr pipes get to reach end of file. A
/// descendant that inherited the pipe can hold it open indefinitely; Node's `close` event waited
/// for it forever, which `runExecFile` bounded at five seconds.
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(5);
const STDERR_READ_BYTES: usize = 8 * 1024;

/// Why a CLI could not be started.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    /// An argument cannot be passed to `cmd.exe` intact (Windows launchers only).
    #[error("{0}")]
    Refused(#[from] LaunchRefused),
    /// The operating system refused: the binary is missing, not executable, the folder is gone...
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl SpawnError {
    /// The binary (or the working directory) does not exist.
    pub fn is_not_found(&self) -> bool {
        matches!(self, SpawnError::Io(e) if e.kind() == io::ErrorKind::NotFound)
    }
}

/// Bounds for a stdout that is read for a known short answer (the config probe): a line longer
/// than `max_line_bytes`, or more than `max_total_bytes` altogether, stops the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdoutLimits {
    pub max_line_bytes: usize,
    pub max_total_bytes: usize,
}

/// Everything needed to start a CLI.
pub struct SpawnSpec {
    /// The program: a resolved path, or a bare name (Windows then uses the `cmd /c` route).
    pub command: String,
    pub args: Vec<String>,
    /// The complete environment of the child. Nothing is inherited from the app.
    pub env: Env,
    pub cwd: Option<PathBuf>,
    /// Stop reading stdout beyond these bounds; `None` is unbounded, as a chat is.
    pub stdout_limits: Option<StdoutLimits>,
    /// Sensitive protocol children must never record stderr or malformed stdout text.
    pub private_diagnostics: bool,
    tracked_by: Option<LiveChildren>,
    registration: Option<Registration>,
    /// Kept alive until the process has exited, then dropped (the `--settings` file).
    hold: Vec<Box<dyn Any + Send>>,
    /// The child must not outlive this process (see [`SpawnSpec::die_with_parent`]).
    die_with_parent: bool,
}

/// A chat CLI's entry in the on-disk registry (see [`super::registry`]).
struct Registration {
    registry: Arc<CliRegistry>,
    session_id: String,
    working_dir: String,
}

impl SpawnSpec {
    pub fn new(command: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            command: command.into(),
            args,
            env: Env::new(),
            cwd: None,
            stdout_limits: None,
            private_diagnostics: false,
            tracked_by: None,
            registration: None,
            hold: Vec::new(),
            die_with_parent: false,
        }
    }

    pub fn env(mut self, env: Env) -> Self {
        self.env = env;
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// `CLAUDE_CONFIG_DIR` for the child: set when given, removed when `None` so the child does
    /// not inherit one from somewhere else. (Unset is not the same as `~/.claude`: the CLI keeps
    /// its global config in `~/.claude.json` only while it is unset.)
    pub fn claude_config_dir(mut self, dir: Option<&Path>) -> Self {
        match dir {
            Some(dir) => self
                .env
                .set("CLAUDE_CONFIG_DIR", dir.to_string_lossy().into_owned()),
            None => {
                self.env.remove("CLAUDE_CONFIG_DIR");
            }
        }
        self
    }

    pub fn stdout_limits(mut self, limits: StdoutLimits) -> Self {
        self.stdout_limits = Some(limits);
        self
    }

    /// The child gets `SIGKILL` from the kernel when this process dies, however it dies (Linux
    /// `PR_SET_PDEATHSIG`). For a child that runs in a process group of its own, which the group
    /// signals of an exit do not reach: the ACP bridge's agent. Elsewhere the Windows job object
    /// does the same, and macOS has no such call.
    ///
    /// The kernel counts the parent as the *thread* that started the child: call it from a thread
    /// that lives as long as the process (a worker of the runtime), never from a short-lived
    /// helper such as a `spawn_blocking` thread, whose end would end the child.
    pub fn die_with_parent(mut self) -> Self {
        self.die_with_parent = true;
        self
    }

    /// Keep `guard` alive until the process has exited (a [`super::LaunchSettingsFile`]).
    pub fn hold(mut self, guard: impl Any + Send) -> Self {
        self.hold.push(Box::new(guard));
        self
    }

    /// Have `live` track the child, so shutting the app down ends it.
    pub fn tracked_by(mut self, live: &LiveChildren) -> Self {
        self.tracked_by = Some(live.clone());
        self
    }

    /// Record the child in the on-disk registry as soon as it runs and forget it when it exits
    /// (`registerCliProcess` / `unregisterCliProcess`), so a later run can find it if this app
    /// dies hard. For the long-lived chat CLI only; short-lived commands do not register.
    pub fn registered(
        mut self,
        registry: &Arc<CliRegistry>,
        session_id: &str,
        working_dir: &str,
    ) -> Self {
        self.registration = Some(Registration {
            registry: Arc::clone(registry),
            session_id: session_id.to_owned(),
            working_dir: working_dir.to_owned(),
        });
        self
    }
}

/// How a CLI ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitInfo {
    /// The exit code; `None` when a signal ended it (POSIX).
    pub code: Option<i32>,
    /// The signal that ended it (POSIX).
    pub signal: Option<i32>,
    pub success: bool,
}

impl ExitInfo {
    fn from_status(status: &std::process::ExitStatus) -> Self {
        #[cfg(unix)]
        let signal = {
            use std::os::unix::process::ExitStatusExt;
            status.signal()
        };
        #[cfg(not(unix))]
        let signal = None;
        Self {
            code: status.code(),
            signal,
            success: status.success(),
        }
    }

    fn unknown() -> Self {
        Self {
            code: None,
            signal: None,
            success: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StdinError {
    /// stdin was closed, by [`CliStdin::close`] or because the CLI went away.
    #[error("the CLI's stdin is closed")]
    Closed,
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// The CLI's stdin: one JSON line per write. Clonable; the lines of concurrent writers are never
/// interleaved.
#[derive(Clone)]
pub struct CliStdin {
    inner: Arc<AsyncMutex<Option<ChildStdin>>>,
}

impl CliStdin {
    fn new(stdin: ChildStdin) -> Self {
        Self {
            inner: Arc::new(AsyncMutex::new(Some(stdin))),
        }
    }

    /// Write `value` as one compact JSON line (`JSON.stringify(value) + '\n'`).
    pub async fn write_json(&self, value: &Value) -> Result<(), StdinError> {
        let mut line = serde_json::to_string(value).map_err(io::Error::other)?;
        line.push('\n');
        self.write_raw(line.as_bytes()).await
    }

    /// Write `line` and a newline, as it is. For a message that is already serialized text.
    pub async fn write_line(&self, line: &str) -> Result<(), StdinError> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        self.write_raw(&bytes).await
    }

    async fn write_raw(&self, bytes: &[u8]) -> Result<(), StdinError> {
        let mut guard = self.inner.lock().await;
        let stdin = guard.as_mut().ok_or(StdinError::Closed)?;
        let result = async {
            stdin.write_all(bytes).await?;
            stdin.flush().await
        }
        .await;
        if let Err(error) = result {
            // A broken pipe means the CLI is gone; later writes should say "closed", not retry.
            *guard = None;
            return Err(StdinError::Io(error));
        }
        Ok(())
    }

    /// Close stdin (end of file for the CLI).
    pub async fn close(&self) {
        self.inner.lock().await.take();
    }

    pub async fn is_closed(&self) -> bool {
        self.inner.lock().await.is_none()
    }
}

/// The stdout of a CLI as parsed JSON values, in order.
pub struct CliStdout {
    rx: mpsc::Receiver<Value>,
}

impl CliStdout {
    /// The next event; `None` once the CLI's stdout has ended and every line has been delivered.
    pub async fn next(&mut self) -> Option<Value> {
        self.rx.recv().await
    }
}

/// Every CLI started through the app, so that exiting the app ends them all.
#[derive(Clone, Default)]
pub struct LiveChildren {
    inner: Arc<Mutex<HashMap<u32, KillHandle>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl LiveChildren {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert(&self, handle: KillHandle) {
        lock(&self.inner).insert(handle.pid(), handle);
    }

    fn remove(&self, pid: u32) {
        lock(&self.inner).remove(&pid);
    }

    pub fn len(&self) -> usize {
        lock(&self.inner).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn pids(&self) -> Vec<u32> {
        let mut pids: Vec<u32> = lock(&self.inner).keys().copied().collect();
        pids.sort_unstable();
        pids
    }

    /// End the tree of every live CLI now. Returns how many there were. Synchronous, so it can
    /// run from a shutdown hook.
    pub fn kill_all(&self) -> usize {
        let handles: Vec<KillHandle> = lock(&self.inner).values().cloned().collect();
        for handle in &handles {
            handle.kill_tree_force();
        }
        handles.len()
    }
}

pub struct CliChild {
    pid: u32,
    kill: KillHandle,
    stdin: Option<CliStdin>,
    stdout: Option<CliStdout>,
    diagnostics: Arc<Mutex<CliDiagnostics>>,
    exit: watch::Receiver<Option<ExitInfo>>,
    overflowed: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for CliChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliChild")
            .field("pid", &self.pid)
            .field("exit", &*self.exit.borrow())
            .finish()
    }
}

impl CliChild {
    /// Start the CLI. Must be called inside a Tokio runtime.
    ///
    /// The process is running (and, on Windows, already inside its job) when this returns.
    pub fn spawn(spec: SpawnSpec) -> Result<CliChild, SpawnError> {
        let SpawnSpec {
            command,
            args,
            env,
            cwd,
            stdout_limits,
            private_diagnostics,
            tracked_by,
            registration,
            hold,
            die_with_parent,
        } = spec;
        let plan = plan_launch(&command, &args, &env)?;
        let started = start(
            &plan,
            &env,
            cwd.as_deref(),
            Stdio::piped(),
            Stdio::piped(),
            Stdio::piped(),
            die_with_parent,
        )?;
        let super::spawn::Started { mut child, kill } = started;
        let pid = kill.pid();

        let stdin = child.stdin.take().map(CliStdin::new);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let diagnostics = Arc::new(Mutex::new(CliDiagnostics::new()));
        let overflowed = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let (lines_tx, lines_rx) = mpsc::channel(if private_diagnostics {
            1
        } else {
            STDOUT_BUFFER_LINES
        });
        let stdout_task = tokio::spawn(read_stdout(
            stdout,
            lines_tx,
            Arc::clone(&diagnostics),
            stdout_limits,
            Arc::clone(&overflowed),
            private_diagnostics,
        ));
        let stderr_task = tokio::spawn(read_stderr(
            stderr,
            Arc::clone(&diagnostics),
            private_diagnostics,
        ));

        if let Some(live) = &tracked_by {
            live.insert(kill.clone());
        }
        if let Some(registration) = &registration {
            registration.registry.register(
                pid,
                &registration.session_id,
                &registration.working_dir,
            );
        }

        let (exit_tx, exit_rx) = watch::channel(None);
        let watcher_kill = kill.clone();
        tokio::spawn(async move {
            let _hold = hold;
            let info = match child.wait().await {
                Ok(status) => ExitInfo::from_status(&status),
                Err(error) => {
                    tracing::warn!(pid, %error, "could not wait for the CLI");
                    ExitInfo::unknown()
                }
            };
            // The pid is free from here on: no raw signal may be sent to it again.
            watcher_kill.mark_exited();
            // Whatever the CLI left behind goes with it (the job), so its pipes close too.
            watcher_kill.reap_leftovers();
            // Like Node's 'close': after the pipes ended, but not forever.
            let _ = tokio::time::timeout(PIPE_DRAIN_GRACE, async {
                let _ = stdout_task.await;
                let _ = stderr_task.await;
            })
            .await;
            if let Some(live) = &tracked_by {
                live.remove(pid);
            }
            if let Some(registration) = &registration {
                registration.registry.unregister(pid);
            }
            let _ = exit_tx.send(Some(info));
        });

        Ok(CliChild {
            pid,
            kill,
            stdin,
            stdout: Some(CliStdout { rx: lines_rx }),
            diagnostics,
            exit: exit_rx,
            overflowed,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The stdin writer. Clone it freely; `None` only if the OS gave no stdin pipe.
    pub fn stdin(&self) -> Option<CliStdin> {
        self.stdin.clone()
    }

    /// The stdout events. Can be taken once; the reader task owns the pipe until then and slows
    /// the CLI down (never drops lines) while nobody consumes.
    pub fn take_stdout(&mut self) -> Option<CliStdout> {
        self.stdout.take()
    }

    /// The most recent stderr text (at most 16 KiB).
    pub fn stderr(&self) -> String {
        lock(&self.diagnostics).stderr().to_owned()
    }

    /// The CLI said its session is already in use (see `CliDiagnostics`).
    pub fn session_already_in_use(&self) -> bool {
        lock(&self.diagnostics).session_already_in_use()
    }

    /// Whether stdout hit its [`StdoutLimits`] and was cut off.
    pub fn stdout_overflowed(&self) -> bool {
        self.overflowed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A clonable handle that ends the tree from anywhere.
    pub fn kill_handle(&self) -> KillHandle {
        self.kill.clone()
    }

    /// Ask the whole tree to end: `SIGTERM` to the process group on POSIX; on Windows the job is
    /// terminated (there is no softer option).
    pub fn kill_tree(&self) {
        self.kill.kill_tree();
    }

    /// End the whole tree for good: `SIGKILL` on POSIX, the job terminated on Windows. The
    /// escalation after [`CliChild::kill_tree`] when the CLI ignores it.
    pub fn kill_tree_force(&self) {
        self.kill.kill_tree_force();
    }

    /// Whether the process has exited and its pipes have closed.
    pub fn exit_info(&self) -> Option<ExitInfo> {
        *self.exit.borrow()
    }

    pub fn has_exited(&self) -> bool {
        self.exit_info().is_some()
    }

    /// Wait for the CLI to exit and its pipes to close (Node's `close`). Can be awaited by several
    /// tasks and again after it has returned.
    ///
    /// The pipes close only when everything the CLI wrote has been taken off the stdout channel,
    /// so a driver reads stdout to its end (`None`) before it waits. If nobody reads, the wait
    /// ends after a five second grace instead of hanging.
    pub async fn wait(&self) -> ExitInfo {
        let mut exit = self.exit.clone();
        loop {
            if let Some(info) = *exit.borrow_and_update() {
                return info;
            }
            if exit.changed().await.is_err() {
                // The watcher is gone without an answer: the runtime is shutting down.
                return ExitInfo::unknown();
            }
        }
    }

    /// [`CliChild::wait`] with a limit; `None` when it did not exit in time.
    pub async fn wait_for(&self, limit: Duration) -> Option<ExitInfo> {
        tokio::time::timeout(limit, self.wait()).await.ok()
    }
}

impl Drop for CliChild {
    fn drop(&mut self) {
        if !self.kill.has_exited() {
            self.kill.kill_tree_force();
        }
    }
}

/// Parse the lines of stdout and hand them over, in order. Returns when stdout ended.
async fn read_stdout(
    stdout: Option<ChildStdout>,
    tx: mpsc::Sender<Value>,
    diagnostics: Arc<Mutex<CliDiagnostics>>,
    limits: Option<StdoutLimits>,
    overflowed: Arc<std::sync::atomic::AtomicBool>,
    private_diagnostics: bool,
) {
    let Some(stdout) = stdout else { return };
    let source: Box<dyn AsyncRead + Send + Unpin> = match limits {
        Some(limits) => Box::new(LimitedLines::new(stdout, limits)),
        None => Box::new(stdout),
    };
    let result = pump_lines(source, |line| {
        let tx = tx.clone();
        let diagnostics = Arc::clone(&diagnostics);
        async move {
            if line.trim().is_empty() {
                return;
            }
            match serde_json::from_str::<Value>(&line) {
                // A closed receiver is not an error: keep draining so the CLI never blocks on a
                // full pipe it cannot be told about.
                Ok(event) => {
                    let _ = tx.send(event).await;
                }
                Err(_) => {
                    if private_diagnostics {
                        let _ = tx
                            .send(serde_json::json!({"__nativeProtocolError":true}))
                            .await;
                        return;
                    }
                    let preview = lock(&diagnostics).preview(&line, now_ms());
                    if let Some(preview) = preview {
                        tracing::warn!("Non-JSON CLI output: {preview}");
                    }
                }
            }
        }
    })
    .await;
    if let Err(error) = result {
        if error
            .get_ref()
            .is_some_and(|e| e.is::<StdoutLimitExceeded>())
        {
            overflowed.store(true, std::sync::atomic::Ordering::SeqCst);
        } else {
            tracing::warn!(%error, "reading the CLI's stdout failed");
        }
    }
}

async fn read_stderr(
    stderr: Option<ChildStderr>,
    diagnostics: Arc<Mutex<CliDiagnostics>>,
    private_diagnostics: bool,
) {
    let Some(mut stderr) = stderr else { return };
    let mut buffer = vec![0u8; STDERR_READ_BYTES];
    loop {
        match stderr.read(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(read) => {
                if private_diagnostics {
                    continue;
                }
                let text = String::from_utf8_lossy(&buffer[..read]);
                let preview = lock(&diagnostics).stderr_chunk(&text, now_ms());
                if let Some(preview) = preview {
                    tracing::info!("Claude CLI stderr: {preview}");
                }
            }
        }
    }
}

/// The error a [`LimitedLines`] read ends with.
#[derive(Debug)]
struct StdoutLimitExceeded;

impl std::fmt::Display for StdoutLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the CLI's stdout exceeded its limit")
    }
}

impl std::error::Error for StdoutLimitExceeded {}

/// An `AsyncRead` that fails once one line is longer than `max_line_bytes` or the total is more
/// than `max_total_bytes` (the bounds `loadCliConfig.ts` puts on a probe's output).
struct LimitedLines<R> {
    inner: R,
    limits: StdoutLimits,
    total: usize,
    line: usize,
}

impl<R> LimitedLines<R> {
    fn new(inner: R, limits: StdoutLimits) -> Self {
        Self {
            inner,
            limits,
            total: 0,
            line: 0,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for LimitedLines<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        match Pin::new(&mut self.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                let new_bytes = &buf.filled()[before..];
                let mut line = self.line;
                let mut exceeded = false;
                for byte in new_bytes {
                    if *byte == b'\n' {
                        line = 0;
                    } else {
                        line += 1;
                    }
                    if line > self.limits.max_line_bytes {
                        exceeded = true;
                        break;
                    }
                }
                let total = self.total + new_bytes.len();
                if exceeded || total > self.limits.max_total_bytes {
                    // A failed read hands nothing over.
                    buf.set_filled(before);
                    return Poll::Ready(Err(io::Error::other(StdoutLimitExceeded)));
                }
                self.line = line;
                self.total = total;
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    #[tokio::test]
    async fn limited_lines_stops_an_unterminated_oversized_line() {
        let (mut writer, reader) = tokio::io::duplex(4 << 20);
        let mut limited = LimitedLines::new(
            reader,
            StdoutLimits {
                max_line_bytes: 8 * 1024 * 1024,
                max_total_bytes: 16 * 1024 * 1024,
            },
        );
        let chunk = vec![b'x'; 1024 * 1024];
        let feeder = tokio::spawn(async move {
            for _ in 0..9 {
                if writer.write_all(&chunk).await.is_err() {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let mut total = 0usize;
        let mut buffer = vec![0u8; 256 * 1024];
        let error = loop {
            match limited.read(&mut buffer).await {
                Ok(0) => panic!("ended before the limit"),
                Ok(read) => total += read,
                Err(error) => break error,
            }
        };
        assert!(error
            .get_ref()
            .is_some_and(|e| e.is::<StdoutLimitExceeded>()));
        assert!(total <= 9 * 1024 * 1024);
        feeder.abort();
    }

    #[tokio::test]
    async fn limited_lines_counts_a_line_from_its_last_newline() {
        let (mut writer, reader) = tokio::io::duplex(1 << 16);
        let mut limited = LimitedLines::new(
            reader,
            StdoutLimits {
                max_line_bytes: 10,
                max_total_bytes: 1000,
            },
        );
        writer.write_all(b"0123456789\n0123456789\n").await.unwrap();
        drop(writer);
        let mut text = String::new();
        limited.read_to_string(&mut text).await.unwrap();
        assert_eq!(text, "0123456789\n0123456789\n");
    }

    #[tokio::test]
    async fn limited_lines_stops_at_the_total_cap() {
        let (mut writer, reader) = tokio::io::duplex(1 << 16);
        let mut limited = LimitedLines::new(
            reader,
            StdoutLimits {
                max_line_bytes: 100,
                max_total_bytes: 30,
            },
        );
        writer
            .write_all(b"aaaaaaaaaa\nbbbbbbbbbb\ncccccccccc\ndddd\n")
            .await
            .unwrap();
        drop(writer);
        let mut text = String::new();
        let error = limited.read_to_string(&mut text).await.unwrap_err();
        assert!(error
            .get_ref()
            .is_some_and(|e| e.is::<StdoutLimitExceeded>()));
    }

    #[test]
    fn claude_config_dir_is_set_or_removed() {
        let spec = SpawnSpec::new("claude", vec![])
            .env(Env::new().with("CLAUDE_CONFIG_DIR", "/inherited"))
            .claude_config_dir(Some(Path::new("/project/claude")));
        assert_eq!(spec.env.get("CLAUDE_CONFIG_DIR"), Some("/project/claude"));
        let spec = spec.claude_config_dir(None);
        assert_eq!(spec.env.get("CLAUDE_CONFIG_DIR"), None);
    }
}
