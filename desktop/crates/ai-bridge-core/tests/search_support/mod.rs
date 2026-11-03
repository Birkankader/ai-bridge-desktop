//! What the search and background-task integration tests share: real [`Services`] and the real
//! router over a temporary home, a host that does nothing (none of these handlers reaches for a
//! window) and a recording sink. No window, no network, no real `claude`, and nothing outside the
//! temporary directory is read or written.

#![allow(dead_code)]

use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct NullHost;

#[async_trait]
impl Host for NullHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        Ok(())
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn watch_file(&self, _: PathBuf, _: FileChanged) -> HostResult<WatchHandle> {
        Ok(WatchHandle::inert())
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
}

#[derive(Default)]
pub struct Recorder {
    sent: Mutex<Vec<(String, Envelope)>>,
}

impl Recorder {
    /// Everything one window was sent, oldest first, the greeting left out.
    pub fn sent_to(&self, window: &str) -> Vec<Envelope> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(to, e)| to == window && e.kind != "BRIDGE_READY")
            .map(|(_, e)| e.clone())
            .collect()
    }

    /// The payloads of one kind of push to one window.
    pub fn pushes(&self, window: &str, kind: &str) -> Vec<Value> {
        self.sent_to(window)
            .into_iter()
            .filter(|e| e.kind == kind)
            .filter_map(|e| e.payload)
            .collect()
    }
}

impl Sink for Recorder {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent
            .lock()
            .unwrap()
            .push((connection.to_owned(), envelope));
        Ok(())
    }

    fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

pub struct Rig {
    _home: tempfile::TempDir,
    pub paths: Paths,
    pub services: Arc<Services>,
    pub sink: Arc<Recorder>,
    pub router: Arc<Router>,
}

impl Rig {
    /// Must be called inside a Tokio runtime.
    pub fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        Self::over(home)
    }

    fn over(home: tempfile::TempDir) -> Self {
        let paths = Paths::new(home.path().join("home"));
        std::fs::create_dir_all(paths.home()).unwrap();
        let sink = Arc::new(Recorder::default());
        let services = Services::new(
            paths.clone(),
            Arc::new(NullHost),
            sink.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        Self {
            _home: home,
            paths,
            services,
            sink,
            router: Arc::new(router),
        }
    }

    /// The Claude config directory the services read: `<home>/.claude`.
    pub fn claude_dir(&self) -> PathBuf {
        self.paths.home().join(".claude")
    }

    /// The transcripts folder of a working directory.
    pub fn project_dir(&self, working_dir: &str) -> PathBuf {
        let name: String = working_dir
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let dir = self.claude_dir().join("projects").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One request from `window`; what that window was sent in answer.
    pub async fn ask(&self, window: &str, kind: &str, id: &str, payload: Value) -> Vec<Envelope> {
        let before = self.sink.sent_to(window).len();
        let message =
            Envelope::from_value(json!({ "type": kind, "requestId": id, "payload": payload }))
                .unwrap();
        self.router.handle(window, message).await;
        self.sink.sent_to(window).split_off(before)
    }

    /// A message with no request id (the fire-and-forget ones).
    pub async fn tell(&self, window: &str, kind: &str, payload: Value) {
        let message = Envelope::from_value(json!({ "type": kind, "payload": payload })).unwrap();
        self.router.handle(window, message).await;
    }
}

/// Wait up to ten seconds for `condition`.
pub async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// One user message of a transcript.
pub fn user_line(uuid: &str, cwd: &str, text: &str) -> String {
    format!(
        "{}\n",
        json!({ "type": "user", "uuid": uuid, "cwd": cwd, "message": { "content": text } })
    )
}
