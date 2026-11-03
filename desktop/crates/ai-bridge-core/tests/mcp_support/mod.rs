//! Shared helpers of the `mcp_*` integration tests: the chat tests' rig (real services over a
//! temporary home, a router with every handler, a project folder per test whose
//! `.fake-claude/scenario.jsonl` is the CLI the app starts there) wired so that nothing in these
//! tests can ever start a real `claude`.
//!
//! That matters more here than anywhere: the MCP commands ADD and REMOVE servers and sign out of
//! them in the CLI's own data directory, and a real CLI that ever started from a test did exactly
//! that to the user's login. So:
//!
//! 1. The program a chat or an MCP command runs is the GLOBAL `cliPath` (a project cannot name
//!    one), and so is the CLI's data directory (`env.CLAUDE_CONFIG_DIR`): both are written into the
//!    rig's own `settings.js`, and the data directory is a folder of the rig.
//! 2. The process environment loses every Claude/Anthropic/OAuth variable before the first rig.
//! 3. [`Rig::assert_fake_cli`] runs before every request that names a project and before every
//!    message: it resolves the CLI the way the request will and refuses to go on unless that is
//!    the program this rig expects, with the rig's data directory and no inherited credentials.
//!
//! [`Rig`] wraps the chat tests' rig and dereferences to it, so `rig.request(..)` and
//! `rig.send_message(..)` are the guarded versions and everything else is theirs.
#![allow(dead_code)]

#[path = "../chat_support/mod.rs"]
pub mod chat_support;

pub use chat_support::*;
use serde_json::{json, Value};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The CLI's data directory (`CLAUDE_CONFIG_DIR`), inside the rig's temporary folder.
pub const CLAUDE_CONFIG: &str = "claude-config";

/// Whether an environment variable configures or authenticates the Claude CLI.
fn is_claude_credential(name: &str) -> bool {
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

/// The environment of this process without the parent's Claude configuration, for the tests that
/// start the fake themselves.
pub fn clean_process_env() -> ai_bridge_core::cli::Env {
    isolate_process_environment();
    ai_bridge_core::cli::Env::from_process()
}

pub struct Rig {
    inner: chat_support::Rig,
    /// The program the global `cliPath` names now.
    cli: Mutex<String>,
    /// The data directory the CLI is confined to now.
    config: Mutex<PathBuf>,
}

impl Deref for Rig {
    type Target = chat_support::Rig;

    fn deref(&self) -> &chat_support::Rig {
        &self.inner
    }
}

/// The app over a temporary home whose global `cliPath` is the FAKE CLI and whose CLI data
/// directory is a folder of the rig. Must be called inside a Tokio runtime.
pub async fn rig() -> Rig {
    isolate_process_environment();
    let inner = chat_support::Rig::new();
    let config = inner.dir.path().join(CLAUDE_CONFIG);
    let rig = Rig {
        inner,
        cli: Mutex::new(FAKE_CLAUDE.to_owned()),
        config: Mutex::new(config),
    };
    rig.write_global_settings();
    rig.assert_fake_cli(None).await;
    let temp = rig.dir.path().to_string_lossy().into_owned();
    rig.assert_fake_cli(Some(&temp)).await;
    rig
}

/// A different program as the global `cliPath` (the rig expects it from now on).
pub async fn use_cli(rig: &Rig, path: &str) {
    *rig.cli.lock().unwrap() = path.to_owned();
    rig.write_global_settings();
}

impl Rig {
    /// `~/.ai-bridge/settings.js` of the rig: the program, the data directory and the agent
    /// runtime. The latter is named explicitly because these are tests of the Claude adapter.
    fn write_global_settings(&self) {
        let cli = self.cli.lock().unwrap().clone();
        let config = self.config.lock().unwrap().clone();
        std::fs::create_dir_all(self.paths.data_dir()).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        // Computer use is on by default and needs the helper program these tests do not build.
        std::fs::write(
            self.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }}, harness: \"claude\", computerUse: false }};\n",
                serde_json::to_string(&cli).unwrap(),
                serde_json::to_string(&config.to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
    }

    /// The data directory the CLI is confined to.
    pub fn claude_config_dir(&self) -> PathBuf {
        self.config.lock().unwrap().clone()
    }

    /// The `.claude.json` of that directory: where `claude mcp add/remove` write and where
    /// `disabledMcpServers` lives.
    pub fn claude_json(&self) -> PathBuf {
        self.claude_config_dir().join(".claude.json")
    }

    /// A request about a project whose own settings choose another data directory (still a folder
    /// of the rig): expect that one for it.
    pub fn expect_config_dir(&self, dir: &Path) {
        *self.config.lock().unwrap() = dir.to_path_buf();
    }

    /// The guard of every request: resolve the CLI the way a request about `working_dir` will, and
    /// refuse to go on unless that is the program this rig expects, with its data directory and
    /// none of the parent's Claude credentials in its environment. A request that would start the
    /// real `claude` is a test that must not run: a real CLI started from here reaches the user's
    /// login.
    pub async fn assert_fake_cli(&self, working_dir: Option<&str>) {
        let context = self.services.cli.context(working_dir).await;
        let expected = self.cli.lock().unwrap().clone();
        assert_eq!(
            context.command, expected,
            "REFUSING TO RUN: a request about {working_dir:?} would start {:?}, not the program of this rig",
            context.command
        );
        assert!(
            expected == FAKE_CLAUDE || Path::new(&expected).starts_with(self.dir.path()),
            "REFUSING TO RUN: {expected:?} is neither the fake CLI nor a program inside the rig"
        );
        let config = self.claude_config_dir();
        assert_eq!(
            context.env.get("CLAUDE_CONFIG_DIR"),
            Some(&*config.to_string_lossy()),
            "REFUSING TO RUN: the CLI of a request about {working_dir:?} would not be confined to the rig's data directory"
        );
        let inherited: Vec<&str> = context
            .env
            .iter()
            .map(|(name, _)| name)
            .filter(|name| is_claude_credential(name))
            .collect();
        assert_eq!(
            inherited,
            ["CLAUDE_CONFIG_DIR"],
            "REFUSING TO RUN: the CLI's environment would carry Claude settings of the parent"
        );
    }

    /// [`chat_support::Rig::request`], after the guard when the request names a project.
    pub async fn request(
        &self,
        window: &str,
        kind: ai_bridge_core::MessageType,
        payload: Value,
    ) -> Entry {
        if let Some(working_dir) = payload.get("workingDir").and_then(Value::as_str) {
            self.assert_fake_cli(Some(working_dir)).await;
        }
        self.inner.request(window, kind, payload).await
    }

    /// [`chat_support::Rig::send_message`], after the guard.
    pub async fn send_message(
        &self,
        window: &str,
        project: &Project,
        session: &str,
        content: &str,
        extra: Value,
    ) -> Entry {
        self.assert_fake_cli(Some(&project.path())).await;
        self.inner
            .send_message(window, project, session, content, extra)
            .await
    }
}

/// A section of a scenario: its steps run for the starts whose arguments begin with `prefix`.
pub fn section(prefix: &[&str], body: Vec<Value>) -> Vec<Value> {
    let mut steps = vec![json!({ "section": { "argv_prefix": prefix } })];
    steps.extend(body);
    steps
}

/// One printed line per string.
pub fn lines(lines: &[&str]) -> Vec<Value> {
    lines
        .iter()
        .map(|line| json!({ "emit_raw": line }))
        .collect()
}

pub fn argv_of(record: &Value) -> Vec<String> {
    record["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

/// The `mcp` commands the fake was asked, oldest first.
pub fn mcp_commands(project: &Project) -> Vec<Vec<String>> {
    project
        .records()
        .iter()
        .map(argv_of)
        .filter(|argv| argv.first().map(String::as_str) == Some("mcp"))
        .collect()
}
