//! Shared helpers of the `chat_*` integration tests: real [`Services`] over a temporary home, a
//! router with every handler, windows that are only names, and a project folder per test whose
//! `.fake-claude/scenario.jsonl` is the CLI the app starts there (see `src/bin/fake-claude.rs`).
//! No test here needs a real `claude`, a network or Node (ADR section 5.5).
#![allow(dead_code)]

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::cli::process_tree::{pid_state, PidState};
use ai_bridge_core::host::{
    FileChanged, Host, HostResult, PickMode, UpdateChannel, UpdateCheck, UpdateInfo,
    UpdateProgress, WatchHandle,
};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::user_env::UserEnv;
use ai_bridge_core::{AppInfo, Envelope, MessageType, Paths, Router, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The fake CLI built from this package.
pub const FAKE_CLAUDE: &str = env!("CARGO_BIN_EXE_fake-claude");

/// How long a test waits for something the app does on its own.
pub const PATIENCE: Duration = Duration::from_secs(30);

// --- never the real claude -------------------------------------------------------------------------

/// Whether an environment variable configures or authenticates the Claude CLI.
pub fn is_claude_credential(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("CLAUDE_") || name.starts_with("ANTHROPIC_") || name.contains("OAUTH")
}

/// Remove the parent's Claude configuration and credentials from this test process, once, before
/// any rig exists: the environment of the process is the environment of every CLI it starts.
fn isolate_process_environment() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let names: Vec<String> = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| is_claude_credential(name))
            .collect();
        for name in names {
            std::env::remove_var(name);
        }
    });
}

// --- the host ------------------------------------------------------------------------------------

/// A host that does nothing, apart from remembering which review windows were closed. It has no
/// update feed until a test gives it one (`offer_update`); then it records what the install asks
/// of it (`update_calls`) and installs nothing.
#[derive(Default)]
pub struct QuietHost {
    pub closed_diffs: Mutex<Vec<String>>,
    offered_update: Mutex<Option<UpdateInfo>>,
    /// `download`, `save_window_state` and `install`, in the order the core asked.
    pub update_calls: Mutex<Vec<&'static str>>,
}

impl QuietHost {
    /// Give the host an update feed that offers `version`.
    pub fn offer_update(&self, version: &str) {
        *self.offered_update.lock().unwrap() = Some(UpdateInfo {
            version: version.to_owned(),
            current_version: "0.0.0-test".to_owned(),
            notes: None,
            date: None,
        });
    }

    pub fn update_calls(&self) -> Vec<&'static str> {
        self.update_calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl Host for QuietHost {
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
    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()> {
        self.closed_diffs
            .lock()
            .unwrap()
            .push(tool_use_id.to_owned());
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
    async fn save_window_state(&self) -> HostResult<()> {
        self.update_calls.lock().unwrap().push("save_window_state");
        Ok(())
    }
    fn updates_configured(&self) -> bool {
        self.offered_update.lock().unwrap().is_some()
    }
    async fn check_update(&self, _: UpdateChannel) -> HostResult<UpdateCheck> {
        Ok(match self.offered_update.lock().unwrap().clone() {
            Some(info) => UpdateCheck::Available(info),
            None => UpdateCheck::NotConfigured,
        })
    }
    async fn download_update(&self, _: UpdateProgress) -> HostResult<()> {
        self.update_calls.lock().unwrap().push("download");
        Ok(())
    }
    async fn install_update(&self) -> HostResult<()> {
        self.update_calls.lock().unwrap().push("install");
        Ok(())
    }
}

// --- the sink --------------------------------------------------------------------------------------

/// One push: `window` is the window it was sent to, `None` for a broadcast to every window.
#[derive(Clone, Debug)]
pub struct Entry {
    pub window: Option<String>,
    pub envelope: Envelope,
}

impl Entry {
    pub fn kind(&self) -> &str {
        &self.envelope.kind
    }

    pub fn payload(&self) -> Value {
        self.envelope.payload.clone().unwrap_or(Value::Null)
    }
}

#[derive(Default)]
pub struct Recorder {
    entries: Mutex<Vec<Entry>>,
}

impl Sink for Recorder {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.entries.lock().unwrap().push(Entry {
            window: Some(connection.to_owned()),
            envelope,
        });
        Ok(())
    }

    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.entries.lock().unwrap().push(Entry {
            window: None,
            envelope,
        });
        Ok(())
    }
}

impl Recorder {
    pub fn entries(&self) -> Vec<Entry> {
        self.entries.lock().unwrap().clone()
    }

    /// What reached `window` (its own sends and the broadcasts), oldest first.
    pub fn seen_by(&self, window: &str) -> Vec<Entry> {
        self.entries()
            .into_iter()
            .filter(|e| e.window.is_none() || e.window.as_deref() == Some(window))
            .collect()
    }

    /// The payloads of the pushes of one type that reached `window`.
    pub fn payloads(&self, window: &str, kind: MessageType) -> Vec<Value> {
        self.seen_by(window)
            .into_iter()
            .filter(|e| e.kind() == kind.as_str())
            .map(|e| e.payload())
            .collect()
    }

    /// The CLI's events as `window` received them, serialized, in order.
    pub fn cli_events(&self, window: &str) -> Vec<String> {
        self.payloads(window, MessageType::CLI_EVENT)
            .iter()
            .map(Value::to_string)
            .collect()
    }

    pub fn kinds(&self, window: &str) -> Vec<String> {
        self.seen_by(window)
            .iter()
            .map(|e| e.kind().to_owned())
            .collect()
    }

    pub fn count(&self, window: &str, kind: MessageType) -> usize {
        self.payloads(window, kind).len()
    }

    /// Wait until `predicate` holds for some entry; the first that does.
    pub async fn wait_for(&self, what: &str, predicate: impl Fn(&Entry) -> bool) -> Entry {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(entry) = self.entries().into_iter().find(|e| predicate(e)) {
                return entry;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}; saw {:?}",
                self.entries().iter().map(Entry::kind).collect::<Vec<_>>()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wait until `window` has received `count` pushes of `kind`.
    pub async fn wait_for_count(&self, window: &str, kind: MessageType, count: usize) {
        let deadline = Instant::now() + PATIENCE;
        while self.count(window, kind) < count {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {count} x {kind}; saw {:?}",
                self.kinds(window)
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wait for a CLI event of this `type` (any subtype) in `window`.
    pub async fn wait_for_cli_event(&self, window: &str, event_type: &str) -> Value {
        let window = window.to_owned();
        let event_type = event_type.to_owned();
        let entry = self
            .wait_for(&format!("a CLI {event_type} event"), move |e| {
                e.kind() == MessageType::CLI_EVENT.as_str()
                    && (e.window.is_none() || e.window.as_deref() == Some(window.as_str()))
                    && e.payload()["type"] == event_type.as_str()
            })
            .await;
        entry.payload()
    }
}

// --- the app ---------------------------------------------------------------------------------------

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub home: PathBuf,
    pub paths: Paths,
    pub services: Arc<Services>,
    pub router: Arc<Router>,
    pub recorder: Arc<Recorder>,
    pub host: Arc<QuietHost>,
    next_request: Mutex<u32>,
}

impl Rig {
    /// Must be called inside a Tokio runtime.
    pub fn new() -> Self {
        Self::with_config(ChatConfig::default())
    }

    pub fn with_config(config: ChatConfig) -> Self {
        // No Windows registry in a test: a restart of the core reads the user environment again.
        Self::with_user_env(config, Arc::new(UserEnv::unsupported()))
    }

    /// The same over a user environment of the test's own (a restart of the core reads it).
    pub fn with_user_env(config: ChatConfig, user_env: Arc<UserEnv>) -> Self {
        isolate_process_environment();
        let dir = tempfile::tempdir().expect("temp dir");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths::new(&home);
        let recorder = Arc::new(Recorder::default());
        let host = Arc::new(QuietHost::default());
        let services = Services::with_user_env(
            paths.clone(),
            host.clone(),
            recorder.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
            config,
            user_env,
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        let rig = Self {
            dir,
            home,
            paths,
            services,
            router: Arc::new(router),
            recorder,
            host,
            next_request: Mutex::new(0),
        };
        rig.set_cli_path(FAKE_CLAUDE);
        rig
    }

    /// The `cliPath` of the global settings, which every project of this rig runs. (A project's own
    /// `cliPath` is ignored: a project cannot name a program for the app to run.)
    ///
    /// The file also names `harness: "claude"`: these are tests of the Claude adapter, and a
    /// fresh settings file without a harness whose owner is unknown would be ambiguous. Computer
    /// use is on by default and needs the helper program, which these tests do not build, so the
    /// file turns it off.
    pub fn set_cli_path(&self, cli: &str) {
        std::fs::create_dir_all(self.paths.data_dir()).unwrap();
        std::fs::write(
            self.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, harness: \"claude\", computerUse: false }};\n",
                serde_json::to_string(cli).unwrap()
            ),
        )
        .unwrap();
    }

    /// The guard of every request that can start a CLI: resolve the CLI the way a chat in
    /// `working_dir` will, and refuse to go on unless
    ///
    /// * the program is the fake CLI, or something this rig made inside its own temp directory (a
    ///   launcher script, a program that does not exist);
    /// * the CLI's data directory (`CLAUDE_CONFIG_DIR`), when one is set, is inside it too; and
    /// * none of the parent's Claude configuration or credentials is in its environment.
    ///
    /// A chat that would start the real `claude` is a test that must not run: a real CLI started
    /// from here can reach the user's login and rewrite `~/.claude.json`. (The data directory is
    /// not forced to be a folder of its own, as `review_round_trip` does: the tests that share this
    /// rig read `<home>/.claude.json` and `<home>/.claude/...`, where a CLI with no setting looks.)
    pub async fn assert_fake_cli(&self, working_dir: Option<&str>) {
        let context = self.services.cli.context(working_dir).await;
        assert!(
            context.command == FAKE_CLAUDE
                || Path::new(&context.command).starts_with(self.dir.path()),
            "REFUSING TO RUN: a chat in {working_dir:?} would start {:?}, which is neither the fake CLI nor a program of this test",
            context.command
        );
        for (name, value) in context.env.iter() {
            if !is_claude_credential(name) {
                continue;
            }
            assert!(
                name == "CLAUDE_CONFIG_DIR" && Path::new(value).starts_with(self.dir.path()),
                "REFUSING TO RUN: the CLI of a chat in {working_dir:?} would carry {name} of the parent"
            );
        }
    }

    /// A window that is connected, for tests that call the driver without a request.
    pub fn connect(&self, window: &str) {
        self.services.connections.add(window);
    }

    /// A project folder whose CLI plays `scenario`. The CLI is the rig's `cliPath`, the fake.
    pub fn project(&self, name: &str, scenario: &[Value]) -> Project {
        let dir = self.dir.path().join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(dir.join(".fake-claude")).unwrap();
        let project = Project { dir };
        project.set_scenario(scenario);
        project
    }

    /// A project whose CLI cannot be started: the rig's `cliPath` is made to name a program that
    /// does not exist, for every start from now on (the path is global, not the project's). Make
    /// the projects that need the fake first, and `set_cli_path(FAKE_CLAUDE)` to get it back.
    pub fn project_without_cli(&self, name: &str) -> Project {
        let project = self.project(name, &[]);
        self.set_cli_path(
            &self
                .dir
                .path()
                .join("no-such-claude")
                .join("claude.exe")
                .to_string_lossy(),
        );
        project
    }

    /// Send a request the way a window does and wait for the handler to finish; the `ACK` or
    /// `ERROR` that answered it.
    pub async fn request(&self, window: &str, kind: MessageType, payload: Value) -> Entry {
        // Any request about a project can start that project's CLI.
        if payload.get("workingDir").is_some_and(Value::is_string) {
            self.assert_fake_cli(payload["workingDir"].as_str()).await;
        }
        let id = {
            let mut next = self.next_request.lock().unwrap();
            *next += 1;
            format!("req-{next}")
        };
        let message = json!({ "type": kind.as_str(), "requestId": id, "payload": payload });
        self.router
            .handle(window, Envelope::from_value(message).expect("an envelope"))
            .await;
        self.recorder
            .entries()
            .into_iter()
            .rev()
            .find(|e| {
                e.window.as_deref() == Some(window)
                    && e.envelope.request_id.as_deref() == Some(id.as_str())
            })
            .unwrap_or_else(|| panic!("{kind} was not answered"))
    }

    /// `SEND_MESSAGE` for a chat, acknowledged.
    pub async fn send_message(
        &self,
        window: &str,
        project: &Project,
        session: &str,
        content: &str,
        extra: Value,
    ) -> Entry {
        let mut payload = json!({
            "sessionId": session,
            "workingDir": project.path(),
            "content": content
        });
        if let (Some(target), Some(extra)) = (payload.as_object_mut(), extra.as_object()) {
            target.extend(extra.clone());
        }
        self.request(window, MessageType::SEND_MESSAGE, payload)
            .await
    }

    /// The window goes away (its page was closed or reloaded).
    pub fn close_window(&self, window: &str) {
        self.router.disconnect(window);
    }

    /// Wait until the task queue is empty.
    pub async fn wait_for_idle_queue(&self) {
        let deadline = Instant::now() + PATIENCE;
        while !self.services.tasks.limiter().snapshot().tasks.is_empty() {
            assert!(
                Instant::now() < deadline,
                "the queue never emptied: {:?}",
                self.services.tasks.limiter().snapshot().tasks
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wait until the project's CLI has been started `count` times.
    pub async fn wait_for_starts(&self, project: &Project, count: usize) {
        let deadline = Instant::now() + PATIENCE;
        while project.records().len() < count {
            assert!(
                Instant::now() < deadline,
                "the CLI was started {} time(s), not {count}",
                project.records().len()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // Whatever a failing test left running goes with it.
        self.services.shutdown();
        // And the folder: the fake CLIs run inside it, and the ones just ended may still hold it.
        remove_dir_retrying(self.dir.path());
    }
}

/// Remove a rig's folder after its processes were ended. On Windows a folder that is the working
/// directory of a process that is still going down, or that a watcher still holds, cannot be removed;
/// `TempDir`'s own drop tries once and ignores the failure, which left the folder behind (about ten
/// per `desktop-test` run). The end of a process is a moment away, so this tries again for a while.
pub fn remove_dir_retrying(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if Instant::now() >= deadline => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

// --- a project and its fake CLI -------------------------------------------------------------------

pub struct Project {
    pub dir: PathBuf,
}

impl Project {
    pub fn path(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }

    fn fake_dir(&self) -> PathBuf {
        self.dir.join(".fake-claude")
    }

    pub fn set_scenario(&self, steps: &[Value]) {
        let text: Vec<String> = steps.iter().map(Value::to_string).collect();
        std::fs::write(
            self.fake_dir().join("scenario.jsonl"),
            text.join("\n") + "\n",
        )
        .unwrap();
        if steps.is_empty() {
            let _ = std::fs::remove_file(self.fake_dir().join("scenario.jsonl"));
        }
    }

    /// The starts the fake recorded, oldest first: `{pid, argv, cwd, env}`.
    pub fn records(&self) -> Vec<Value> {
        read_jsonl(&self.fake_dir().join("record.jsonl"))
    }

    pub fn argv(&self, start: usize) -> Vec<String> {
        self.records()[start]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_owned())
            .collect()
    }

    pub fn env(&self, start: usize, name: &str) -> Option<String> {
        self.records()[start]["env"][name]
            .as_str()
            .map(str::to_owned)
    }

    pub fn pid(&self, start: usize) -> u32 {
        self.records()[start]["pid"].as_u64().unwrap() as u32
    }

    /// Every line the fake read from stdin, raw, across all its starts.
    pub fn stdin_log(&self) -> Vec<String> {
        std::fs::read_to_string(self.fake_dir().join("stdin.log"))
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// Wait until the stdin log has at least `count` lines.
    pub async fn wait_for_stdin(&self, count: usize) -> Vec<String> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let log = self.stdin_log();
            if log.len() >= count {
                return log;
            }
            assert!(
                Instant::now() < deadline,
                "the CLI read {} stdin line(s), not {count}: {log:?}",
                log.len()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub fn path_in(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// The JSON lines of a file the fake CLI appends to. A line that is not complete yet is not there
/// yet: the next read has it.
pub fn read_jsonl(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

// --- scenario steps --------------------------------------------------------------------------------

/// `system/init`, as the CLI prints it when it starts.
pub fn init() -> Value {
    json!({ "emit": { "type": "system", "subtype": "init", "session_id": "$session",
        "permissionMode": "$argv.--permission-mode", "model": "fake-model" } })
}

/// Wait for the next user line.
pub fn expect_user() -> Value {
    json!({ "expect": { "type": "user" } })
}

/// A finished assistant message.
pub fn assistant(text: &str) -> Value {
    json!({ "emit": { "type": "assistant", "session_id": "$session",
        "message": { "role": "assistant", "model": "fake-model",
            "content": [{ "type": "text", "text": text }],
            "usage": { "input_tokens": 12, "output_tokens": 3 } } } })
}

/// The end of a turn.
pub fn result(text: &str) -> Value {
    json!({ "emit": { "type": "result", "subtype": "success", "is_error": false,
        "session_id": "$session", "result": text } })
}

/// Keep the CLI alive.
pub fn sleeping() -> Value {
    json!({ "sleep_ms": 600_000 })
}

/// A complete turn of the scenario.
pub fn turn(text: &str) -> Vec<Value> {
    vec![expect_user(), assistant(text), result(text)]
}

// --- processes -------------------------------------------------------------------------------------

pub fn is_alive(pid: u32) -> bool {
    pid_state(pid) == PidState::Alive && !is_zombie(pid)
}

/// An ended process its parent has not collected yet still answers `kill(pid, 0)`. A test that
/// blocks its thread keeps Tokio from collecting it, so that is what "gone" looks like here.
#[cfg(unix)]
fn is_zombie(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim_start()
                .starts_with('Z')
        })
}

#[cfg(not(unix))]
fn is_zombie(_pid: u32) -> bool {
    false
}

/// Wait (with the thread, so a paused Tokio clock does not matter) until the process is gone.
pub fn wait_until_gone(pid: u32) {
    let deadline = Instant::now() + PATIENCE;
    while is_alive(pid) {
        assert!(Instant::now() < deadline, "process {pid} is still running");
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub async fn wait_until_gone_async(pid: u32) {
    let deadline = Instant::now() + PATIENCE;
    while is_alive(pid) {
        assert!(Instant::now() < deadline, "process {pid} is still running");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Wait for a pid file a fake process writes, and read the pid.
pub async fn wait_for_pid_file(path: &Path) -> u32 {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(pid) = text.trim().parse() {
                return pid;
            }
        }
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
