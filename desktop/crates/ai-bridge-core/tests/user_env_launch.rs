//! The Windows user environment on its way to a CLI: the startup re-read holds every CLI launch,
//! what it read is in the environment of the CLI that starts afterwards, and a save reaches the
//! next one - against the fake CLI, with an in-memory registry. No real registry, no network.
//!
//! Everything here shares the environment of the test process (that is where the values go), so it
//! is ONE test, in this binary alone, and it puts the environment back as it found it.

mod cli_support;

use ai_bridge_core::cli::ExecOptions;
use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::user_env::{
    launch_gate, ProcessEnv, Snapshot, UserEnv, UserEnvError, UserEnvStore, Values,
    CONNECTION_ENV_KEYS,
};
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use cli_support::{
    assert_fake_cli, isolate_process_environment, read_jsonl, CLAUDE_CONFIG, FAKE_CLAUDE,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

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
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        Ok(vec![])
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

/// An in-memory registry whose FIRST read waits until the test lets it go: a startup re-read that
/// takes a while.
struct SlowRegistry {
    user: Mutex<HashMap<String, String>>,
    first_read: Mutex<Option<mpsc::Receiver<()>>>,
    reads: Mutex<usize>,
}

impl UserEnvStore for SlowRegistry {
    fn read(&self) -> Result<Snapshot, UserEnvError> {
        if let Some(release) = self.first_read.lock().unwrap().take() {
            let _ = release.recv_timeout(Duration::from_secs(30));
        }
        *self.reads.lock().unwrap() += 1;
        let user = self.user.lock().unwrap();
        let mut values = Values::default();
        for (slot, key) in values.iter_mut().zip(CONNECTION_ENV_KEYS) {
            *slot = user.get(key).cloned();
        }
        Ok(Snapshot {
            values,
            machine: Values::default(),
        })
    }

    fn write(&self, key: &str, value: &str) -> Result<(), UserEnvError> {
        let mut user = self.user.lock().unwrap();
        if value.is_empty() {
            user.remove(key);
        } else {
            user.insert(key.to_owned(), value.to_owned());
        }
        Ok(())
    }

    fn broadcast_change(&self) {}
}

#[tokio::test]
async fn a_cli_started_after_the_refresh_or_a_save_inherits_the_connection_values() {
    // The parent's Claude configuration and credentials do not reach the CLIs started here. The
    // connection variables are this test's own subject and it manages them itself, below.
    isolate_process_environment(&CONNECTION_ENV_KEYS);
    let previous: Vec<_> = CONNECTION_ENV_KEYS
        .iter()
        .map(|key| (*key, std::env::var_os(key)))
        .collect();
    for key in CONNECTION_ENV_KEYS {
        std::env::remove_var(key);
    }

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("home"));
    std::fs::create_dir_all(paths.home()).unwrap();
    let sink = Arc::new(Recorder::default());
    let mut services = Services::new(
        paths.clone(),
        Arc::new(NullHost),
        sink.clone(),
        AppInfo {
            version: "0.0.0-test".into(),
            client_info: "test".into(),
        },
    );

    // The registry, with a start-up read that is slow.
    let (release, first_read) = mpsc::channel();
    let registry = Arc::new(SlowRegistry {
        user: Mutex::new(HashMap::from([
            (
                "ANTHROPIC_BASE_URL".to_owned(),
                "https://office.example".to_owned(),
            ),
            ("ANTHROPIC_MODEL".to_owned(), "office-model".to_owned()),
        ])),
        first_read: Mutex::new(Some(first_read)),
        reads: Mutex::new(0),
    });
    Arc::get_mut(&mut services)
        .expect("services are not shared yet")
        .user_env = Arc::new(UserEnv::new(registry.clone(), Arc::new(ProcessEnv), true));

    // A project whose CLI is the fake; it records its start, environment included.
    let project = paths.home().join("proj");
    std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
    std::fs::create_dir_all(project.join(".fake-claude")).unwrap();
    // The CLI is named in the global settings (a project cannot name a program for the app to run),
    // and its own data directory is a folder of this test, never the user's `~/.claude`.
    let claude_config = dir.path().join(CLAUDE_CONFIG);
    std::fs::create_dir_all(paths.data_dir()).unwrap();
    std::fs::create_dir_all(&claude_config).unwrap();
    std::fs::write(
        paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }} }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap(),
            serde_json::to_string(&claude_config.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    let project_path = project.to_string_lossy().into_owned();
    // Before any CLI starts: the app resolves the fake, confined to this test's folder, with none
    // of the parent's Claude credentials (the connection variables are the ones this test sets).
    assert_fake_cli(
        &services,
        Some(&project_path),
        dir.path(),
        &claude_config,
        &CONNECTION_ENV_KEYS,
    )
    .await;
    let recorded_env = |index: usize| -> HashMap<String, Value> {
        let records = read_jsonl(&project.join(".fake-claude").join("record.jsonl"));
        records[index]["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };

    // 1. Startup: the re-read begins and shuts the gate. A launch waits.
    services.user_env.refresh_at_startup();
    assert_eq!(launch_gate().holds(), 1);
    let waiting = tokio::time::timeout(
        Duration::from_millis(400),
        services.cli.context(Some(&project_path)),
    )
    .await;
    assert!(
        waiting.is_err(),
        "a launch went ahead of the startup re-read"
    );

    // 2. The re-read ends: the launch goes ahead, and its environment has the values.
    release.send(()).unwrap();
    let context = tokio::time::timeout(
        Duration::from_secs(20),
        services.cli.context(Some(&project_path)),
    )
    .await
    .expect("the launch went ahead once the re-read ended");
    assert_eq!(launch_gate().holds(), 0);
    assert_eq!(
        context.env.get("ANTHROPIC_BASE_URL"),
        Some("https://office.example")
    );
    context
        .exec(&["--print-env".to_owned()], ExecOptions::default())
        .await
        .unwrap();
    let env = recorded_env(0);
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://office.example");
    assert_eq!(env["ANTHROPIC_MODEL"], "office-model");
    assert!(
        !env.contains_key("ANTHROPIC_AUTH_TOKEN"),
        "unset stays unset"
    );

    // 3. A save through the page's message reaches the next CLI.
    let mut router = Router::new(services.clone());
    ai_bridge_core::handlers::register_all(&mut router);
    let router = Arc::new(router);
    for (key, value) in [
        ("ANTHROPIC_AUTH_TOKEN", "fixture-only-token"),
        ("ANTHROPIC_MODEL", ""),
    ] {
        router
            .handle(
                "main",
                Envelope::from_value(json!({
                    "type": "SAVE_WINDOWS_USER_ENV", "requestId": "s1",
                    "payload": { "key": key, "value": value }
                }))
                .unwrap(),
            )
            .await;
    }
    let acks: Vec<Value> = sink
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.payload.clone().unwrap())
        .collect();
    assert_eq!(acks.len(), 2);
    assert!(acks
        .iter()
        .all(|ack| *ack == json!({ "requestId": "s1", "status": "ok" })));

    let context = services.cli.context(Some(&project_path)).await;
    context
        .exec(&["--print-env".to_owned()], ExecOptions::default())
        .await
        .unwrap();
    let env = recorded_env(1);
    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "fixture-only-token");
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://office.example");
    assert!(
        !env.contains_key("ANTHROPIC_MODEL"),
        "a cleared value is gone from the next CLI"
    );
    // The registry kept what was not saved, and what the page cleared is gone from it too.
    assert_eq!(
        registry
            .user
            .lock()
            .unwrap()
            .get("ANTHROPIC_BASE_URL")
            .map(String::as_str),
        Some("https://office.example")
    );
    assert!(!registry
        .user
        .lock()
        .unwrap()
        .contains_key("ANTHROPIC_MODEL"));

    for (key, value) in previous {
        match value {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
    }
}
