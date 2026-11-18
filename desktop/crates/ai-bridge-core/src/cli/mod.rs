//! The `claude` CLI as a process: locate it, start it supervised, read its stream, end its tree,
//! and remember it across app crashes. This is R1a1 of ADR section 6.1; the session driver that
//! speaks the chat protocol on top of it is R1a2.
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`bin_paths`], [`augmented_path`] | `claude-bin-paths.ts`, `augmented-path.ts` |
//! | [`which_launcher`], [`locator`] | `which-launcher.ts`, `Claude.which`/`command`/`resolveLauncher` |
//! | [`win_exec`] | `win-exec.ts` (the cmd quoting rules) |
//! | [`win_job`], [`windows_processes`], [`posix`], [`process_tree`] | `win-job.ts` + `native/win-job`, `windows-processes.ts`, `Claude.killTree` |
//! | [`console_encoding`], [`command`], [`run_launcher`] | `console-encoding.ts`, `command.ts`, `run-launcher.ts`, `Claude.exec` |
//! | [`registry`] | `cli-registry.ts` |
//! | [`jsonl_reader`], [`jsonl_stream`], [`diagnostics`], [`control_response`] | `cli-jsonl-reader.ts`, `cli-jsonl-stream.ts`, `cli-diagnostics.ts`, `control-response-waiter.ts` |
//! | [`spawn`], [`child`] | the spawn funnel of `claude.ts` / `claude-process.ts`: [`CliChild`] |
//! | [`context`], [`load_cli_config`] | `Claude.applyConfigDir`/`spawnAuthed`/`exec`, `features/loadCliConfig.ts` |
//! | [`model_list`], [`reasoning_effort`], [`launch_settings`], [`idle_budget`], [`env_sources`] | the files of the same names in `features/` |
//!
//! # Not ported
//!
//! `parent-watchdog.ts` and `host-liveness.ts` watched the IDE: the Node backend killed itself when
//! the IDE that started it went away. The app is now the parent, and the job object (Windows) and
//! its registry sweep take the CLIs down with it, so there is nothing to watch. The PowerShell job
//! wrapper and `ai-bridge-job.exe` are gone too: the job is created in-process ([`win_job`]).
//! `windows-user-env.ts` (re-reading the Windows user environment before a start) is not part of
//! R1a1; `mcp-container-reclaimer.ts` is `crate::mcp::reclaimer` (R3a), hooked in at
//! [`CliRuntime::spawn`].
//!
//! # For the session driver (R1a2)
//!
//! ```text
//! let ctx = services.cli.context(Some(working_dir)).await;   // cliPath, config dir, env
//! let spec = ctx
//!     .spawn_spec(args, Some(cwd))                            // launcher, authed environment
//!     .hold(launch_settings_file)                             // dropped after the exit
//!     .registered(services.cli.registry(), session_id, cwd); // in the registry while it runs
//! let mut child = services.cli.spawn(spec)?;                 // tracked, supervised
//! let mut events = child.take_stdout().unwrap();              // serde_json::Value, unedited
//! child.stdin().unwrap().write_json(&request).await?;
//! while let Some(event) = events.next().await { ... }
//! child.kill_tree(); child.kill_tree_force(); child.wait().await;
//! ```

pub mod augmented_path;
pub mod bin_paths;
pub mod child;
pub mod command;
pub mod console_encoding;
pub mod context;
pub mod control_response;
pub mod diagnostics;
pub mod env;
pub mod env_sources;
pub mod idle_budget;
pub mod jsonl_reader;
pub mod jsonl_stream;
pub mod launch_settings;
pub mod load_cli_config;
pub mod locator;
pub mod model_list;
pub mod process_tree;
pub mod reasoning_effort;
pub mod registry;
pub mod run_launcher;
pub mod spawn;
pub mod version;
pub mod which_launcher;
pub mod win_exec;

#[cfg(windows)]
pub mod appcontainer;
#[cfg(unix)]
pub mod posix;
#[cfg(windows)]
pub mod win_job;
pub mod windows_processes;

pub use crate::native::sandbox::plain_canonical;
pub use child::{
    CliChild, CliStdin, CliStdout, ExitInfo, LiveChildren, SpawnError, SpawnSpec, StdinError,
    StdoutLimits,
};
pub use context::{CliContext, ExecOptions};
pub use control_response::{ControlResponseError, ControlResponseWaiters};
pub use env::{Env, Platform};
pub use launch_settings::{CliLaunchSettings, LaunchSettingsFile};
pub use load_cli_config::{CliConfigCache, HarnessProbe, LoadCliConfigOptions};
pub use process_tree::KillHandle;
pub use registry::{CliConflict, CliRegistry, RegistryEntry, SweepResult};

use crate::paths::Paths;
use crate::settings::AppSettings;
use serde_json::Value;
use std::sync::Arc;

/// Starts a CLI the way the app starts every one: tracked for the exit, and followed by the
/// reclaimer of MCP containers (`attachMcpContainerReclaim` of `Claude.spawnWith`), whatever MCP
/// containers it starts are removed when it exits. Cheap to clone.
#[derive(Clone)]
pub struct CliSpawner {
    live: LiveChildren,
    reclaimer: Arc<crate::mcp::reclaimer::McpContainerReclaimer>,
}

impl CliSpawner {
    /// Start `spec`. The guard says "closed" when the child's hold list is dropped, which is after
    /// the exit. Must be called inside a Tokio runtime.
    pub fn spawn(&self, spec: SpawnSpec) -> Result<CliChild, SpawnError> {
        let following = self.reclaimer.watch_spawn(
            spec.cwd.as_deref(),
            spec.env
                .get_non_empty("CLAUDE_CONFIG_DIR")
                .map(std::path::Path::new),
        );
        let child = CliChild::spawn(spec.tracked_by(&self.live).hold(following.exit_guard()))?;
        following.started(child.pid());
        Ok(child)
    }
}

/// What the app keeps for its CLIs: the live children (so exiting ends them), the registry on
/// disk, the control-response listeners, the catalogue cache and the version probes.
pub struct CliRuntime {
    paths: Paths,
    settings: Arc<AppSettings>,
    live: LiveChildren,
    control: ControlResponseWaiters,
    registry: Arc<CliRegistry>,
    config: CliConfigCache,
    versions: version::VersionProbes,
    /// The Docker containers an exited CLI left behind (`mcp-container-reclaimer.ts`, R3a).
    reclaimer: Arc<crate::mcp::reclaimer::McpContainerReclaimer>,
}

impl CliRuntime {
    pub fn new(paths: Paths, settings: Arc<AppSettings>) -> Self {
        let registry = Arc::new(CliRegistry::new(registry::registry_dir(&paths.data_dir())));
        let reclaimer = crate::mcp::reclaimer::McpContainerReclaimer::native(
            Arc::clone(&registry),
            paths.home(),
        );
        Self {
            paths,
            settings,
            live: LiveChildren::new(),
            control: ControlResponseWaiters::new(),
            registry,
            config: CliConfigCache::new(),
            versions: version::VersionProbes::default(),
            reclaimer,
        }
    }

    /// The same runtime with another reclaimer of MCP containers (one that talks to a fake `docker`,
    /// in a test). Build it before the runtime is shared.
    pub fn with_mcp_reclaimer(
        mut self,
        reclaimer: Arc<crate::mcp::reclaimer::McpContainerReclaimer>,
    ) -> Self {
        self.reclaimer = reclaimer;
        self
    }

    /// The reclaimer of MCP containers: every CLI started through [`CliRuntime::spawn`] is followed
    /// by it, and the MCP commands and the tool probe wrap themselves in it.
    pub fn mcp_reclaimer(&self) -> &Arc<crate::mcp::reclaimer::McpContainerReclaimer> {
        &self.reclaimer
    }

    /// The CLIs started through [`CliRuntime::spawn`] that have not exited.
    pub fn live(&self) -> &LiveChildren {
        &self.live
    }

    /// The listeners for `control_response`s to backend-issued `control_request`s.
    pub fn control(&self) -> &ControlResponseWaiters {
        &self.control
    }

    /// `~/.ai-bridge/cli-registry`
    pub fn registry(&self) -> &Arc<CliRegistry> {
        &self.registry
    }

    /// The catalogue cache (`forget` it when the CLI's account changes).
    pub fn config_cache(&self) -> &CliConfigCache {
        &self.config
    }

    /// The CLI context for a request about `working_dir` (the settings are read now).
    pub async fn context(&self, working_dir: Option<&str>) -> CliContext {
        // `Claude.holdLaunchesUntil`: startup work that must finish before any CLI starts (the
        // re-read of the Windows user environment, whose `ANTHROPIC_*` values the environment below
        // snapshots) holds the gate. Open at all other times: it then returns at once.
        crate::user_env::launch_gate().wait().await;
        CliContext::build(
            &self.settings,
            working_dir,
            augmented_path::augmented_env(None),
            self.paths.inherited_claude_config_dir(),
        )
        .await
    }

    /// Start a CLI. It is tracked, so [`CliRuntime::shutdown`] ends it, and followed by the
    /// reclaimer of MCP containers. Must be called inside a Tokio runtime.
    pub fn spawn(&self, spec: SpawnSpec) -> Result<CliChild, SpawnError> {
        self.spawner().spawn(spec)
    }

    /// What starts a CLI the way [`CliRuntime::spawn`] does, for code that runs on a task of its
    /// own and cannot hold the runtime (the catalogue probe).
    pub fn spawner(&self) -> CliSpawner {
        CliSpawner {
            live: self.live.clone(),
            reclaimer: Arc::clone(&self.reclaimer),
        }
    }

    /// `Claude.exec`: `claude <args>` to the end, followed by the reclaimer of MCP containers.
    ///
    /// Every CLI the backend starts starts the workspace's MCP servers, and a server configured as
    /// `docker run` leaves its container behind when the CLI goes (#363): `claude --rewind-files`,
    /// the Fable probe and the like are no exception. The reclaim is owed from the start and paid
    /// even when the caller stops waiting.
    pub async fn exec(
        &self,
        context: &CliContext,
        args: &[String],
        options: ExecOptions,
    ) -> Result<command::CommandResult, command::CommandError> {
        let files = crate::mcp::config_files::ClaudeConfig::new(
            context.config_dir.as_deref(),
            self.paths.home(),
        );
        let cwd = options
            .cwd
            .as_ref()
            .map(|dir| dir.to_string_lossy().into_owned());
        self.reclaimer
            .around(files, cwd.as_deref(), context.exec(args, options))
            .await
    }

    /// `claude --version`, shared by simultaneous callers and never cached. `None` when it cannot
    /// be run.
    pub async fn cli_version(&self, context: &CliContext) -> Option<String> {
        self.versions.get(context).await
    }

    /// The CLI catalogue for `working_dir` (`GET_CLI_CONFIG`).
    pub async fn load_cli_config(
        &self,
        context: &CliContext,
        working_dir: &str,
        options: LoadCliConfigOptions,
    ) -> Option<Value> {
        self.config
            .load(context, &self.spawner(), working_dir, options)
            .await
    }

    /// App start: sweep the CLIs a crashed app left behind. Entries of other live apps are left
    /// alone. The MCP containers those CLIs started are removed (`removeContainersById`), and the
    /// sweep is returned for the log.
    pub async fn start(&self) -> SweepResult {
        let result = self.registry.sweep_orphans().await;
        if result.killed > 0 || result.skipped > 0 || !result.mcp_containers.is_empty() {
            tracing::info!(
                killed = result.killed,
                skipped = result.skipped,
                containers = result.mcp_containers.len(),
                "CLI orphan sweep"
            );
        }
        if !result.mcp_containers.is_empty() {
            self.reclaimer
                .remove_containers_by_id(&result.mcp_containers)
                .await;
        }
        result
    }

    /// App exit: end every CLI that is still running (synchronous, so it can run from the exit
    /// hook). Their registry entries are removed; whatever this misses (a hard kill of the app)
    /// the job object ends and the next start's sweep collects.
    pub fn shutdown(&self) -> usize {
        let pids = self.live.pids();
        let ended = self.live.kill_all();
        for pid in pids {
            self.registry.unregister(pid);
        }
        if ended > 0 {
            tracing::info!(count = ended, "ended the running CLIs");
        }
        ended
    }
}
