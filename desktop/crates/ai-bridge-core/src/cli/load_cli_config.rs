//! The CLI's catalogue (models, commands, agents, account) for a working directory.
//!
//! Ports `backend/src/core/features/loadCliConfig.ts` and its tests. A config-only CLI is started
//! for the directory, sent an `initialize` `control_request`, and the first `control_response`
//! it prints is the answer, returned exactly as the CLI sent it (the UI reads `commands`,
//! `models`, `account`, ... from it; nothing is re-modelled).
//!
//! Cache and sharing, per working directory AND per CLI identity (command, PATH, config dir,
//! runtime): the app serves several windows, and a single global cache would leak the commands and
//! skills of the first project to every other one.
//!
//! * a completed answer is reused for 30 seconds ([`CACHE_LIFETIME`]);
//! * a probe already in flight is joined, never duplicated (several windows refreshing at once
//!   cost one CLI start). A refresh bypasses a completed snapshot, not a probe in flight;
//! * [`CliConfigCache::forget`] drops everything because the catalogue depends on who is signed
//!   in. A probe still running was started under the old account: its callers get its answer, but
//!   it is not cached, and the next request starts a probe of its own.
//!
//! Bounds on the probe (a CLI that never answers must not keep every window waiting): 15 seconds,
//! a response line of at most 8 MiB, 16 MiB of output in all.
//!
//! The `initialize` request is a subtype of the stdin protocol that is not documented, and the
//! catalogue it returns has no official non-interactive command. It is a recorded principle
//! exception (`docs/principle-exceptions/25-initialize-control-request.md`), and the one place the
//! UI's slash-command and model pickers get their data. A failed probe answers `None`: the
//! pickers go empty and chat keeps working.
//!
//! A third-party ACP runtime (`harness` other than `claude`) answers the same request through its
//! bridge (`ai-bridge-agent-tools acp-bridge`): the caller says how to start it
//! ([`HarnessProbe`], built by `harness::launch`), and the answer has the same shape. Without a
//! launch the catalogue of such a runtime is "not available" (`None`) rather than Claude's.

use super::child::{SpawnSpec, StdoutLimits};
use super::context::CliContext;
use super::CliSpawner;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

/// `cacheLifetimeMs`
pub const CACHE_LIFETIME: Duration = Duration::from_secs(30);
/// The safety timeout of one probe.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
/// The `request_id` of the `initialize` request.
pub const CONFIG_REQUEST_ID: &str = "config_init";
/// The runtime whose catalogue this module probes directly, with no bridge. It is
/// NOT the app's default runtime (`harness::DEFAULT_HARNESS`, the built-in one):
/// the built-in catalogue comes from the native provider
/// (`handlers::cli_config`), and only Claude Code answers a direct probe.
pub const CLAUDE_HARNESS: &str = "claude";

#[derive(Debug, Clone)]
pub struct LoadCliConfigOptions {
    /// Skip the cache and respawn the CLI (a UI-triggered refresh).
    pub refresh: bool,
    /// The runtime whose catalogue to load; `claude` when empty.
    pub harness: String,
    /// How to start the bridge of an ACP runtime (`harnessLaunch` + `harnessCommandEnv`). Ignored for
    /// `claude`; an ACP runtime without one has no catalogue.
    pub harness_probe: Option<HarnessProbe>,
    /// Overrides [`PROBE_TIMEOUT`] (tests).
    pub timeout: Option<Duration>,
}

/// How to start the ACP bridge that answers `initialize` for a runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessProbe {
    /// The agent-tools program.
    pub program: String,
    /// `acp-bridge --harness <id>` and the probe's own flags.
    pub args: Vec<String>,
    /// Added to the probe's environment: the model, and the command the harness was found as.
    pub env: Vec<(String, String)>,
}

impl Default for LoadCliConfigOptions {
    fn default() -> Self {
        Self {
            refresh: false,
            harness: CLAUDE_HARNESS.to_owned(),
            harness_probe: None,
            timeout: None,
        }
    }
}

/// Find the `control_response` event in CLI stdout text and return it as it is. `None` when there
/// is none. Lines that are not JSON are skipped.
pub fn parse_cli_config_response(stdout: &str) -> Option<Value> {
    let mut found = None;
    for line in stdout.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if event.get("type").and_then(Value::as_str) == Some("control_response") {
            found = Some(event);
        }
    }
    found
}

/// The request line that makes the CLI print its catalogue.
pub fn initialize_request() -> Value {
    json!({
        "type": "control_request",
        "request_id": CONFIG_REQUEST_ID,
        "request": { "subtype": "initialize" }
    })
}

type Answer = Option<Value>;

struct Pending {
    answer: watch::Sender<Option<Answer>>,
}

struct State {
    cache: HashMap<String, (Value, Instant)>,
    pending: HashMap<String, Arc<Pending>>,
}

/// The per-directory catalogue cache.
pub struct CliConfigCache {
    state: Arc<Mutex<State>>,
    lifetime: Duration,
}

impl Default for CliConfigCache {
    fn default() -> Self {
        Self::new()
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

impl CliConfigCache {
    pub fn new() -> Self {
        Self::with_lifetime(CACHE_LIFETIME)
    }

    pub fn with_lifetime(lifetime: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                cache: HashMap::new(),
                pending: HashMap::new(),
            })),
            lifetime,
        }
    }

    /// Forget every loaded catalogue, for when the CLI's account changed (see the module docs).
    pub fn forget(&self) {
        let mut state = lock(&self.state);
        state.cache.clear();
        state.pending.clear();
    }

    /// How many completed answers are held.
    pub fn cached_len(&self) -> usize {
        lock(&self.state).cache.len()
    }

    /// The catalogue for `working_dir`: cached, joined, or loaded by a probe. `None` when the CLI
    /// is not available or did not answer.
    pub async fn load(
        &self,
        context: &CliContext,
        spawner: &CliSpawner,
        working_dir: &str,
        options: LoadCliConfigOptions,
    ) -> Option<Value> {
        // No await before the dedup check below: simultaneous requests must find each other.
        let harness = if options.harness.is_empty() {
            CLAUDE_HARNESS.to_owned()
        } else {
            options.harness.clone()
        };
        let key = json!([
            working_dir,
            context.command,
            context
                .config_dir
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default(),
            context.env.get("PATH").unwrap_or(""),
            harness
        ])
        .to_string();

        let mut receiver = {
            let mut state = lock(&self.state);
            // A refresh bypasses a completed snapshot, not a probe already in flight.
            if let Some(pending) = state.pending.get(&key) {
                tracing::info!(
                    working_dir,
                    "loadCliConfig: dedup, waiting for the pending probe"
                );
                pending.answer.subscribe()
            } else {
                if options.refresh {
                    state.cache.remove(&key);
                }
                if let Some((config, expires_at)) = state.cache.get(&key) {
                    if *expires_at > Instant::now() {
                        tracing::info!(working_dir, "loadCliConfig: returning the cached config");
                        return Some(config.clone());
                    }
                }
                state.cache.remove(&key);
                let (answer, receiver) = watch::channel(None);
                let pending = Arc::new(Pending { answer });
                state.pending.insert(key.clone(), Arc::clone(&pending));
                // The probe runs on a task of its own: whoever asked first may go away without
                // taking the others' answer with it.
                tokio::spawn(run_probe(
                    Arc::clone(&self.state),
                    self.lifetime,
                    key.clone(),
                    pending,
                    context.clone(),
                    spawner.clone(),
                    PathBuf::from(working_dir),
                    harness,
                    options.harness_probe.clone(),
                    options.timeout.unwrap_or(PROBE_TIMEOUT),
                ));
                receiver
            }
        };
        loop {
            if let Some(answer) = receiver.borrow_and_update().clone() {
                return answer;
            }
            if receiver.changed().await.is_err() {
                return None; // the probe task was lost: the runtime is shutting down
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_probe(
    state: Arc<Mutex<State>>,
    lifetime: Duration,
    key: String,
    pending: Arc<Pending>,
    context: CliContext,
    spawner: CliSpawner,
    working_dir: PathBuf,
    harness: String,
    harness_probe: Option<HarnessProbe>,
    timeout: Duration,
) {
    let config = if harness == CLAUDE_HARNESS {
        probe(&context, &spawner, &working_dir, timeout, None).await
    } else if let Some(launch) = &harness_probe {
        probe(&context, &spawner, &working_dir, timeout, Some(launch)).await
    } else {
        tracing::warn!(harness = %harness, "loadCliConfig: no way to start this runtime's bridge; no catalogue");
        None
    };
    {
        let mut state = lock(&state);
        let current = state
            .pending
            .get(&key)
            .is_some_and(|p| Arc::ptr_eq(p, &pending));
        // After a forget the answer is for the old account: callers get it, the cache does not.
        if current {
            state.pending.remove(&key);
            if let Some(config) = &config {
                state
                    .cache
                    .insert(key, (config.clone(), Instant::now() + lifetime));
            }
        }
    }
    let _ = pending.answer.send(Some(config));
}

/// The arguments of the config-only CLI.
pub fn probe_args() -> Vec<String> {
    [
        "-p",
        "--no-session-persistence",
        "--output-format",
        "stream-json",
        "--input-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        "default",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

/// Spawn a config-only CLI for `working_dir` (or, with a `launch`, the ACP bridge standing in for it)
/// and wait for its `control_response`.
async fn probe(
    context: &CliContext,
    spawner: &CliSpawner,
    working_dir: &std::path::Path,
    timeout: Duration,
    launch: Option<&HarnessProbe>,
) -> Option<Value> {
    let started = Instant::now();
    // The same authenticated identity as chat; the probe adds only what makes the CLI quiet.
    let mut env = context.authed_env();
    env.set("TERM", "dumb");
    env.set("CI", "true");
    env.remove("CLAUDECODE");
    let (program, args) = match launch {
        Some(launch) => {
            for (name, value) in &launch.env {
                env.set(name.clone(), value.clone());
            }
            (launch.program.clone(), launch.args.clone())
        }
        None => (context.launcher(), probe_args()),
    };
    let spec = SpawnSpec::new(program, args)
        .env(env)
        .claude_config_dir(context.config_dir.as_deref())
        .cwd(working_dir)
        .stdout_limits(StdoutLimits {
            max_line_bytes: MAX_LINE_BYTES,
            max_total_bytes: MAX_OUTPUT_BYTES,
        });
    // Tracked, and followed by the reclaimer: the probe starts the workspace's MCP servers like any
    // other CLI, and a `docker run` one leaves its container behind.
    let mut child = match spawner.spawn(spec) {
        Ok(child) => child,
        Err(error) => {
            tracing::error!(%error, "loadCliConfig: spawn error");
            return None;
        }
    };
    let (Some(stdin), Some(mut stdout)) = (child.stdin(), child.take_stdout()) else {
        return None;
    };

    let answer = async {
        if let Err(error) = stdin.write_json(&initialize_request()).await {
            tracing::error!(%error, "loadCliConfig: stdin error");
            return None;
        }
        while let Some(event) = stdout.next().await {
            if event.get("type").and_then(Value::as_str) == Some("control_response") {
                return Some(event);
            }
        }
        None
    };
    let config = match tokio::time::timeout(timeout, answer).await {
        Ok(config) => config,
        Err(_) => {
            tracing::error!("loadCliConfig: timeout, stopping the probe");
            None
        }
    };
    if config.is_none() && child.stdout_overflowed() {
        tracing::error!("loadCliConfig: oversized or excessive probe output, stopping the probe");
    } else if config.is_none() && child.has_exited() {
        tracing::error!(code = ?child.exit_info().and_then(|e| e.code), "loadCliConfig: the CLI closed without a config");
    }
    tracing::info!(
        outcome = if config.is_some() {
            "ready"
        } else {
            "unavailable"
        },
        elapsed_ms = started.elapsed().as_millis() as u64,
        "loadCliConfig: probe finished"
    );
    // The probe is over either way; do not leave the CLI to idle or hang.
    child.kill_tree_force();
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control_response(command: &str) -> Value {
        json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": "init_1",
                "response": {
                    "commands": [{ "name": command, "description": "", "argumentHint": "" }],
                    "agents": [],
                    "output_style": "default",
                    "available_output_styles": [],
                    "models": [],
                    "account": { "email": "", "subscriptionType": "" },
                    "pid": 1
                }
            }
        })
    }

    #[test]
    fn returns_the_control_response_as_it_is() {
        let response = json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": "init_1",
                "response": {
                    "commands": [
                        { "name": "compact", "description": "Compact conversation history", "argumentHint": "" },
                        { "name": "debug", "description": "Enable debug logging", "argumentHint": "[issue]" }
                    ],
                    "agents": [],
                    "output_style": "default",
                    "available_output_styles": ["default"],
                    "models": [],
                    "account": { "email": "test@test.com", "subscriptionType": "Pro" },
                    "pid": 12345
                }
            }
        });
        let stdout = format!("{response}\n");
        assert_eq!(parse_cli_config_response(&stdout), Some(response));
    }

    #[test]
    fn finds_the_control_response_among_other_events() {
        let lines = [
            r#"{"type":"system","subtype":"hook_started","hook_id":"abc"}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"config_init","response":{"commands":[{"name":"debug","description":"Enable debug logging","argumentHint":"[issue]"}],"agents":[],"output_style":"default","available_output_styles":[],"models":[],"account":{"email":"a@b.com","subscriptionType":"Free"},"pid":1}}}"#,
        ];
        let result = parse_cli_config_response(&(lines.join("\n") + "\n")).unwrap();
        assert_eq!(result["type"], "control_response");
        let commands = result["response"]["response"]["commands"]
            .as_array()
            .unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["name"], "debug");
    }

    #[test]
    fn returns_none_when_no_control_response_is_found() {
        assert_eq!(
            parse_cli_config_response(
                "{\"type\":\"system\",\"subtype\":\"hook_started\",\"hook_id\":\"abc\"}\n"
            ),
            None
        );
    }

    #[test]
    fn handles_empty_stdout() {
        assert_eq!(parse_cli_config_response(""), None);
    }

    #[test]
    fn skips_malformed_json_lines_gracefully() {
        let response = control_response("foo");
        let stdout = format!("not valid json\n{response}\n");
        assert_eq!(parse_cli_config_response(&stdout), Some(response));
    }

    #[test]
    fn the_initialize_request_is_the_one_line_the_cli_answers() {
        assert_eq!(
            initialize_request().to_string(),
            r#"{"type":"control_request","request_id":"config_init","request":{"subtype":"initialize"}}"#
        );
    }

    #[test]
    fn the_probe_arguments_are_the_non_persisting_stream_json_pair() {
        let args = probe_args();
        assert_eq!(args[0], "-p");
        assert!(args
            .windows(2)
            .any(|w| w == ["--output-format", "stream-json"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--input-format", "stream-json"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--permission-mode", "default"]));
        assert!(args.contains(&"--no-session-persistence".to_owned()));
        assert!(args.contains(&"--verbose".to_owned()));
    }
}
