//! One running `claude` of a session, as the driver and the session registry see it.
//!
//! Wraps [`CliChild`] and carries what Node kept in `WeakMap`s keyed by the `ChildProcess`: the
//! launch fingerprints that decide whether a warm process may keep serving
//! (`processReasoning`, `processContextEnv`, `processHarness`, `processExtras`), the prewarm timer
//! (`idlePrewarmed`) and the signal that its final output has been handled
//! (`processOutputDrains`). It is the [`LiveProcess`] the registry holds in the session's slot.

use super::send::interrupt_line;
use super::ChatDriver;
use crate::cli::{CliChild, CliStdin, ExitInfo, StdinError};
use crate::sessions::LiveProcess;
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// How long [`LiveProcess::terminate`] waits for the CLI to exit before it ends the tree for good.
const TERMINATE_GRACE: Duration = Duration::from_secs(3);

/// What a process was launched with. A different fingerprint needs a new process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchFingerprints {
    /// `reasoning_launch(..).fingerprint`
    pub reasoning: String,
    /// The auto-compaction environment, as JSON.
    pub context: String,
    /// The runtime: `claude`, or the id of a third-party harness (R3).
    pub harness: String,
    /// Launch-time extras that are ours rather than Claude's (the computer-use and web MCP
    /// servers, the image proxy), as JSON.
    pub extras: String,
}

pub struct SessionProcess {
    serial: u64,
    session_id: String,
    working_dir: String,
    child: CliChild,
    stdin: CliStdin,
    /// A write failed or timed out: the pipe is not to be trusted any more.
    broken: Arc<AtomicBool>,
    launch: LaunchFingerprints,
    /// Started ahead of a send and no message has arrived yet. Its exit is not a failure the user
    /// caused, so it is not reported; and a session that never received a message has no
    /// transcript, so it must not be resumed.
    prewarmed_idle: AtomicBool,
    prewarm_timer: Mutex<Option<JoinHandle<()>>>,
    /// True once the close handler has finished with this process's last output.
    drained: watch::Sender<bool>,
    driver: Weak<ChatDriver>,
}

/// What an interrupt asks of a process.
pub(crate) enum InterruptPlan {
    /// stdin is gone: nothing could be written.
    Unwritable,
    /// Messages were steered into the turn that the CLI has not acknowledged yet. An interrupt
    /// cannot withdraw input the CLI already buffered, and an explicit Stop must also prevent that
    /// input from starting another turn: end the tree instead.
    Kill,
    /// Write this line.
    Write(String),
}

impl SessionProcess {
    pub(crate) fn new(
        serial: u64,
        session_id: String,
        working_dir: String,
        mut child: CliChild,
        launch: LaunchFingerprints,
        prewarmed: bool,
        driver: Weak<ChatDriver>,
    ) -> (Self, Option<crate::cli::CliStdout>) {
        let stdout = child.take_stdout();
        let stdin = child
            .stdin()
            .expect("a piped stdin: the CLI is started with one");
        let (drained, _) = watch::channel(false);
        (
            Self {
                serial,
                session_id,
                working_dir,
                child,
                stdin,
                broken: Arc::new(AtomicBool::new(false)),
                launch,
                prewarmed_idle: AtomicBool::new(prewarmed),
                prewarm_timer: Mutex::new(None),
                drained,
                driver,
            },
            stdout,
        )
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn working_dir(&self) -> &str {
        &self.working_dir
    }

    /// A number no other process of this app run has.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// The operating-system pid, whether or not the process is still running.
    pub fn child_pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn launch(&self) -> &LaunchFingerprints {
        &self.launch
    }

    /// The process has exited (`exitCode != null`); its pipes may still be open.
    pub fn is_exited(&self) -> bool {
        self.child.kill_handle().has_exited()
    }

    /// The process has exited and its pipes have closed (Node's `close`).
    pub fn is_closed(&self) -> bool {
        self.child.has_exited()
    }

    /// stdin can still be written to: the process runs and no write has failed.
    pub fn writable(&self) -> bool {
        !self.is_exited() && !self.broken.load(Ordering::SeqCst)
    }

    pub fn stderr(&self) -> String {
        self.child.stderr()
    }

    pub fn session_already_in_use(&self) -> bool {
        self.child.session_already_in_use()
    }

    /// Write one line to the CLI's stdin. A failed write marks the pipe broken.
    pub(crate) async fn write_line(&self, line: &str) -> Result<(), StdinError> {
        let result = self.stdin.write_line(line).await;
        if result.is_err() {
            self.broken.store(true, Ordering::SeqCst);
        }
        result
    }

    /// The CLI did not take a write in time: close the pipe, so a stalled buffered prompt cannot
    /// be delivered late, after its turn failed.
    pub(crate) async fn abandon_stdin(&self) {
        self.broken.store(true, Ordering::SeqCst);
        self.stdin.close().await;
    }

    pub(crate) fn kill_tree(&self) {
        self.child.kill_tree();
    }

    pub(crate) fn kill_tree_force(&self) {
        self.child.kill_tree_force();
    }

    /// Wait for the exit and the closing of the pipes, for at most `limit`.
    pub(crate) async fn wait_closed(&self, limit: Duration) -> Option<ExitInfo> {
        self.child.wait_for(limit).await
    }

    pub(crate) async fn wait_exit(&self) -> ExitInfo {
        self.child.wait().await
    }

    // --- the close handler's signal ------------------------------------------------------------

    pub(crate) fn mark_drained(&self) {
        self.drained.send_replace(true);
    }

    /// Wait until the close handler has handled the process's last output (immediately if it has).
    pub(crate) async fn wait_drained(&self) {
        let mut receiver = self.drained.subscribe();
        let _ = receiver.wait_for(|drained| *drained).await;
    }

    // --- prewarming ----------------------------------------------------------------------------

    pub(crate) fn set_prewarm_timer(&self, timer: JoinHandle<()>) {
        if let Some(previous) = self
            .prewarm_timer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .replace(timer)
        {
            previous.abort();
        }
    }

    /// The first message reached the CLI (or it closed): it is no longer an idle prewarm. Returns
    /// whether it was one.
    pub(crate) fn clear_prewarm(&self) -> bool {
        if let Some(timer) = self
            .prewarm_timer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            timer.abort();
        }
        self.prewarmed_idle.swap(false, Ordering::SeqCst)
    }

    pub fn is_prewarmed_idle(&self) -> bool {
        self.prewarmed_idle.load(Ordering::SeqCst)
    }

    // --- interrupts ----------------------------------------------------------------------------

    pub(crate) fn plan_interrupt(&self, driver: &ChatDriver) -> InterruptPlan {
        if !self.writable() {
            return InterruptPlan::Unwritable;
        }
        if driver
            .deps
            .tasks
            .limiter()
            .has_pending_steering(&self.session_id)
        {
            return InterruptPlan::Kill;
        }
        InterruptPlan::Write(interrupt_line(&super::send::random_request_id()))
    }
}

#[async_trait]
impl LiveProcess for SessionProcess {
    fn pid(&self) -> Option<u32> {
        (!self.is_exited()).then(|| self.child.pid())
    }

    fn is_writable(&self) -> bool {
        self.writable()
    }

    /// Kill the CLI's whole process tree and return once the CLI has exited (the polite kill gets
    /// a few seconds, then the tree is ended for good).
    async fn terminate(&self) {
        if self.is_exited() {
            return;
        }
        self.child.kill_tree();
        if self.child.wait_for(TERMINATE_GRACE).await.is_none() {
            tracing::warn!(
                session_id = %self.session_id,
                pid = self.child.pid(),
                "the CLI did not exit on a polite kill; ending its tree"
            );
            self.child.kill_tree_force();
        }
    }

    fn is_workflow_running(&self, tool_use_id: &str) -> bool {
        self.driver.upgrade().is_some_and(|driver| {
            driver
                .deps
                .workflows
                .is_running(&self.session_id, tool_use_id)
        })
    }

    /// `sendInterruptToProcess`, without waiting for the write.
    fn interrupt(&self) -> bool {
        let Some(driver) = self.driver.upgrade() else {
            return false;
        };
        driver.cancel_api_recovery(&self.session_id);
        match self.plan_interrupt(&driver) {
            InterruptPlan::Unwritable => {
                tracing::warn!(session_id = %self.session_id, "no writable stdin for the interrupt");
                false
            }
            InterruptPlan::Kill => {
                self.child.kill_tree();
                true
            }
            InterruptPlan::Write(line) => {
                tracing::info!("Sending interrupt to stdin: {line}");
                let stdin = self.stdin.clone();
                let broken = Arc::clone(&self.broken);
                driver.runtime.spawn(async move {
                    if stdin.write_line(&line).await.is_err() {
                        broken.store(true, Ordering::SeqCst);
                    }
                });
                true
            }
        }
    }
}

impl std::fmt::Debug for SessionProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionProcess")
            .field("session_id", &self.session_id)
            .field("pid", &self.child.pid())
            .field("exited", &self.is_exited())
            .finish()
    }
}
