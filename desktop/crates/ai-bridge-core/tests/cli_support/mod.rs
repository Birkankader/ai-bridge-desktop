//! Shared helpers of the `cli_*` integration tests: the fake CLI, its scenarios and records, and
//! waiting for processes to appear or disappear. No test here needs a real `claude`, a network or
//! Node (ADR section 5.5); see `src/bin/fake-claude.rs` for the scenario format.
#![allow(dead_code)]

use ai_bridge_core::cli::process_tree::{pid_state, PidState};
use ai_bridge_core::cli::Env;
use ai_bridge_core::Services;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The fake CLI built from this package.
pub const FAKE_CLAUDE: &str = env!("CARGO_BIN_EXE_fake-claude");

// --- never the real claude ---------------------------------------------------------------------------
//
// A test that resolves its CLI through the settings (the way a chat does) must end up at the fake.
// If the setting is not read - a `cliPath` in a place the app ignores, a file that does not parse -
// the app falls back to `claude` on the PATH, and a real CLI started from a test can read the
// user's login and rewrite `~/.claude.json`. `assert_fake_cli` refuses to go on in that case, and
// `isolate_process_environment` takes the parent's Claude configuration and credentials out of the
// environment every CLI of the test process would inherit.

/// The data directory a rig gives its CLI (`CLAUDE_CONFIG_DIR`), inside its temporary folder.
pub const CLAUDE_CONFIG: &str = "claude-config";

/// Whether an environment variable configures or authenticates the Claude CLI.
pub fn is_claude_credential(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("CLAUDE_") || name.starts_with("ANTHROPIC_") || name.contains("OAUTH")
}

/// Remove the parent's Claude configuration and credentials from this test process, once, before
/// any rig exists: the environment of the process is the environment of every CLI it starts.
/// `keep` names variables a test sets on purpose (and manages itself).
pub fn isolate_process_environment(keep: &[&str]) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let names: Vec<String> = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| is_claude_credential(name) && !keep.contains(&name.as_str()))
            .collect();
        for name in names {
            std::env::remove_var(name);
        }
    });
}

/// This process's environment, after [`isolate_process_environment`].
pub fn process_env() -> Env {
    isolate_process_environment(&[]);
    Env::from_process()
}

/// The guard: resolve the CLI the way a chat in `working_dir` will, and refuse to go on unless it
/// is the fake CLI (or a program of this test inside `rig_root`), with `config_dir` as its data
/// directory and none of the parent's Claude credentials in its environment (`allowed` names the
/// variables the test sets on purpose).
pub async fn assert_fake_cli(
    services: &Services,
    working_dir: Option<&str>,
    rig_root: &Path,
    config_dir: &Path,
    allowed: &[&str],
) {
    let context = services.cli.context(working_dir).await;
    assert!(
        context.command == FAKE_CLAUDE || Path::new(&context.command).starts_with(rig_root),
        "REFUSING TO RUN: a chat in {working_dir:?} would start {:?}, not the fake CLI",
        context.command
    );
    assert_eq!(
        context.env.get("CLAUDE_CONFIG_DIR"),
        Some(&*config_dir.to_string_lossy()),
        "REFUSING TO RUN: the CLI of a chat in {working_dir:?} would not be confined to the rig's data directory"
    );
    let inherited: Vec<&str> = context
        .env
        .iter()
        .map(|(name, _)| name)
        .filter(|name| is_claude_credential(name) && !allowed.contains(name))
        .collect();
    assert_eq!(
        inherited,
        ["CLAUDE_CONFIG_DIR"],
        "REFUSING TO RUN: the CLI's environment would carry Claude settings of the parent"
    );
}

/// A scratch directory with a scenario, a record file and pid files.
pub struct Scratch {
    dir: tempfile::TempDir,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The CLIs a test started run in here. Whoever owns them ends them first (a field that is
        // dropped after this one is too late), and this waits for the folder to be free.
        remove_dir_retrying(self.dir.path());
    }
}

/// Remove a folder that processes which were just ended may still hold. On Windows a folder that is
/// the working directory of a process that is still going down cannot be removed, and
/// `TempDir`'s own drop tries once and ignores the failure, which left the folder behind. The end
/// of a process is a moment away, so this tries again for a while.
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

impl Scratch {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("temp dir"),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Write a scenario (one JSON object per line) and return its path.
    pub fn scenario(&self, name: &str, steps: &[Value]) -> PathBuf {
        let text: Vec<String> = steps.iter().map(Value::to_string).collect();
        let path = self.join(name);
        std::fs::write(&path, text.join("\n") + "\n").expect("write scenario");
        path
    }

    pub fn record_path(&self) -> PathBuf {
        self.join("record.jsonl")
    }

    /// The environment of a fake CLI start: this process's environment plus the fake's variables.
    pub fn fake_env(&self, scenario: Option<&Path>) -> Env {
        let mut env = process_env();
        // Whatever the fake is, it is never pointed at the user's own Claude data.
        env.set(
            "CLAUDE_CONFIG_DIR",
            self.join(CLAUDE_CONFIG).to_string_lossy().into_owned(),
        );
        env.set(
            "FAKE_CLAUDE_RECORD",
            self.record_path().to_string_lossy().into_owned(),
        );
        env.set(
            "FAKE_CLAUDE_STDIN_LOG",
            self.join("stdin.log").to_string_lossy().into_owned(),
        );
        match scenario {
            Some(path) => env.set("FAKE_CLAUDE_SCENARIO", path.to_string_lossy().into_owned()),
            None => {
                env.remove("FAKE_CLAUDE_SCENARIO");
            }
        }
        env
    }

    /// The starts the fake recorded, oldest first.
    pub fn records(&self) -> Vec<Value> {
        read_jsonl(&self.record_path())
    }

    pub fn stdin_log(&self) -> Vec<String> {
        std::fs::read_to_string(self.join("stdin.log"))
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// Wait for a pid file a fake process writes, and read the pid.
    pub fn wait_for_pid_file(&self, name: &str) -> u32 {
        let path = self.join(name);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(pid) = text.trim().parse() {
                    return pid;
                }
            }
            assert!(Instant::now() < deadline, "{name} never appeared");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

pub fn read_jsonl(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| serde_json::from_str(l).expect("a JSON line"))
                .collect()
        })
        .unwrap_or_default()
}

/// Poll until `condition` holds.
pub fn wait_until(what: &str, limit: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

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

pub fn wait_until_gone(pid: u32) {
    wait_until(
        &format!("process {pid} to end"),
        Duration::from_secs(15),
        || !is_alive(pid),
    );
}

pub fn wait_until_alive(pid: u32) {
    wait_until(
        &format!("process {pid} to run"),
        Duration::from_secs(15),
        || is_alive(pid),
    );
}

/// A scenario step list that keeps the fake alive for a long time.
pub fn sleeping() -> Vec<Value> {
    vec![serde_json::json!({ "sleep_ms": 600_000 })]
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}
