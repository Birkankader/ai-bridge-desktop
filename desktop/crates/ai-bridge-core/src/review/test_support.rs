//! Test doubles of the review: a host that lets a test stand in for the operating system noticing a
//! save, a stand-in for the session driver, and a rig that wires them to a real [`Reviews`] over a
//! temporary directory. No window, no network, no real `claude`.

use super::resolve::{ResolveDiffOutcome, ResolveDiffParams};
use super::{ReviewLink, Reviews};
use crate::connections::Connections;
use crate::host::{
    FileChanged, Host, HostError, HostResult, PickMode, ReviewBaseNotice, ReviewRedraw,
    TaskbarState, WatchHandle, WindowChrome, WindowTheme,
};
use crate::protocol::MessageType;
use crate::sessions::LiveSessions;
use crate::testing::RecordingSink;
use async_trait::async_trait;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Something a test can hold a call at until it lets it go.
pub(crate) struct Gate {
    open: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            open: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
        })
    }

    async fn pass(&self) {
        loop {
            let woken = self.wake.notified();
            if self.open.load(Ordering::SeqCst) {
                return;
            }
            woken.await;
        }
    }

    /// Let every call through, now and from here on.
    pub(crate) fn release_all(&self) {
        self.open.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

struct WatchRecord {
    path: PathBuf,
    callback: FileChanged,
    alive: Arc<AtomicBool>,
}

#[derive(Default)]
struct HostState {
    watches: Vec<WatchRecord>,
    requested: Vec<PathBuf>,
    opened: Vec<String>,
    closed: Vec<String>,
    notices: Vec<ReviewBaseNotice>,
    redraws: Vec<ReviewRedraw>,
}

/// A host whose file watches only fire when the test says the operating system noticed a save, and
/// that remembers what it was asked to do.
#[derive(Default)]
pub(crate) struct WatchedHost {
    state: Mutex<HostState>,
    refuse_watch: AtomicBool,
    fail_close: AtomicBool,
    notice_gate: Mutex<Option<Arc<Gate>>>,
    start_gate: Mutex<Option<Arc<Gate>>>,
}

impl WatchedHost {
    /// Every path `watch_file` was asked for, in order.
    pub(crate) fn watched(&self) -> Vec<PathBuf> {
        lock(&self.state).requested.clone()
    }

    pub(crate) fn watch_requests(&self) -> usize {
        lock(&self.state).requested.len()
    }

    /// Stand in for the environment reporting a change of `path`.
    pub(crate) fn fire(&self, path: &str) {
        let callbacks: Vec<FileChanged> = lock(&self.state)
            .watches
            .iter()
            .filter(|watch| watch.path == PathBuf::from(path) && watch.alive.load(Ordering::SeqCst))
            .map(|watch| Arc::clone(&watch.callback))
            .collect();
        for callback in callbacks {
            callback();
        }
    }

    pub(crate) fn is_watching(&self, path: &str) -> bool {
        lock(&self.state)
            .watches
            .iter()
            .any(|watch| watch.path == PathBuf::from(path) && watch.alive.load(Ordering::SeqCst))
    }

    /// Watches that were started and not stopped.
    pub(crate) fn live_watches(&self) -> usize {
        lock(&self.state)
            .watches
            .iter()
            .filter(|watch| watch.alive.load(Ordering::SeqCst))
            .count()
    }

    pub(crate) fn refuse_watching(&self) {
        self.refuse_watch.store(true, Ordering::SeqCst);
    }

    pub(crate) fn fail_closing(&self) {
        self.fail_close.store(true, Ordering::SeqCst);
    }

    /// Hold every `notify_review_base_changed` until the returned gate is released.
    pub(crate) fn hold_notices(&self) -> Arc<Gate> {
        let gate = Gate::new();
        *lock(&self.notice_gate) = Some(Arc::clone(&gate));
        gate
    }

    /// Hold every `watch_file` until the returned gate is released.
    pub(crate) fn hold_watch_start(&self) -> Arc<Gate> {
        let gate = Gate::new();
        *lock(&self.start_gate) = Some(Arc::clone(&gate));
        gate
    }

    pub(crate) fn opened_windows(&self) -> Vec<String> {
        lock(&self.state).opened.clone()
    }

    pub(crate) fn closed_windows(&self) -> Vec<String> {
        lock(&self.state).closed.clone()
    }

    pub(crate) fn notices(&self) -> Vec<ReviewBaseNotice> {
        lock(&self.state).notices.clone()
    }

    pub(crate) fn redraws(&self) -> Vec<ReviewRedraw> {
        lock(&self.state).redraws.clone()
    }
}

#[async_trait]
impl Host for WatchedHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        Ok(())
    }

    async fn open_diff_window(&self, tool_use_id: &str, _: Option<&str>) -> HostResult<()> {
        lock(&self.state).opened.push(tool_use_id.to_owned());
        Ok(())
    }

    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()> {
        lock(&self.state).closed.push(tool_use_id.to_owned());
        if self.fail_close.load(Ordering::SeqCst) {
            return Err(HostError::Failed("no such window".into()));
        }
        Ok(())
    }

    async fn watch_file(&self, path: PathBuf, on_changed: FileChanged) -> HostResult<WatchHandle> {
        lock(&self.state).requested.push(path.clone());
        let gate = lock(&self.start_gate).clone();
        if let Some(gate) = gate {
            gate.pass().await;
        }
        if self.refuse_watch.load(Ordering::SeqCst) {
            return Err(HostError::Failed("unsupported".into()));
        }
        let alive = Arc::new(AtomicBool::new(true));
        lock(&self.state).watches.push(WatchRecord {
            path,
            callback: on_changed,
            alive: Arc::clone(&alive),
        });
        Ok(WatchHandle::new(move || {
            alive.store(false, Ordering::SeqCst)
        }))
    }

    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }

    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }

    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }

    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }

    async fn window_chrome(&self, _: &str) -> HostResult<WindowChrome> {
        Ok(WindowChrome {
            decorated: true,
            maximized: false,
        })
    }

    async fn window_minimize(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn window_toggle_maximize(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn window_close(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn window_start_dragging(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn window_ready(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn set_window_theme(&self, _: &str, _: WindowTheme) -> HostResult<()> {
        Ok(())
    }

    async fn set_taskbar_state(&self, _: &str, _: TaskbarState) -> HostResult<()> {
        Ok(())
    }

    async fn reveal_path(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn open_url(&self, _: &str) -> HostResult<()> {
        Ok(())
    }

    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        Ok(vec![])
    }

    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn show_notification(&self, _: &str, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }

    async fn notify_review_base_changed(&self, notice: ReviewBaseNotice) -> HostResult<()> {
        lock(&self.state).notices.push(notice);
        let gate = lock(&self.notice_gate).clone();
        if let Some(gate) = gate {
            gate.pass().await;
        }
        Ok(())
    }

    async fn redraw_review(&self, redraw: ReviewRedraw) -> HostResult<()> {
        lock(&self.state).redraws.push(redraw);
        Ok(())
    }
}

/// The session driver as far as a review can tell: it records what it was asked to write to the
/// CLI and what it was asked to hold for the end of the turn.
#[derive(Default)]
pub(crate) struct FakeLink {
    responses: Mutex<Vec<(String, Value)>>,
    held: Mutex<Vec<(String, String)>>,
    undeliverable: AtomicBool,
    before_delivery: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl FakeLink {
    /// The `control_response`s written, as `(session id, response)`.
    pub(crate) fn responses(&self) -> Vec<(String, Value)> {
        lock(&self.responses).clone()
    }

    /// What was held for the end of `session_id`'s turn.
    pub(crate) fn held_for(&self, session_id: &str) -> Vec<String> {
        lock(&self.held)
            .iter()
            .filter(|(session, _)| session == session_id)
            .map(|(_, content)| content.clone())
            .collect()
    }

    /// Whether the CLI is there to receive the answer.
    pub(crate) fn deliver(&self, delivered: bool) {
        self.undeliverable.store(!delivered, Ordering::SeqCst);
    }

    /// Run `hook` at the moment an answer is being written, before it counts as delivered.
    pub(crate) fn before_delivery(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.before_delivery) = Some(Arc::new(hook));
    }
}

#[async_trait]
impl ReviewLink for FakeLink {
    async fn send_control_response(&self, session_id: &str, response: Value) -> bool {
        let hook = lock(&self.before_delivery).clone();
        if let Some(hook) = hook {
            hook();
        }
        if self.undeliverable.load(Ordering::SeqCst) {
            return false;
        }
        lock(&self.responses).push((
            session_id.to_owned(),
            serde_json::json!({ "type": "control_response", "response": response }),
        ));
        true
    }

    fn send_after_turn(&self, session_id: &str, content: &str) {
        lock(&self.held).push((session_id.to_owned(), content.to_owned()));
    }
}

/// Real [`Reviews`] over a temporary directory, a window subscribed to session `sess-1`, the
/// recording sink and the doubles above.
pub(crate) struct Rig {
    dir: tempfile::TempDir,
    pub(crate) reviews: Arc<Reviews>,
    pub(crate) host: Arc<WatchedHost>,
    pub(crate) link: Arc<FakeLink>,
    pub(crate) sink: Arc<RecordingSink>,
}

impl Rig {
    /// Must be called inside a Tokio runtime.
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let sink = Arc::new(RecordingSink::default());
        let host = Arc::new(WatchedHost::default());
        let connections = Arc::new(Connections::new());
        let sessions = LiveSessions::new(sink.clone(), connections.clone());
        connections.add("w1");
        sessions.subscribe("w1", "sess-1", dir.path().to_str());
        let reviews = Reviews::new(host.clone(), sink.clone(), sessions);
        Self {
            dir,
            reviews,
            host,
            link: Arc::new(FakeLink::default()),
            sink,
        }
    }

    pub(crate) fn dir_path(&self) -> String {
        self.dir.path().to_string_lossy().into_owned()
    }

    /// The path of `name` in the rig's directory, whether or not there is a file there.
    pub(crate) fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    /// Write `name` in the rig's directory; its path.
    pub(crate) fn write(&self, name: &str, content: &str) -> String {
        let path = self.path(name);
        std::fs::write(&path, content).expect("write a fixture");
        path
    }

    pub(crate) async fn resolve(&self, params: ResolveDiffParams) -> ResolveDiffOutcome {
        self.reviews.resolve_diff_review(&*self.link, &params).await
    }

    /// The payloads of the broadcasts (to every window) of one type.
    pub(crate) fn broadcasts_of(&self, kind: MessageType) -> Vec<Value> {
        self.sink
            .broadcasts()
            .into_iter()
            .filter(|envelope| envelope.kind == kind.as_str())
            .map(|envelope| envelope.payload.unwrap_or(Value::Null))
            .collect()
    }

    /// The payloads of the pushes of one type that reached the session's window.
    pub(crate) fn session_pushes(&self, kind: MessageType) -> Vec<Value> {
        self.sink
            .sent_to("w1")
            .into_iter()
            .filter(|envelope| envelope.kind == kind.as_str())
            .map(|envelope| envelope.payload.unwrap_or(Value::Null))
            .collect()
    }

    /// Wait (up to 5 s) until `condition` holds.
    pub(crate) async fn wait_for(&self, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a condition"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}
