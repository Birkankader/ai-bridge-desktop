//! The container reclaimer where it hooks in: `CliRuntime::spawn`, the funnel of every CLI the app
//! starts (`Claude.spawnWith` in the Node backend). A real child process (the fake CLI) runs while a
//! fake `docker` keeps a set of containers; what the child's lifetime does to that set is the
//! contract (`mcp-container-reclaimer.ts`).
//!
//! The unit tests in `src/mcp/reclaimer.rs` pin the ownership rules; this shows the wiring: the
//! window opens when the CLI starts, the containers that appear are noted on its registry entry
//! while it runs, and they are removed when it has exited.

use ai_bridge_core::cli::{
    CliContext, CliRuntime, Env, ExecOptions, LoadCliConfigOptions, SpawnSpec,
};
use ai_bridge_core::mcp::reclaimer::{DockerCli, McpConfigSource, McpContainerReclaimer};
use ai_bridge_core::settings::AppSettings;
use ai_bridge_core::Paths;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FAKE_CLAUDE: &str = env!("CARGO_BIN_EXE_fake-claude");

/// A docker daemon with a set of containers.
#[derive(Default)]
struct FakeDocker {
    containers: Mutex<BTreeSet<String>>,
    removed: Mutex<Vec<String>>,
    lists: Mutex<usize>,
}

impl FakeDocker {
    fn add(&self, id: &str) {
        self.containers.lock().unwrap().insert(id.to_owned());
    }

    fn removed(&self) -> Vec<String> {
        self.removed.lock().unwrap().clone()
    }

    fn lists(&self) -> usize {
        *self.lists.lock().unwrap()
    }
}

#[async_trait]
impl DockerCli for FakeDocker {
    async fn run(&self, args: &[String]) -> Result<String, String> {
        match args[0].as_str() {
            "ps" => {
                *self.lists.lock().unwrap() += 1;
                Ok(self
                    .containers
                    .lock()
                    .unwrap()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "inspect" => Ok("fixture/mcp\tserve\n".into()),
            "rm" => {
                self.removed.lock().unwrap().push(args[2].clone());
                self.containers.lock().unwrap().remove(&args[2]);
                Ok(args[2].clone())
            }
            other => panic!("unexpected docker command {other}"),
        }
    }
}

/// The configuration of a workspace that runs one MCP server in a container.
struct DockerServer;

#[async_trait]
impl McpConfigSource for DockerServer {
    async fn collect(
        &self,
        _: &ai_bridge_core::mcp::config_files::ClaudeConfig,
        _: Option<&str>,
    ) -> Vec<Value> {
        vec![json!({ "command": "docker", "args": ["run", "-i", "--rm", "fixture/mcp", "serve"] })]
    }
}

/// The environment of this process without the parent's Claude configuration and credentials: the
/// child is the fake, but nothing the tests start inherits a login.
fn clean_env() -> Env {
    let mut env = Env::from_process();
    let names: Vec<String> = env
        .iter()
        .map(|(name, _)| name.to_owned())
        .filter(|name| {
            let name = name.to_ascii_uppercase();
            name.starts_with("CLAUDE_") || name.starts_with("ANTHROPIC_") || name.contains("OAUTH")
        })
        .collect();
    for name in names {
        env.remove(&name);
    }
    env
}

struct Rig {
    dir: tempfile::TempDir,
    runtime: Arc<CliRuntime>,
    docker: Arc<FakeDocker>,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let paths = Paths::new(&home);
    let settings = Arc::new(AppSettings::new(paths.clone()));
    let runtime = CliRuntime::new(paths, settings);
    let docker = Arc::new(FakeDocker::default());
    let reclaimer = McpContainerReclaimer::new(
        docker.clone(),
        Arc::new(DockerServer),
        Arc::clone(runtime.registry()),
        &home,
    );
    reclaimer.set_note_delays(vec![Duration::from_millis(100), Duration::from_millis(400)]);
    Rig {
        dir,
        runtime: Arc::new(runtime.with_mcp_reclaimer(reclaimer)),
        docker,
    }
}

impl Rig {
    /// A CLI that lives until it is ended, registered like a chat's.
    fn spawn_cli(&self, session: &str) -> ai_bridge_core::cli::CliChild {
        let scenario = self.dir.path().join("sleeper.jsonl");
        std::fs::write(&scenario, json!({ "sleep_ms": 600_000 }).to_string()).unwrap();
        let workspace = self.dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let spec = SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(clean_env().with("FAKE_CLAUDE_SCENARIO", scenario.to_string_lossy()))
            .cwd(&workspace)
            .registered(
                self.runtime.registry(),
                session,
                &workspace.to_string_lossy(),
            );
        self.runtime.spawn(spec).expect("the fake CLI starts")
    }

    fn noted(&self, pid: u32) -> Option<Vec<String>> {
        self.runtime
            .registry()
            .read_entries()
            .into_iter()
            .find(|entry| entry.pid == pid)
            .and_then(|entry| entry.mcp_containers)
    }
}

async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn the_containers_a_cli_started_are_removed_when_it_exits_and_nothing_else_is() {
    let rig = rig();
    rig.docker.add("started-before-the-cli");
    let child = rig.spawn_cli("sess-1");
    until("the window to be populated", || rig.docker.lists() >= 1).await;

    rig.docker.add("started-by-the-cli");
    child.kill_tree_force();
    child.wait().await;

    until("the reclaim", || !rig.docker.removed().is_empty()).await;
    assert_eq!(rig.docker.removed(), ["started-by-the-cli"]);
    assert!(rig
        .docker
        .containers
        .lock()
        .unwrap()
        .contains("started-before-the-cli"));
}

#[tokio::test]
async fn the_containers_of_a_running_cli_are_written_to_its_registry_entry_for_a_crash() {
    let rig = rig();
    let child = rig.spawn_cli("sess-2");
    let pid = child.pid();
    until("the window to be populated", || rig.docker.lists() >= 1).await;

    rig.docker.add("alive-1");
    until("the container to be noted", || rig.noted(pid).is_some()).await;
    assert_eq!(rig.noted(pid).unwrap(), ["alive-1"]);

    // The app dies hard here: nothing removes the container, but the next start's sweep has its id.
    child.kill_tree_force();
    child.wait().await;
}

#[tokio::test]
async fn shutting_down_waits_for_the_reclaims_the_exits_just_started() {
    let rig = rig();
    let child = rig.spawn_cli("sess-3");
    until("the window to be populated", || rig.docker.lists() >= 1).await;
    rig.docker.add("born-during");

    // What `Services::shutdown` does: end every CLI, then wait for the reclaims to finish.
    assert_eq!(rig.runtime.shutdown(), 1);
    child.wait().await;
    rig.runtime
        .mcp_reclaimer()
        .drain(Duration::from_secs(10))
        .await;

    assert_eq!(rig.docker.removed(), ["born-during"]);
}

#[tokio::test]
async fn a_cli_with_no_docker_server_configured_never_touches_docker() {
    struct NoDocker;
    #[async_trait]
    impl McpConfigSource for NoDocker {
        async fn collect(
            &self,
            _: &ai_bridge_core::mcp::config_files::ClaudeConfig,
            _: Option<&str>,
        ) -> Vec<Value> {
            vec![json!({ "command": "npx", "args": ["some-mcp-server"] })]
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path());
    let runtime = CliRuntime::new(paths.clone(), Arc::new(AppSettings::new(paths)));
    let docker = Arc::new(FakeDocker::default());
    let reclaimer = McpContainerReclaimer::new(
        docker.clone(),
        Arc::new(NoDocker),
        Arc::clone(runtime.registry()),
        dir.path(),
    );
    let runtime = runtime.with_mcp_reclaimer(reclaimer);
    let child = runtime
        .spawn(SpawnSpec::new(FAKE_CLAUDE, vec!["--version".into()]))
        .unwrap();
    child.wait().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(docker.lists(), 0);
    assert!(docker.removed().is_empty());
}

// --- the other ways the app starts the CLI -------------------------------------------------------
//
// `Claude.spawnWith` followed every CLI the backend started. The rewind, the Fable probe and the
// catalogue probe each start one (and with it the workspace's MCP servers), so each goes through the
// funnel that follows it: `CliRuntime::exec` for the commands that run to the end, and the spawner
// the catalogue probe is handed for the one that is read as it runs.

impl Rig {
    /// The context of a request about the rig's workspace, with the fake as the CLI: the global
    /// `cliPath` of the sandbox home, and an environment without the parent's login.
    async fn fake_context(&self, scenario: &[Value]) -> (CliContext, std::path::PathBuf) {
        let workspace = self.dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let data = self.dir.path().join("home").join(".ai-bridge");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("settings.js"),
            format!(
                "export default {{ cliPath: {} }};\n",
                serde_json::to_string(FAKE_CLAUDE).unwrap()
            ),
        )
        .unwrap();
        let steps: Vec<String> = scenario.iter().map(Value::to_string).collect();
        let scenario_file = self.dir.path().join("scenario.jsonl");
        std::fs::write(&scenario_file, steps.join("\n")).unwrap();
        let mut context = self
            .runtime
            .context(Some(&workspace.to_string_lossy()))
            .await;
        // The guard of every test that starts a CLI: it is the fake, and it carries no login.
        assert_eq!(
            context.command, FAKE_CLAUDE,
            "REFUSING TO RUN a CLI that is not the fake"
        );
        context.env = clean_env().with("FAKE_CLAUDE_SCENARIO", scenario_file.to_string_lossy());
        (context, workspace)
    }

    /// Add a container once the window of the CLI in flight has been opened (a snapshot taken).
    fn add_when_window_is_open(&self, id: &'static str) -> tokio::task::JoinHandle<()> {
        let docker = self.docker.clone();
        tokio::spawn(async move {
            until("the window to be populated", || docker.lists() >= 1).await;
            docker.add(id);
        })
    }
}

fn sleeping() -> Vec<Value> {
    vec![json!({ "sleep_ms": 600_000 })]
}

#[tokio::test]
async fn a_cli_command_that_runs_to_the_end_is_followed_by_the_reclaimer() {
    let rig = rig();
    // A short command like `--rewind-files`: it runs for a while, then ends by itself.
    let (context, _) = rig.fake_context(&[json!({ "sleep_ms": 1500 })]).await;
    let adder = rig.add_when_window_is_open("born-during-the-command");

    let output = rig
        .runtime
        .exec(&context, &[], ExecOptions::default())
        .await;

    assert!(output.is_ok(), "{output:?}");
    adder.await.unwrap();
    // `exec` returns after the reclaim: nothing is left to wait for.
    assert_eq!(rig.docker.removed(), ["born-during-the-command"]);
}

#[tokio::test]
async fn a_command_the_caller_stopped_waiting_for_still_has_its_containers_removed() {
    let rig = rig();
    let (context, _) = rig.fake_context(&sleeping()).await;
    let runtime = Arc::clone(&rig.runtime);
    let task = tokio::spawn(async move {
        let _ = runtime
            .exec(
                &context,
                &[],
                ExecOptions {
                    timeout: Some(Duration::from_secs(60)),
                    ..ExecOptions::default()
                },
            )
            .await;
    });
    until("the window to be populated", || rig.docker.lists() >= 1).await;
    rig.docker.add("born-before-the-cancel");
    // The panel closed: the request is dropped, which ends the CLI, and the reclaim is still owed.
    task.abort();
    let _ = task.await;
    rig.runtime
        .mcp_reclaimer()
        .drain(Duration::from_secs(10))
        .await;
    assert_eq!(rig.docker.removed(), ["born-before-the-cancel"]);
}

#[tokio::test]
async fn the_catalogue_probe_is_followed_by_the_reclaimer_too() {
    let rig = rig();
    let scenario = vec![
        // Long enough for the window to be open before the CLI answers.
        json!({ "sleep_ms": 1500 }),
        json!({ "expect": { "type": "control_request", "request": { "subtype": "initialize" } } }),
        json!({ "emit": { "type": "control_response", "response": {
            "subtype": "success", "request_id": "$stdin.request_id",
            "response": {
                "commands": [], "agents": [], "output_style": "default",
                "available_output_styles": [], "models": [],
                "account": { "email": "", "subscriptionType": "" }, "pid": 1
            } } } }),
        json!({ "sleep_ms": 600_000 }),
    ];
    let (context, workspace) = rig.fake_context(&scenario).await;
    let adder = rig.add_when_window_is_open("born-during-the-probe");

    let config = rig
        .runtime
        .load_cli_config(
            &context,
            &workspace.to_string_lossy(),
            LoadCliConfigOptions::default(),
        )
        .await;

    assert!(config.is_some(), "the fake answered the probe");
    adder.await.unwrap();
    // The probe ended its CLI; the exit of that CLI is what removes the container.
    until("the reclaim", || !rig.docker.removed().is_empty()).await;
    assert_eq!(rig.docker.removed(), ["born-during-the-probe"]);
}
