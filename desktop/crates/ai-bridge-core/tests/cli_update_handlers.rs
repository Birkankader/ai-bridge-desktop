//! `GET_CLI_UPDATE_INFO`, `UPDATE_CLI`, `PROBE_FABLE_AVAILABILITY` and the account watch
//! (`CLI_ACCOUNT_CHANGED`) against the fake CLI (`src/bin/fake-claude.rs`): no network, no real
//! `claude`, no Node, no npm.
//!
//! The install method is read from where the CLI lives, so each project gets its own copy of the fake
//! at the place that spells "native installer" (`<home>/.claude/local/claude`), and its scenario and
//! records live in the project's own `.fake-claude/` folder (the fake reads them from its working
//! directory, which is the project). The registry lookup of the available versions is replaced; the
//! update command itself is the real runner running the fake.

mod cli_support;

use ai_bridge_core::cli_update::plan::{DistTags, UpdateCommand};
use ai_bridge_core::cli_update::{RunnerError, SystemUpdateRunner, UpdateOutput, UpdateRunner};
use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use cli_support::{
    assert_fake_cli, isolate_process_environment, read_jsonl, remove_dir_retrying, CLAUDE_CONFIG,
    FAKE_CLAUDE,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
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
    broadcasts: Mutex<Vec<Envelope>>,
}

impl Sink for Recorder {
    fn send_to(&self, _connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent.lock().unwrap().push(envelope);
        Ok(())
    }
    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.broadcasts.lock().unwrap().push(envelope);
        Ok(())
    }
}

/// The version every fake CLI of this binary prints for `--version`. Set once, before any CLI of
/// this binary starts (the environment is shared by its tests).
fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| std::env::set_var("FAKE_CLAUDE_VERSION", "2.1.4242 (Claude Code)"));
}

/// The npm registry stand-in: fixed dist-tags; the update command is the real runner's.
struct FixedTags {
    tags: DistTags,
    lookups: Mutex<usize>,
}

#[async_trait]
impl UpdateRunner for FixedTags {
    async fn dist_tags(&self) -> DistTags {
        *self.lookups.lock().unwrap() += 1;
        self.tags.clone()
    }

    async fn run(
        &self,
        context: &ai_bridge_core::cli::CliContext,
        command: &UpdateCommand,
    ) -> Result<UpdateOutput, RunnerError> {
        SystemUpdateRunner.run(context, command).await
    }
}

struct Project {
    dir: PathBuf,
}

impl Project {
    fn path(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }

    /// What the fake CLI of this project replays when it is started with other than `--version`.
    fn scenario(&self, steps: &[Value]) {
        let text: Vec<String> = steps.iter().map(Value::to_string).collect();
        std::fs::write(
            self.dir.join(".fake-claude").join("scenario.jsonl"),
            text.join("\n") + "\n",
        )
        .unwrap();
    }

    /// The starts of this project's fake CLI, oldest first.
    fn records(&self) -> Vec<Value> {
        read_jsonl(&self.dir.join(".fake-claude").join("record.jsonl"))
    }

    /// The starts that were not a `--version` probe.
    fn runs(&self) -> Vec<Value> {
        self.records()
            .into_iter()
            .filter(|r| r["argv"][0] != "--version")
            .collect()
    }
}

struct Rig {
    /// The rig's folder. Everything of the rig lives in it, the fake CLIs it starts included, so it is
    /// removed by `Rig::drop`, after those are ended (see there), and not by this field's own drop,
    /// which tries once and ignores a failure.
    dir: tempfile::TempDir,
    paths: Paths,
    services: Arc<Services>,
    sink: Arc<Recorder>,
    tags: Arc<FixedTags>,
    /// Whether a test has named a CLI (so the guard applies to what it asks).
    cli_named: std::sync::atomic::AtomicBool,
}

impl Rig {
    fn new() -> Self {
        init();
        isolate_process_environment(&[]);
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"));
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
        let tags = Arc::new(FixedTags {
            tags: DistTags {
                stable: Some("2.1.5000".into()),
                latest: Some("2.9.0".into()),
            },
            lookups: Mutex::new(0),
        });
        services.cli_update.set_runner(tags.clone());
        Self {
            dir,
            paths,
            services,
            sink,
            tags,
            cli_named: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// The CLI's own data directory: a folder of this rig, so that whatever runs here reads and
    /// writes nothing of the real `~/.claude`.
    fn claude_config(&self) -> PathBuf {
        self.paths.home().parent().unwrap().join(CLAUDE_CONFIG)
    }

    /// `<the CLI's data directory>/.claude.json`, where the CLI keeps its account.
    fn claude_json(&self) -> PathBuf {
        self.claude_config().join(".claude.json")
    }

    /// The guard of every question that can start a CLI.
    async fn assert_fake_cli(&self, working_dir: Option<&str>) {
        assert_fake_cli(
            &self.services,
            working_dir,
            self.paths.home().parent().unwrap(),
            &self.claude_config(),
            &[],
        )
        .await;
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
        self.cli_named
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// A project folder, and the global `cliPath` set to a copy of the fake CLI at `relative` under
    /// the home directory.
    fn project(&self, name: &str, relative: &str) -> Project {
        let cli = self.paths.home().join(relative);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::copy(FAKE_CLAUDE, &cli).unwrap();
        self.set_cli_path(&cli.to_string_lossy());
        let dir = self.paths.home().join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(dir.join(".fake-claude")).unwrap();
        Project { dir }
    }

    /// The native installer's place, as the update detection spells it.
    fn native_project(&self, name: &str) -> Project {
        let file = if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        };
        self.project(name, &format!(".claude/local/{file}"))
    }

    fn router(&self) -> Arc<Router> {
        let mut router = Router::new(self.services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        Arc::new(router)
    }

    async fn ask(&self, kind: &str, payload: Value) -> Value {
        // Before anything is started: the app must resolve the fake, or a real `claude` on the
        // PATH could run.
        if self.cli_named.load(std::sync::atomic::Ordering::SeqCst) {
            self.assert_fake_cli(payload["workingDir"].as_str()).await;
        }
        let router = self.router();
        let message =
            Envelope::from_value(json!({ "type": kind, "requestId": "q1", "payload": payload }))
                .unwrap();
        let before = self.sink.sent.lock().unwrap().len();
        router.handle("main", message).await;
        let sent = self.sink.sent.lock().unwrap();
        let answer = sent[before..]
            .iter()
            .find(|e| e.request_id.as_deref() == Some("q1"))
            .unwrap_or_else(|| panic!("no answer to {kind}"));
        assert_eq!(answer.kind, "ACK", "never an ERROR: {answer:?}");
        answer.payload.clone().unwrap()
    }

    fn account_changes(&self) -> usize {
        self.sink
            .broadcasts
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind == "CLI_ACCOUNT_CHANGED")
            .count()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // The CLIs a test started run from a copy of the fake inside the folder, and a test that fails
        // (or just does not call `shutdown`) leaves them going. Windows refuses to remove the file of
        // a program that is still running, and `TempDir`'s own drop tries once and ignores that: a
        // folder of the rig (`home/.claude/local/claude.exe`, `home/account/.fake-claude/*`) stayed
        // behind under load. So they are ended first, and the folder is removed again until the last
        // of them has let go of it.
        self.services.shutdown();
        remove_dir_retrying(self.dir.path());
    }
}

/// Poll until `condition` holds. Async: the debounce of the account watch runs on this test's own
/// (single-threaded) runtime, which a blocking wait would starve.
async fn wait_until(what: &str, limit: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + limit;
    while !condition() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn keys(ack: &Value) -> Vec<&str> {
    ack.as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[tokio::test]
async fn the_info_of_a_native_install_names_the_version_the_channel_and_what_could_be_updated_to() {
    let rig = Rig::new();
    let project = rig.native_project("info");
    let ack = rig
        .ask(
            "GET_CLI_UPDATE_INFO",
            json!({ "workingDir": project.path() }),
        )
        .await;

    assert_eq!(
        keys(&ack),
        [
            "requestId",
            "status",
            "cliVersion",
            "packageManager",
            "updateMode",
            "stable",
            "latest",
            "updatable"
        ]
    );
    assert_eq!(ack["requestId"], "q1");
    assert_eq!(ack["status"], "ok");
    // `claude --version` of the fake printed "2.1.4242 (Claude Code)".
    assert_eq!(ack["cliVersion"], "2.1.4242");
    assert_eq!(ack["packageManager"], "native");
    assert_eq!(ack["updateMode"], "simple");
    assert_eq!(ack["stable"], "2.1.5000");
    assert_eq!(ack["latest"], "2.9.0");
    assert_eq!(ack["updatable"], true);
    assert_eq!(*rig.tags.lookups.lock().unwrap(), 1);
}

#[tokio::test]
async fn an_unattributable_install_skips_the_registry_and_offers_nothing() {
    let rig = Rig::new();
    // Not where any installer puts it.
    let file = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let project = rig.project("unknown", &format!("somewhere/else/{file}"));
    let ack = rig
        .ask(
            "GET_CLI_UPDATE_INFO",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(ack["packageManager"], "unknown");
    assert_eq!(ack["updateMode"], "none");
    assert_eq!(ack["updatable"], false);
    assert!(ack["latest"].is_null());
    assert_eq!(*rig.tags.lookups.lock().unwrap(), 0);

    let ack = rig
        .ask("UPDATE_CLI", json!({ "workingDir": project.path() }))
        .await;
    assert_eq!(ack["status"], "error");
    assert_eq!(
        ack["error"],
        "This install method (unknown) has no automatic update path. Update it the way you installed it."
    );
    assert!(project.runs().is_empty(), "nothing was run");
}

#[tokio::test]
async fn updating_a_native_install_runs_claude_update_and_reports_the_version_it_ends_on() {
    let rig = Rig::new();
    let project = rig.native_project("native-update");
    project.scenario(&[json!({ "emit_raw": "Successfully updated to 2.9.0" })]);

    // The UI's version is ignored by a SIMPLE install.
    let ack = rig
        .ask(
            "UPDATE_CLI",
            json!({ "workingDir": project.path(), "version": "2.1.185" }),
        )
        .await;
    assert_eq!(keys(&ack), ["requestId", "status", "newVersion"]);
    assert_eq!(ack["status"], "ok");
    assert_eq!(ack["newVersion"], "2.1.4242");

    let runs = project.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["argv"], json!(["update"]));
}

#[tokio::test]
async fn a_permission_failure_of_the_update_hands_the_user_the_command_to_run_in_a_terminal() {
    let rig = Rig::new();
    let project = rig.native_project("native-denied");
    project.scenario(&[
        json!({ "stderr": "EACCES: permission denied, rename '/usr/local/bin/claude'" }),
        json!({ "exit": 1 }),
    ]);
    let ack = rig
        .ask("UPDATE_CLI", json!({ "workingDir": project.path() }))
        .await;
    assert_eq!(keys(&ack), ["requestId", "status", "error"]);
    assert_eq!(ack["status"], "error");
    let error = ack["error"].as_str().unwrap();
    assert!(error.contains("Run it yourself in a terminal"), "{error}");
    let command = if cfg!(windows) {
        "claude update"
    } else {
        "sudo claude update"
    };
    assert!(error.contains(&format!("    {command}\n")), "{error}");
    assert!(
        error.ends_with(
            "(original error: EACCES: permission denied, rename '/usr/local/bin/claude')"
        ),
        "{error}"
    );
}

#[tokio::test]
async fn any_other_failure_of_the_update_is_what_the_command_printed() {
    let rig = Rig::new();
    let project = rig.native_project("native-failed");
    project.scenario(&[
        json!({ "stderr": "could not reach the update server" }),
        json!({ "exit": 2 }),
    ]);
    let ack = rig
        .ask("UPDATE_CLI", json!({ "workingDir": project.path() }))
        .await;
    assert_eq!(ack["status"], "error");
    assert_eq!(ack["error"], "could not reach the update server");

    // Nothing printed at all: the exit code is the whole story.
    project.scenario(&[json!({ "exit": 3 })]);
    let ack = rig
        .ask("UPDATE_CLI", json!({ "workingDir": project.path() }))
        .await;
    assert_eq!(ack["status"], "error");
    assert_eq!(ack["error"], "Command failed with exit code 3");
}

fn result_line(subtype: &str, is_error: bool) -> Value {
    json!({ "emit": { "type": "result", "subtype": subtype, "is_error": is_error, "result": "OK" } })
}

#[tokio::test]
async fn the_fable_probe_runs_one_cheap_call_in_the_project_and_remembers_the_answer() {
    let rig = Rig::new();
    let project = rig.native_project("fable");
    project.scenario(&[
        json!({ "emit": { "type": "system", "subtype": "hook_started" } }),
        result_line("success", false),
    ]);

    let ack = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(
        keys(&ack),
        ["requestId", "status", "available", "checkedAt", "fromCache"]
    );
    assert_eq!(ack["status"], "ok");
    assert_eq!(ack["available"], true);
    assert_eq!(ack["fromCache"], false);
    assert!(ack["checkedAt"].as_u64().unwrap() > 1_700_000_000_000);

    // One real call, with the cheap flags, and no MCP server loaded.
    let runs = project.runs();
    assert_eq!(runs.len(), 1);
    let argv: Vec<&str> = runs[0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(
        argv,
        [
            "-p",
            "Say OK",
            "--model",
            "fable",
            "--effort",
            "low",
            "--exclude-dynamic-system-prompt-sections",
            "--no-session-persistence",
            "--output-format",
            "json",
            "--strict-mcp-config"
        ]
    );
    assert!(
        runs[0]["cwd"].as_str().unwrap().ends_with("fable"),
        "the probe ran in the project: {}",
        runs[0]["cwd"]
    );

    // The next question is answered from the cache, without a second paid call...
    let again = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(again["available"], true);
    assert_eq!(again["fromCache"], true);
    assert_eq!(again["checkedAt"], ack["checkedAt"]);
    assert_eq!(project.runs().len(), 1);

    // ...unless the page forces it.
    let forced = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path(), "force": true }),
        )
        .await;
    assert_eq!(forced["fromCache"], false);
    assert_eq!(project.runs().len(), 2);
}

#[tokio::test]
async fn an_account_without_fable_is_unavailable_and_that_is_cached_too() {
    let rig = Rig::new();
    let project = rig.native_project("no-fable");
    project.scenario(&[
        result_line("error_during_execution", true),
        json!({ "exit": 1 }),
    ]);
    let ack = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(ack["status"], "ok");
    assert_eq!(ack["available"], false);
    let again = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(again["available"], false);
    assert_eq!(again["fromCache"], true);
    assert_eq!(project.runs().len(), 1);

    // A new account is another verdict.
    rig.services.cli_update.invalidate_fable_probe();
    project.scenario(&[result_line("success", false)]);
    let after = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(after["available"], true);
    assert_eq!(after["fromCache"], false);
}

// Only the guard is called in these, never a question: were the guard broken, these would be the
// tests that start a real CLI.
#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN: a chat in")]
async fn the_guard_refuses_a_rig_whose_chat_would_start_the_real_cli() {
    let rig = Rig::new();
    let project = rig.native_project("guarded");
    // The global settings no longer name the fake: a chat would start `claude` from the PATH.
    std::fs::write(rig.paths.settings_file(), "export default {};\n").unwrap();
    rig.assert_fake_cli(Some(&project.path())).await;
}

#[tokio::test]
#[should_panic(expected = "would not be confined to the rig's data directory")]
async fn the_guard_refuses_a_cli_that_could_reach_the_users_own_data_directory() {
    let rig = Rig::new();
    let project = rig.native_project("guarded-config");
    let cli = rig
        .paths
        .home()
        .join(".claude/local")
        .join(if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        });
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {} }};\n",
            serde_json::to_string(&cli.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    rig.assert_fake_cli(Some(&project.path())).await;
}

#[tokio::test]
async fn the_guard_passes_the_rig_as_it_is_built() {
    let rig = Rig::new();
    let project = rig.native_project("guard-ok");
    rig.assert_fake_cli(Some(&project.path())).await;
}

#[tokio::test]
async fn a_missing_cli_fails_the_fable_probe_closed() {
    let rig = Rig::new();
    let project = rig.paths.home().join("missing");
    std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
    rig.set_cli_path(&project.join("no-such-claude.exe").to_string_lossy());
    let ack = rig
        .ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.to_string_lossy() }),
        )
        .await;
    assert_eq!(ack["status"], "ok");
    assert_eq!(ack["available"], false);
}

fn config_scenario() -> Vec<Value> {
    vec![
        json!({ "expect": { "type": "control_request", "request": { "subtype": "initialize" } } }),
        json!({ "emit": { "type": "control_response", "response": {
            "subtype": "success", "request_id": "$stdin.request_id",
            "response": {
                "commands": [], "agents": [], "output_style": "default",
                "available_output_styles": [], "models": [],
                "account": { "email": "me@example.com", "subscriptionType": "Pro" }, "pid": 1
            } } } }),
        json!({ "sleep_ms": 600_000 }),
    ]
}

fn signed_in(uuid: &str) -> String {
    json!({
        "numStartups": 3,
        "oauthAccount": {
            "accountUuid": uuid, "emailAddress": format!("{uuid}@example.com"),
            "organizationUuid": "org-1", "displayName": "Ada"
        }
    })
    .to_string()
}

fn probes(project: &Project) -> usize {
    project
        .records()
        .iter()
        .filter(|r| r["argv"][0] == "-p")
        .count()
}

// The whole path: the catalogue load names the CLI's config file, the CLI signs in as someone else,
// every window is told, and the catalogue loaded under the old account is forgotten.
#[tokio::test]
async fn another_account_in_the_cli_config_is_pushed_and_the_catalogue_is_loaded_again() {
    let rig = Rig::new();
    let project = rig.native_project("account");
    project.scenario(&config_scenario());
    let config_file = rig.claude_json();
    std::fs::write(&config_file, signed_in("a")).unwrap();

    let load = || rig.ask("GET_CLI_CONFIG", json!({ "workingDir": project.path() }));
    load().await;
    assert_eq!(probes(&project), 1);
    // Cached within 30 seconds: this is what the account change has to break.
    load().await;
    assert_eq!(probes(&project), 1);

    // The watch exists and has read the account it starts from.
    assert_eq!(rig.services.account_watch.watching(), 1);
    tokio::time::sleep(Duration::from_millis(400)).await;

    // The CLI refreshes the profile in place: the same account, nothing to push.
    std::fs::write(&config_file, signed_in("a").replace("Ada", "Ada L.")).unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    assert_eq!(rig.account_changes(), 0);

    // `claude auth login` as another account.
    std::fs::write(&config_file, signed_in("b")).unwrap();
    wait_until("CLI_ACCOUNT_CHANGED", Duration::from_secs(20), || {
        rig.account_changes() >= 1
    })
    .await;
    assert_eq!(rig.account_changes(), 1);
    let pushed = rig
        .sink
        .broadcasts
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.kind == "CLI_ACCOUNT_CHANGED")
        .cloned()
        .unwrap();
    assert_eq!(pushed.payload, Some(json!({})));

    // Forgotten: the next load asks the CLI again.
    load().await;
    assert_eq!(probes(&project), 2);
    rig.services.shutdown();
}

// INFO-10 of R7f: `desktop-test` under load left a folder of this file's rig behind
// (`home/.claude/local/claude.exe`, `home/account/.fake-claude/*`). The rig's folder is where the fake
// CLIs it starts live, and Windows does not remove the file of a program that is still running, so the
// removal at the end of a test failed when a CLI was still going down (or the test failed before it
// ended them, or never did). The rig ends its CLIs and removes the folder until it is gone.
//
// Here a CLI of the rig's folder is running when the rig is dropped and goes down 400 ms later: the
// folder must be gone when the drop returns (it was left behind: `TempDir` tries once).
#[tokio::test]
async fn a_rig_leaves_no_folder_behind_when_a_cli_it_started_is_still_going_down() {
    let rig = Rig::new();
    let project = rig.native_project("leftover");
    project.scenario(&[json!({ "sleep_ms": 600_000 })]);
    let cli = rig
        .paths
        .home()
        .join(".claude")
        .join("local")
        .join(if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        });
    let mut child = std::process::Command::new(&cli)
        .current_dir(&project.dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(
        ai_bridge_core::cli::process_tree::pid_state(child.id()),
        ai_bridge_core::cli::process_tree::PidState::Alive,
        "the CLI is not running: this test would not reach its case"
    );
    let folder = rig.dir.path().to_path_buf();

    // The CLI goes down 400 ms from now, while the rig is being dropped.
    let ender = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        let _ = child.kill();
        let _ = child.wait();
    });
    drop(rig);
    ender.join().unwrap();

    assert!(
        !folder.exists(),
        "the rig's folder was left behind: {folder:?}"
    );
}

#[tokio::test]
async fn the_account_change_also_forgets_the_fable_verdict_of_the_old_account() {
    let rig = Rig::new();
    let project = rig.native_project("account-fable");
    let config_file = rig.claude_json();
    std::fs::write(&config_file, signed_in("a")).unwrap();
    let fable = || {
        rig.ask(
            "PROBE_FABLE_AVAILABILITY",
            json!({ "workingDir": project.path() }),
        )
    };

    // The first account can select Fable.
    project.scenario(&[result_line("success", false)]);
    assert_eq!(fable().await["available"], true);
    assert_eq!(fable().await["fromCache"], true);

    // A catalogue load names the config file, so the watch starts.
    project.scenario(&config_scenario());
    rig.ask("GET_CLI_CONFIG", json!({ "workingDir": project.path() }))
        .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    std::fs::write(&config_file, signed_in("b")).unwrap();
    wait_until("CLI_ACCOUNT_CHANGED", Duration::from_secs(20), || {
        rig.account_changes() >= 1
    })
    .await;

    // The second account cannot: the old verdict must not leak.
    project.scenario(&[
        result_line("error_during_execution", true),
        json!({ "exit": 1 }),
    ]);
    let after = fable().await;
    assert_eq!(after["fromCache"], false);
    assert_eq!(after["available"], false);
    rig.services.shutdown();
}

// The package managers go through the shared launcher runner: every argument arrives as one
// argument (no shell tokenizes a space), and what they print is what a failure is reported by.
#[tokio::test]
async fn the_real_runner_hands_a_package_manager_its_arguments_intact() {
    let rig = Rig::new();
    let project = rig.native_project("runner");
    let context = rig.services.cli.context(Some(&project.path())).await;
    let command = UpdateCommand {
        command: FAKE_CLAUDE.to_owned(),
        args: [
            "--fake-echo-argv",
            "install",
            "-g",
            "@anthropic-ai/claude-code@2.1.185",
            "a b",
        ]
        .map(String::from)
        .to_vec(),
    };
    let output = SystemUpdateRunner.run(&context, &command).await.unwrap();
    assert!(output.ok);
    let echoed: Vec<String> = serde_json::from_str(&output.output).unwrap();
    assert_eq!(
        echoed,
        ["install", "-g", "@anthropic-ai/claude-code@2.1.185", "a b"]
    );

    // A launcher that cannot start is not ok.
    let missing = UpdateCommand {
        command: project
            .dir
            .join("no-such-launcher")
            .to_string_lossy()
            .into_owned(),
        args: vec![],
    };
    let output = SystemUpdateRunner.run(&context, &missing).await.unwrap();
    assert!(!output.ok);
}
