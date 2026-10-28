//! What the MCP handlers share for the lifetime of the app: the detail-probe slots, the sign-in runs,
//! the container reclaimer, and the abort signal of each window.
//!
//! The Node code kept these as module-level state of `mcp-manager.ts` (`activeMcpDetails`),
//! `mcp-login.ts` (`sessions`) and `mcp-container-reclaimer.ts`, and as `connectionControllers` of
//! the connection manager. One instance per [`crate::Services`] instead, so two tests can never see
//! each other's runs.

use super::cancel::CancelSignal;
use super::client::McpError;
use super::config_files::ClaudeConfig;
use super::http::{HttpGet, ReqwestGet};
use super::login::McpLogin;
use super::manager::{EnvSourceProvider, McpManager};
use super::reclaimer::McpContainerReclaimer;
use super::registry::REGISTRY_BASE;
use super::tools::{connect_and_list_tools, ToolsOptions, TOOLS_TIMEOUT};
use crate::app_update::GatedRuns;
use crate::cli::LiveChildren;
use crate::connections::{ConnectionId, Connections};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub struct McpServices {
    pub manager: McpManager,
    pub login: McpLogin,
    /// The writes to the CLI's configuration in flight (`claude mcp add-json`, `remove` and
    /// `logout`): an app update waits for them, and none starts while an install is going ahead.
    /// The installer would end the CLI in the middle of the write. The read-only probes (`claude
    /// --version`, the `initialize` of `GET_CLI_CONFIG`, `mcp list`) are not counted.
    pub config_writes: GatedRuns,
    pub reclaimer: Arc<McpContainerReclaimer>,
    /// How the registry and the probe of a failing server reach the network.
    pub http: Arc<dyn HttpGet>,
    /// The registry's address (`REGISTRY_BASE`), replaceable in tests.
    registry_base: Mutex<String>,
    /// The ceiling of a connect and again of a `tools/list` (`TOOLS_TIMEOUT_MS`).
    pub tools_timeout: Duration,
    connections: Arc<Connections>,
    signals: Mutex<SignalState>,
}

#[derive(Default)]
struct SignalState {
    /// Windows that have asked for a signal and are still connected.
    by_window: HashMap<ConnectionId, CancelSignal>,
    shutting_down: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl McpServices {
    /// Must be called inside a Tokio runtime (the sign-in timers run on it).
    pub fn new(connections: &Arc<Connections>, reclaimer: Arc<McpContainerReclaimer>) -> Arc<Self> {
        Self::with_http(connections, reclaimer, Arc::new(ReqwestGet))
    }

    /// [`McpServices::new`] with another way to reach the network (tests).
    pub fn with_http(
        connections: &Arc<Connections>,
        reclaimer: Arc<McpContainerReclaimer>,
        http: Arc<dyn HttpGet>,
    ) -> Arc<Self> {
        let this = Arc::new(Self {
            manager: McpManager::new(Arc::clone(&http)),
            login: McpLogin::new(),
            config_writes: GatedRuns::new(),
            reclaimer,
            http,
            registry_base: Mutex::new(REGISTRY_BASE.to_owned()),
            tools_timeout: TOOLS_TIMEOUT,
            connections: Arc::clone(connections),
            signals: Mutex::default(),
        });
        // The window is gone: its requests stop, and so do its sign-in runs (`cancelAllMcpLogins`
        // from the socket's close handler).
        let weak = Arc::downgrade(&this);
        connections.on_disconnect(move |connection| {
            if let Some(services) = weak.upgrade() {
                services.window_closed(connection);
            }
        });
        this
    }

    /// Where `SEARCH_MCP_REGISTRY` asks.
    pub fn registry_base(&self) -> String {
        lock(&self.registry_base).clone()
    }

    /// Ask another registry (a local one in a test).
    pub fn set_registry_base(&self, base: &str) {
        *lock(&self.registry_base) = base.to_owned();
    }

    /// `connections.getConnectionSignal(connectionId)`: called off when the window goes away or the
    /// app shuts down. A window that is not connected gets a signal that is already called off.
    pub fn signal_for(&self, connection: &str) -> CancelSignal {
        let mut state = lock(&self.signals);
        // Checked under the lock the disconnect hook takes, and the connection leaves the registry
        // before the hook runs: a signal is either cancelled by the hook or never handed out live.
        if state.shutting_down || !self.connections.contains(connection) {
            let closed = CancelSignal::new();
            closed.cancel();
            return closed;
        }
        state
            .by_window
            .entry(connection.to_owned())
            .or_default()
            .clone()
    }

    fn window_closed(&self, connection: &str) {
        if let Some(signal) = lock(&self.signals).by_window.remove(connection) {
            signal.cancel();
        }
        self.login.cancel_all(connection);
    }

    /// `fetchServerTools(config, workingDir)`: connect to a single MCP server (by its config) and
    /// return its tools. An empty list for a config that cannot be probed directly (claude.ai
    /// connectors) or none at all. Fails on a connection or protocol failure, so the caller can
    /// surface the reason.
    ///
    /// `working_dir` is the workspace the server belongs to. Its project-scope config files are part
    /// of the environment a `${VAR}` resolves against, so a secret kept in the project (which is
    /// where a shared `.mcp.json` is meant to point) resolves the same way it does when the CLI is
    /// run from that directory (#364).
    ///
    /// This path spawns the server itself, and the shutdown of its client (input closed, then ended)
    /// reaches the `docker` client rather than the container, so a container that ignores both
    /// survives it (#363): hence the reclaimer around it.
    pub async fn fetch_server_tools(
        &self,
        files: ClaudeConfig,
        env_source: &dyn EnvSourceProvider,
        live: &LiveChildren,
        config: Option<&Value>,
        working_dir: Option<&str>,
    ) -> Result<Vec<Value>, McpError> {
        let Some(config) = config.and_then(Value::as_object) else {
            return Ok(Vec::new());
        };
        self.reclaimer
            .around(files, working_dir, async {
                let env = env_source.build(working_dir).await;
                connect_and_list_tools(
                    config,
                    ToolsOptions {
                        env_source: &env,
                        working_dir,
                        live,
                        timeout: self.tools_timeout,
                    },
                )
                .await
            })
            .await
    }

    /// App exit: every request is called off and no sign-in run is left behind.
    pub fn shutdown(&self) {
        let signals: Vec<CancelSignal> = {
            let mut state = lock(&self.signals);
            state.shutting_down = true;
            state.by_window.drain().map(|(_, signal)| signal).collect()
        };
        for signal in signals {
            signal.cancel();
        }
        self.login.kill_all();
    }

    /// `drainMcpContainerReclaims()`: wait for the container reclaims already under way, so exiting
    /// does not cut them off.
    pub async fn drain(&self) {
        self.reclaimer.drain(Duration::from_secs(4)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::CliRegistry;
    use std::path::Path;

    fn services(dir: &Path) -> (Arc<Connections>, Arc<McpServices>) {
        let connections = Arc::new(Connections::new());
        let registry = Arc::new(CliRegistry::new(dir.join("cli-registry")));
        let reclaimer = McpContainerReclaimer::native(registry, dir);
        let services = McpServices::new(&connections, reclaimer);
        (connections, services)
    }

    #[tokio::test]
    async fn a_window_gets_one_signal_that_is_called_off_when_it_disconnects() {
        let dir = tempfile::tempdir().unwrap();
        let (connections, services) = services(dir.path());
        connections.add("w1");
        connections.add("w2");
        let first = services.signal_for("w1");
        let again = services.signal_for("w1");
        let other = services.signal_for("w2");
        assert!(!first.is_cancelled());

        connections.remove("w1");

        assert!(first.is_cancelled() && again.is_cancelled());
        assert!(!other.is_cancelled());
    }

    #[tokio::test]
    async fn a_window_that_is_not_connected_gets_a_signal_that_is_already_called_off() {
        let dir = tempfile::tempdir().unwrap();
        let (_connections, services) = services(dir.path());
        assert!(services.signal_for("nobody").is_cancelled());
    }

    #[tokio::test]
    async fn shutting_down_calls_off_every_request_and_every_later_one() {
        let dir = tempfile::tempdir().unwrap();
        let (connections, services) = services(dir.path());
        connections.add("w1");
        let signal = services.signal_for("w1");
        services.shutdown();
        assert!(signal.is_cancelled());
        assert!(services.signal_for("w1").is_cancelled());
    }
}
