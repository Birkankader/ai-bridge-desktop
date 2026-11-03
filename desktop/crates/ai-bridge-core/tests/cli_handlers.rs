//! The CLI handlers and the service lifecycle against the fake CLI: `GET_CLI_CONFIG`,
//! `GET_DETECTED_CLI_PATH`, `GET_VERSION`, the startup orphan sweep (`Services::start`) and
//! ending every live CLI on exit (`Services::shutdown`).
//!
//! The handlers read the process environment (that is how the real CLI is found and what it
//! inherits), so the fake's variables are set once for the whole test binary, before any test
//! starts a CLI, and every test uses the same scenario.

mod cli_support;

use ai_bridge_core::cli::registry::registry_dir;
use ai_bridge_core::cli::{CliChild, SpawnSpec};
use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use cli_support::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// A host that does nothing: none of these handlers reaches for the window.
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
struct Recorder {
    sent: Mutex<Vec<Envelope>>,
}

impl Sink for Recorder {
    fn send_to(&self, _connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent.lock().unwrap().push(envelope);
        Ok(())
    }
    fn broadcast(&self, _envelope: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

/// The scenario every test of this binary uses, and where its records go.
///
/// Its folder used to live in a static, which is never dropped, so it was left in the temp folder
/// by every run. It is leased now: each rig holds an `Arc`, the folder goes with the last one, and
/// a rig that starts later makes it again (and sets the variables again, which is safe because no
/// rig is left to have a CLI running).
struct Shared {
    dir: tempfile::TempDir,
    records: PathBuf,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // The CLIs the last rig started were ended by its drop, which came first.
        remove_dir_retrying(self.dir.path());
    }
}

fn shared() -> Arc<Shared> {
    static LEASE: Mutex<Weak<Shared>> = Mutex::new(Weak::new());
    let mut lease = LEASE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(shared) = lease.upgrade() {
        return shared;
    }
    let shared = Arc::new({
        let dir = tempfile::tempdir().unwrap();
        let scenario = dir.path().join("scenario.jsonl");
        let steps = [
            json!({ "expect": { "type": "control_request", "request": { "subtype": "initialize" } } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "$stdin.request_id",
                "response": {
                    "commands": [{ "name": "from-the-fake", "description": "d", "argumentHint": "" }],
                    "agents": [], "output_style": "default", "available_output_styles": [],
                    "models": [{ "value": "opus", "displayName": "Opus", "description": "" }],
                    "account": { "email": "me@example.com", "subscriptionType": "Pro" }, "pid": 1
                } } } }),
            json!({ "sleep_ms": 600_000 }),
        ];
        let text: Vec<String> = steps.iter().map(Value::to_string).collect();
        std::fs::write(&scenario, text.join("\n")).unwrap();
        let records = dir.path().join("records.jsonl");
        // Set once, before the first CLI of this binary starts.
        std::env::set_var("FAKE_CLAUDE_SCENARIO", &scenario);
        std::env::set_var("FAKE_CLAUDE_RECORD", &records);
        std::env::set_var("FAKE_CLAUDE_VERSION", "2.1.4242 (Claude Code)");
        Shared { dir, records }
    });
    *lease = Arc::downgrade(&shared);
    shared
}

struct Rig {
    _home: tempfile::TempDir,
    root: PathBuf,
    paths: Paths,
    services: Arc<Services>,
    sink: Arc<Recorder>,
    /// Keeps the scenario folder for as long as this rig can start a CLI.
    _shared: Arc<Shared>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        // Every CLI the rig started goes, and then its folder (the fakes run inside it).
        self.services.shutdown();
        remove_dir_retrying(&self.root);
    }
}

impl Rig {
    fn new() -> Self {
        isolate_process_environment(&[]);
        let shared = shared();
        let home = tempfile::tempdir().unwrap();
        let root = home.path().to_path_buf();
        let paths = Paths::new(root.join("home"));
        std::fs::create_dir_all(paths.home()).unwrap();
        let sink = Arc::new(Recorder::default());
        let services = Services::new(
            paths.clone(),
            Arc::new(NullHost),
            sink.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "test".into(),
            },
        );
        let rig = Self {
            _home: home,
            root,
            paths,
            services,
            sink,
            _shared: shared,
        };
        rig.set_cli_path(FAKE_CLAUDE);
        rig
    }

    /// The CLI's own data directory: a folder of this rig, so that whatever runs here reads and
    /// writes nothing of the real `~/.claude`.
    fn claude_config(&self) -> PathBuf {
        self.root.join(CLAUDE_CONFIG)
    }

    /// The `cliPath` of the global settings. (A project's own `cliPath` is ignored: a project
    /// cannot name a program for the app to run.) `harness` is named because these are tests of
    /// the Claude adapter.
    fn set_cli_path(&self, cli: &str) {
        std::fs::create_dir_all(self.paths.data_dir()).unwrap();
        std::fs::create_dir_all(self.claude_config()).unwrap();
        std::fs::write(
            self.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }}, harness: \"claude\" }};\n",
                serde_json::to_string(cli).unwrap(),
                serde_json::to_string(&self.claude_config().to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
    }

    /// The guard of every question that can start a CLI.
    async fn assert_fake_cli(&self, working_dir: Option<&str>) {
        assert_fake_cli(
            &self.services,
            working_dir,
            &self.root,
            &self.claude_config(),
            &[],
        )
        .await;
    }

    /// A project folder; the CLI it runs is the global `cliPath`, the fake.
    fn project(&self, name: &str) -> String {
        let dir = self.paths.home().join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        dir.to_string_lossy().into_owned()
    }

    async fn ask(&self, kind: &str, payload: Value) -> Value {
        // Before anything is started: GET_CLI_CONFIG and GET_VERSION run the CLI.
        let working_dir = payload["workingDir"].as_str().map(str::to_owned);
        self.assert_fake_cli(working_dir.as_deref()).await;
        let router = Arc::new({
            let mut router = Router::new(self.services.clone());
            ai_bridge_core::handlers::register_all(&mut router);
            router
        });
        let message =
            Envelope::from_value(json!({ "type": kind, "requestId": "q1", "payload": payload }))
                .unwrap();
        let before = self.sink.sent.lock().unwrap().len();
        router.handle("main", message).await;
        let sent = self.sink.sent.lock().unwrap();
        sent[before..]
            .iter()
            .find(|e| e.request_id.as_deref() == Some("q1"))
            .unwrap_or_else(|| panic!("no answer to {kind}"))
            .payload
            .clone()
            .unwrap()
    }
}

fn probes(shared: &Shared) -> usize {
    read_jsonl(&shared.records)
        .iter()
        .filter(|r| r["argv"][0] == "-p")
        .count()
}

#[tokio::test]
async fn get_cli_config_answers_with_the_cli_control_response_unedited_and_caches_it() {
    let rig = Rig::new();
    let project = rig.project("proj-config");
    let before = probes(&shared());

    let ack = rig
        .ask("GET_CLI_CONFIG", json!({ "workingDir": project }))
        .await;
    assert_eq!(
        ack.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["requestId", "status", "controlResponse"]
    );
    assert_eq!(ack["requestId"], "q1");
    assert_eq!(ack["status"], "ok");
    let response = &ack["controlResponse"];
    assert_eq!(response["type"], "control_response");
    assert_eq!(response["response"]["request_id"], "config_init");
    assert_eq!(
        response["response"]["response"]["commands"][0]["name"],
        "from-the-fake"
    );
    assert_eq!(
        response["response"]["response"]["models"][0]["value"],
        "opus"
    );
    assert_eq!(probes(&shared()), before + 1);

    // A second window asking within 30 seconds is answered from the cache.
    let again = rig
        .ask("GET_CLI_CONFIG", json!({ "workingDir": project }))
        .await;
    assert_eq!(again["controlResponse"], ack["controlResponse"]);
    assert_eq!(probes(&shared()), before + 1);

    // A refresh asks the CLI again.
    rig.ask(
        "GET_CLI_CONFIG",
        json!({ "workingDir": project, "refresh": true }),
    )
    .await;
    assert_eq!(probes(&shared()), before + 2);
}

#[tokio::test]
async fn get_cli_config_for_a_missing_cli_is_ok_with_a_null_catalogue() {
    let rig = Rig::new();
    let project = rig.paths.home().join("proj-missing");
    std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
    rig.set_cli_path(&project.join("no-such-claude.exe").to_string_lossy());
    let ack = rig
        .ask(
            "GET_CLI_CONFIG",
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;
    assert_eq!(ack["status"], "ok");
    assert!(ack["controlResponse"].is_null());
}

/// The program a chat runs is the `cliPath` of the GLOBAL settings file, and only that: with no
/// other file anywhere, the resolved command is the one the file names.
#[tokio::test]
async fn the_global_cli_path_alone_decides_the_command() {
    let rig = Rig::new();
    let project = rig.project("proj-global-only");
    // No project settings file at all.
    assert!(!Path::new(&project)
        .join(".ai-bridge")
        .join("settings.json")
        .exists());
    for working_dir in [None, Some(project.as_str())] {
        let context = rig.services.cli.context(working_dir).await;
        assert_eq!(context.command, FAKE_CLAUDE, "{working_dir:?}");
        assert_eq!(
            context.which().map(|p| p.to_string_lossy().into_owned()),
            Some(FAKE_CLAUDE.to_owned()),
            "{working_dir:?}"
        );
    }
    // The file is the one `Paths::settings_file` names, and changing it changes the command.
    assert_eq!(
        rig.paths.settings_file(),
        rig.paths.data_dir().join("settings.js")
    );
    rig.set_cli_path("D:/elsewhere/claude.exe");
    let context = rig.services.cli.context(Some(&project)).await;
    assert_eq!(context.command, "D:/elsewhere/claude.exe");
}

// Only the guard is called in these, never a question: were the guard broken, these would be the
// tests that start a real CLI.
#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN: a chat in")]
async fn the_guard_refuses_a_rig_whose_chat_would_start_the_real_cli() {
    let rig = Rig::new();
    let project = rig.project("guarded");
    // The global settings no longer name the fake: a chat would start `claude` from the PATH.
    std::fs::write(rig.paths.settings_file(), "export default {};\n").unwrap();
    rig.assert_fake_cli(Some(&project)).await;
}

#[tokio::test]
#[should_panic(expected = "would not be confined to the rig's data directory")]
async fn the_guard_refuses_a_cli_that_could_reach_the_users_own_data_directory() {
    let rig = Rig::new();
    let project = rig.project("guarded-config");
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {} }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap()
        ),
    )
    .unwrap();
    rig.assert_fake_cli(Some(&project)).await;
}

#[tokio::test]
async fn the_guard_passes_the_rig_as_it_is_built() {
    let rig = Rig::new();
    let project = rig.project("guard-ok");
    rig.assert_fake_cli(Some(&project)).await;
    rig.assert_fake_cli(None).await;
}

/// A repository's own settings file cannot name the program: its `cliPath` is ignored, and with
/// no global value the command stays the bare `claude`, never what the project wrote.
#[tokio::test]
async fn a_project_cli_path_is_ignored() {
    let rig = Rig::new();
    let project = rig.project("proj-names-a-program");
    std::fs::write(
        Path::new(&project).join(".ai-bridge").join("settings.json"),
        json!({ "cliPath": "calc.exe", "terminalApp": "calc.exe" }).to_string(),
    )
    .unwrap();

    // The global value wins, and the project's is nowhere in the context.
    let context = rig.services.cli.context(Some(&project)).await;
    assert_eq!(context.command, FAKE_CLAUDE);
    assert_eq!(context.settings["cliPath"], FAKE_CLAUDE);

    // No global value: the default, not the project's program.
    std::fs::write(rig.paths.settings_file(), "export default {};\n").unwrap();
    let context = rig.services.cli.context(Some(&project)).await;
    assert_eq!(context.command, "claude");
    assert_eq!(context.settings["cliPath"], Value::Null);
    assert_ne!(
        context.which().and_then(|p| p.to_str().map(str::to_owned)),
        Some("calc.exe".into())
    );
}

#[tokio::test]
async fn get_detected_cli_path_is_the_configured_binary() {
    let rig = Rig::new();
    let project = rig.project("proj-detect");
    let ack = rig
        .ask("GET_DETECTED_CLI_PATH", json!({ "workingDir": project }))
        .await;
    assert_eq!(ack["path"], FAKE_CLAUDE);
}

#[tokio::test]
async fn get_version_reports_the_version_of_the_binary_a_chat_would_run() {
    let rig = Rig::new();
    let project = rig.project("proj-version");
    let ack = rig
        .ask("GET_VERSION", json!({ "workingDir": project }))
        .await;
    assert_eq!(ack["status"], "ok");
    // `claude --version` printed "2.1.4242 (Claude Code)"; the leading number is the version.
    assert_eq!(ack["cliVersion"], "2.1.4242");
    assert_eq!(ack["requiresRestart"], false);
    assert!(ack["osInfo"].as_str().is_some_and(|s| !s.is_empty()));
}

#[tokio::test]
async fn shutdown_ends_every_live_cli_and_forgets_their_registry_entries() {
    let rig = Rig::new();
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &sleeping());
    let first = rig
        .services
        .cli
        .spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--session-id", "sess-exit-1"]))
                .env(scratch.fake_env(Some(&scenario))),
        )
        .unwrap();
    let second = rig
        .services
        .cli
        .spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--session-id", "sess-exit-2"]))
                .env(scratch.fake_env(Some(&scenario))),
        )
        .unwrap();
    rig.services
        .cli
        .registry()
        .register(first.pid(), "sess-exit-1", "/p");
    rig.services
        .cli
        .registry()
        .register(second.pid(), "sess-exit-2", "/p");
    assert_eq!(rig.services.cli.live().len(), 2);

    rig.services.shutdown();

    assert!(first.wait_for(Duration::from_secs(15)).await.is_some());
    assert!(second.wait_for(Duration::from_secs(15)).await.is_some());
    wait_until_gone(first.pid());
    wait_until_gone(second.pid());
    assert!(rig.services.cli.live().is_empty());
    assert!(rig.services.cli.registry().read_entries().is_empty());
}

#[tokio::test]
async fn starting_the_services_sweeps_the_clis_a_crashed_run_left_behind() {
    let rig = Rig::new();
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &sleeping());
    // The CLI of an app that died: still running, registered, its owner gone.
    let orphan: CliChild = CliChild::spawn(
        SpawnSpec::new(
            FAKE_CLAUDE,
            strings(&["--session-id", "sess-crashed", "-p"]),
        )
        .env(scratch.fake_env(Some(&scenario))),
    )
    .unwrap();
    let dead_owner = {
        let child = CliChild::spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--version"])).env(scratch.fake_env(None)),
        )
        .unwrap();
        let pid = child.pid();
        child.wait().await;
        wait_until_gone(pid);
        pid
    };
    let dir = registry_dir(&rig.paths.data_dir());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{}.json", orphan.pid())),
        json!({
            "pid": orphan.pid(), "sessionId": "sess-crashed", "workingDir": "/p",
            "startedAt": "2026-01-01T00:00:00.000Z",
            "owner": { "pid": dead_owner, "argv1": "fake-claude" }
        })
        .to_string(),
    )
    .unwrap();

    rig.services.start().await;

    wait_until_gone(orphan.pid());
    assert!(!Path::new(&dir.join(format!("{}.json", orphan.pid()))).exists());
    rig.services.shutdown();
}
