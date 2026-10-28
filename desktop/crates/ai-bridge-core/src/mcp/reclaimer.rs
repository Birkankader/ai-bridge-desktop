//! Reclaim the Docker containers a `claude` process we spawned left behind.
//!
//! Ports `backend/src/core/mcp-container-reclaimer.ts` and its tests (`findDockerMcpServers` and the
//! ownership windows).
//!
//! # What leaks, and why nothing else can clean it up
//!
//! An MCP server configured as `docker run -i --rm ...` is not the container: the `docker` the CLI
//! spawns is a client attached to a container the daemon owns. Closing that client's stdin, then
//! SIGTERM, then SIGKILL (which is what both the CLI and an MCP client do on shutdown) all land on
//! the client. A server whose PID 1 neither exits on EOF nor handles SIGTERM survives every step,
//! and `--rm` never fires because `--rm` waits for the CONTAINER to exit. Measured: the container
//! is still up after the client is gone, and only `docker rm -f` ends it.
//!
//! Docker records nothing that identifies the client: comparing `docker inspect` before and after
//! killing the client shows not one changed field, and the labels are empty. So an orphan cannot be
//! recognised after the fact, and ownership has to be recorded while we still have it.
//!
//! # Why the CLI process, and not the chat session
//!
//! Each `claude` process starts its own containers and never adopts another process's (measured with
//! three concurrent CLIs, which produced three distinct containers and reused none). MCP stdio is a
//! pipe between one process and one container, so the moment that process exits, its container is
//! unreachable by anyone, forever. That makes process exit the correct trigger, and it is a fact we
//! observe exactly. "The session ended" is not: a chat session outlives many CLI processes (a
//! dropped pipe, a `--resume`, a permission-mode restart all replace it).
//!
//! # How ownership is recorded
//!
//! Snapshot the containers of the configured images before spawning, snapshot again when the process
//! exits, and reclaim the difference. The process lifetime is the window, so nothing older and
//! nothing newer is a candidate. A container still has to match a configured server's image AND its
//! exact `run` arguments to be touched. Two windows that could both have started the same server
//! overlap, and an overlapping window is ambiguous for good: nothing is removed on its behalf.
//!
//! Nothing here runs unless the user actually has a `command: "docker"` MCP server configured, so
//! the common case pays nothing at all, not even a `docker` lookup.
//!
//! # Where it hooks in
//!
//! The Node code attached it inside `Claude.spawnWith`, the funnel of every CLI the backend starts.
//! Here that funnel is `CliRuntime::spawn`, which asks [`McpContainerReclaimer::watch_spawn`] for a
//! [`SpawnWatch`]; the MCP tools probe wraps itself in [`McpContainerReclaimer::around`]; and the
//! app's start hands the containers recorded by CLIs that died with the previous run to
//! [`McpContainerReclaimer::remove_containers_by_id`].

use super::config_files::ClaudeConfig;
use crate::cli::{CliRegistry, Platform};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{watch, Notify};

/// Docker calls are local and quick; a hung daemon must not hold up a spawn.
const DOCKER_TIMEOUT: Duration = Duration::from_secs(5);

/// When, after a spawn, to look for the containers that spawn started.
///
/// A CLI boots and completes its MCP handshake in seconds, so the first probe usually sees
/// everything. The second covers a server that took longer (a cold image, a slow database). Missing
/// one only costs the crash-recovery path: the container is still reclaimed normally when the CLI
/// exits.
const CONTAINER_NOTE_DELAYS: [Duration; 2] = [Duration::from_secs(4), Duration::from_secs(12)];

/// One configured MCP server that runs as `docker run ...`, reduced to what identifies its
/// containers: the image and the command it was told to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerMcpServer {
    /// The image reference exactly as the config spells it.
    pub image: String,
    /// Everything after the image on the `docker run` line, joined as docker reports it.
    pub command: String,
}

/// What `docker` is asked. The real thing runs the binary; the tests keep a set of containers.
#[async_trait]
pub trait DockerCli: Send + Sync {
    /// The stdout of `docker <args>`, or the failure's message.
    async fn run(&self, args: &[String]) -> Result<String, String>;
}

/// Where the configured MCP servers are read from. Real: the settings files. A trait so a test can
/// keep a configuration "still loading".
#[async_trait]
pub trait McpConfigSource: Send + Sync {
    async fn collect(&self, files: &ClaudeConfig, cwd: Option<&str>) -> Vec<Value>;
}

struct SettingsFiles;

#[async_trait]
impl McpConfigSource for SettingsFiles {
    async fn collect(&self, files: &ClaudeConfig, cwd: Option<&str>) -> Vec<Value> {
        files.collect_mcp_server_configs(cwd).await
    }
}

/// `docker` as a child process, with the augmented PATH: the app can be launched by a GUI whose
/// PATH omits where docker lives, the same gap the augmented PATH already closes for `claude`.
struct RealDocker;

#[async_trait]
impl DockerCli for RealDocker {
    async fn run(&self, args: &[String]) -> Result<String, String> {
        use crate::cli::augmented_path::augmented_env;
        use crate::cli::command::{Command, CommandOptions};
        let env = augmented_env(None);
        let docker = crate::cli::locator::resolve_launcher("docker", &env, Platform::current());
        Command::new(docker, args.to_vec())
            .with_options(CommandOptions {
                timeout: Some(DOCKER_TIMEOUT),
                ..CommandOptions::default()
            })
            .exec()
            .await
            .map(|result| result.stdout)
            .map_err(|error| {
                if error.stderr.trim().is_empty() {
                    error.to_string()
                } else {
                    error.stderr.trim().to_owned()
                }
            })
    }
}

/// What was seen before a spawn, carried until the process exits (`ContainerSnapshot`).
pub struct Window {
    servers: Mutex<Vec<DockerMcpServer>>,
    /// Container ids that already existed, and are therefore never ours.
    existing: Mutex<HashSet<String>>,
    /// A same-server CLI overlapped this window, so its new ids cannot be assigned to either
    /// owner. Once ambiguous, the window stays ambiguous.
    ambiguous: AtomicBool,
    config_pending: AtomicBool,
}

impl Window {
    fn servers(&self) -> Vec<DockerMcpServer> {
        lock(&self.servers).clone()
    }

    fn is_ambiguous(&self) -> bool {
        self.ambiguous.load(Ordering::SeqCst)
    }

    /// Whether another CLI's window overlapped this one (tests).
    pub fn ambiguous(&self) -> bool {
        self.is_ambiguous()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn overlaps(first: &[DockerMcpServer], second: &[DockerMcpServer]) -> bool {
    first.iter().any(|a| second.iter().any(|b| a == b))
}

/// The `docker run` MCP servers among a set of configs.
///
/// Only a plain `run` counts. `docker exec` addresses a container someone else started and `docker
/// compose run` builds a name of its own, so neither is a container this created and neither is one
/// to reclaim.
pub fn find_docker_mcp_servers(configs: &[Value]) -> Vec<DockerMcpServer> {
    let mut found = Vec::new();
    for config in configs {
        if config.get("command").and_then(Value::as_str) != Some("docker") {
            continue;
        }
        let args: Vec<&str> = config
            .get("args")
            .and_then(Value::as_array)
            .map(|args| args.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if args.first() != Some(&"run") {
            continue;
        }
        let Some(image) = find_image_arg(&args) else {
            continue;
        };
        let after = args
            .iter()
            .position(|arg| *arg == image)
            .map_or(0, |at| at + 1);
        found.push(DockerMcpServer {
            image: image.to_owned(),
            command: args[after..].join(" "),
        });
    }
    found
}

/// The flags of `docker run` that take their value as the next argument. Docker's own rule, applied
/// to the flags an MCP config realistically uses. A flag not listed here that takes a separate value
/// would make the value look like the image; that misreads which container to watch, and since a
/// mismatch only ever means "reclaim nothing", it fails towards leaving containers alone.
const VALUE_FLAGS: [&str; 30] = [
    "-e",
    "--env",
    "-v",
    "--volume",
    "--name",
    "--network",
    "--net",
    "-p",
    "--publish",
    "-w",
    "--workdir",
    "-u",
    "--user",
    "--entrypoint",
    "--cidfile",
    "--label",
    "-l",
    "--mount",
    "--add-host",
    "--device",
    "--platform",
    "--pull",
    "--restart",
    "--memory",
    "-m",
    "--cpus",
    "--env-file",
    "--tmpfs",
    "--log-driver",
    "--dns",
];

/// The image in a `docker run` argument list: the first argument that is neither a flag nor a
/// flag's value. (`args[0]` is `run`.)
fn find_image_arg<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut index = 1;
    while index < args.len() {
        let arg = args[index];
        if arg.starts_with('-') {
            // `--flag=value` carries its value inline, so only the separate form skips.
            if VALUE_FLAGS.contains(&arg) {
                index += 1;
            }
            index += 1;
            continue;
        }
        return Some(arg);
    }
    None
}

enum Snapshot {
    Pending,
    Done(Option<Arc<Window>>),
}

/// A snapshot that is being taken. Its window is open from the moment it exists.
pub struct PendingSnapshot {
    rx: watch::Receiver<Snapshot>,
}

impl PendingSnapshot {
    /// The window once it is populated; `None` when there is nothing to watch or docker cannot be
    /// reached.
    pub async fn wait(&self) -> Option<Arc<Window>> {
        let mut rx = self.rx.clone();
        let done = rx
            .wait_for(|state| matches!(state, Snapshot::Done(_)))
            .await
            .ok()?;
        match &*done {
            Snapshot::Done(window) => window.clone(),
            Snapshot::Pending => None,
        }
    }
}

pub struct McpContainerReclaimer {
    docker: Arc<dyn DockerCli>,
    configs: Arc<dyn McpConfigSource>,
    registry: Arc<CliRegistry>,
    home: PathBuf,
    /// The windows of CLIs that are still running (`activeContainerWindows`).
    active: Mutex<Vec<Arc<Window>>>,
    /// Reclaims that started but have not finished: shutdown waits for them.
    in_flight: AtomicUsize,
    /// Processes that have closed (their [`ExitGuard`] was dropped) whose reclaim has not started
    /// yet. Counted at the moment of the close so that a shutdown which asks "is anything under
    /// way?" right after the CLIs died does not slip past a reclaim that is only one task switch
    /// away.
    closing: AtomicUsize,
    idle: Notify,
    note_delays: Mutex<Vec<Duration>>,
}

impl McpContainerReclaimer {
    pub fn new(
        docker: Arc<dyn DockerCli>,
        configs: Arc<dyn McpConfigSource>,
        registry: Arc<CliRegistry>,
        home: &Path,
    ) -> Arc<Self> {
        Arc::new(Self {
            docker,
            configs,
            registry,
            home: home.to_path_buf(),
            active: Mutex::default(),
            in_flight: AtomicUsize::new(0),
            closing: AtomicUsize::new(0),
            idle: Notify::new(),
            note_delays: Mutex::new(CONTAINER_NOTE_DELAYS.to_vec()),
        })
    }

    /// The reclaimer of the app: the real `docker`, the user's settings files.
    pub fn native(registry: Arc<CliRegistry>, home: &Path) -> Arc<Self> {
        Self::new(
            Arc::new(RealDocker),
            Arc::new(SettingsFiles),
            registry,
            home,
        )
    }

    // --- windows ----------------------------------------------------------------------------------

    /// `openContainerWindow`: a new window, ambiguous together with every active one it could share
    /// containers with. A window whose configuration is not known yet (`servers` is `None`) could
    /// share with anything.
    fn open_window(&self, servers: Option<Vec<DockerMcpServer>>) -> Arc<Window> {
        let pending = servers.is_none();
        let window = Arc::new(Window {
            servers: Mutex::new(servers.unwrap_or_default()),
            existing: Mutex::default(),
            ambiguous: AtomicBool::new(false),
            config_pending: AtomicBool::new(pending),
        });
        let mut active = lock(&self.active);
        for other in active.iter() {
            if other.config_pending.load(Ordering::SeqCst)
                || window.config_pending.load(Ordering::SeqCst)
                || overlaps(&other.servers(), &window.servers())
            {
                other.ambiguous.store(true, Ordering::SeqCst);
                window.ambiguous.store(true, Ordering::SeqCst);
            }
        }
        active.push(Arc::clone(&window));
        window
    }

    fn close_window(&self, window: &Arc<Window>) {
        lock(&self.active).retain(|other| !Arc::ptr_eq(other, window));
    }

    // --- snapshots --------------------------------------------------------------------------------

    /// `snapshotContainers(servers)`: note which containers of these servers' images already exist.
    /// `None` when there is nothing to watch or docker cannot be reached, and a `None` snapshot
    /// makes the matching reclaim a no-op. Never fails: setting up a cleanup must not stop the
    /// spawn the user actually asked for.
    pub async fn snapshot_containers(&self, servers: Vec<DockerMcpServer>) -> Option<Arc<Window>> {
        if servers.is_empty() {
            return None;
        }
        let window = self.open_window(Some(servers));
        self.populate(window).await
    }

    async fn populate(&self, window: Arc<Window>) -> Option<Arc<Window>> {
        match self.list_container_ids(&window.servers()).await {
            Ok(ids) => {
                *lock(&window.existing) = ids.into_iter().collect();
                Some(window)
            }
            Err(error) => {
                self.close_window(&window);
                tracing::warn!(%error, "MCP container snapshot skipped");
                None
            }
        }
    }

    /// `snapshotMcpContainers(cwd)`: snapshot ahead of spawning a `claude` for this workspace.
    ///
    /// The window is opened NOW, before the configuration I/O resolves: until those files answer,
    /// an overlapping owner must be treated as unknown. Reads the configuration first so that a
    /// user with no `docker run` MCP server (which is most users) never reaches a `docker` command
    /// at all.
    pub fn start_snapshot(
        self: &Arc<Self>,
        files: ClaudeConfig,
        cwd: Option<String>,
    ) -> PendingSnapshot {
        let window = self.open_window(None);
        let (tx, rx) = watch::channel(Snapshot::Pending);
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let configs = this.configs.collect(&files, cwd.as_deref()).await;
            let servers = find_docker_mcp_servers(&configs);
            *lock(&window.servers) = servers.clone();
            window.config_pending.store(false, Ordering::SeqCst);
            let outcome = if servers.is_empty() {
                this.close_window(&window);
                None
            } else {
                this.populate(window).await
            };
            tx.send_replace(Snapshot::Done(outcome));
        });
        PendingSnapshot { rx }
    }

    // --- reclaiming -------------------------------------------------------------------------------

    /// `reclaimContainers(snapshot)`: remove the containers that appeared during the window and
    /// match one of the configured servers. The ids removed, for the log and for tests. Never
    /// fails, for the same reason as the snapshot: this runs when a process has just ended.
    pub async fn reclaim_containers(&self, snapshot: Option<Arc<Window>>) -> Vec<String> {
        let Some(window) = snapshot else {
            return Vec::new();
        };
        let reclaimed = self.reclaim_window(&window).await;
        self.close_window(&window);
        reclaimed
    }

    async fn reclaim_window(&self, window: &Arc<Window>) -> Vec<String> {
        if window.is_ambiguous() {
            return Vec::new();
        }
        let appeared = match self.appeared_since_snapshot(window).await {
            Ok(appeared) => appeared,
            Err(error) => {
                tracing::warn!(%error, "MCP container reclaim skipped");
                return Vec::new();
            }
        };
        if window.is_ambiguous() || appeared.is_empty() {
            return Vec::new();
        }
        let mut reclaimed = Vec::new();
        for id in appeared {
            if window.is_ambiguous() {
                break;
            }
            match self.docker.run(&words(&["rm", "-f", &id])).await {
                Ok(_) => reclaimed.push(id),
                // A container that is already gone is the outcome we wanted.
                Err(error) => {
                    tracing::warn!(container = %short(&id), %error, "MCP container not removed")
                }
            }
        }
        if !reclaimed.is_empty() {
            tracing::info!(
                "Reclaimed {} MCP docker container(s) left by an exited CLI: {}",
                reclaimed.len(),
                reclaimed
                    .iter()
                    .map(|id| short(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        reclaimed
    }

    /// `withMcpContainerReclaim(cwd, run)`: run something that spawns a process we do not hold a
    /// handle to (an MCP server of our own connection, a short `claude mcp` command), then reclaim
    /// whatever MCP containers it left behind. The reclaim is awaited rather than fired off, so a
    /// caller that returns to an idle app still gets its containers cleaned up. It costs a couple
    /// of local docker calls, and only when a `docker run` server is configured.
    ///
    /// The reclaim is owed from the moment this starts, not from the moment `run` returns: Node
    /// attached it to the child's `close`, which comes whether or not anybody still waits for the
    /// answer. Here that is the drop of the guard. When the caller goes away (the panel closed, the
    /// request cancelled, the app quitting) `run` is dropped, which ends the child, and the guard
    /// hands the reclaim to a task of its own; [`McpContainerReclaimer::drain`] waits for it.
    pub async fn around<T>(
        self: &Arc<Self>,
        files: ClaudeConfig,
        cwd: Option<&str>,
        run: impl Future<Output = T>,
    ) -> T {
        let pending = self.start_snapshot(files, cwd.map(str::to_owned));
        let mut owed = OwedReclaim::new(self, pending);
        // The snapshot is taken before the work starts, so what the work starts is what is new.
        owed.wait_for_snapshot().await;
        let output = run.await;
        owed.reclaim().await;
        output
    }

    /// `removeContainersById(ids)`: remove containers recorded against CLIs that are now gone (the
    /// start-up sweep). Removal is by id alone because each id was only recorded after it matched a
    /// configured server inside its CLI's own window; Docker ids are not reused, so that judgement
    /// still holds. An id that is already gone is the wanted outcome.
    pub async fn remove_containers_by_id(&self, ids: &[String]) -> Vec<String> {
        let mut removed = Vec::new();
        for id in ids {
            // Already removed, or docker is unreachable: nothing left to do either way.
            if self.docker.run(&words(&["rm", "-f", id])).await.is_ok() {
                removed.push(id.clone());
            }
        }
        if !removed.is_empty() {
            tracing::info!(
                "Reclaimed {} MCP docker container(s) stranded by a killed app: {}",
                removed.len(),
                removed
                    .iter()
                    .map(|id| short(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        removed
    }

    // --- following a spawned CLI --------------------------------------------------------------------

    /// What a spawn needs to be followed (`attachMcpContainerReclaim`, in two steps because the pid
    /// exists only after the spawn): [`SpawnWatch::exit_guard`] goes into the child's hold list, and
    /// [`SpawnWatch::started`] is called once it runs.
    pub fn watch_spawn(
        self: &Arc<Self>,
        cwd: Option<&Path>,
        config_dir: Option<&Path>,
    ) -> SpawnWatch {
        let (closed, _) = watch::channel(false);
        SpawnWatch {
            reclaimer: Arc::clone(self),
            cwd: cwd.map(|dir| dir.to_string_lossy().into_owned()),
            files: ClaudeConfig::new(config_dir, &self.home),
            closed: Arc::new(closed),
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// `attachMcpContainerReclaim(proc, cwd)` for a process that is running: start the snapshot (its
    /// window opens now), record its containers on the registry entry for crash recovery, and
    /// reclaim them when `closed` says the process has ended.
    pub fn watch_process(
        self: &Arc<Self>,
        files: ClaudeConfig,
        cwd: Option<String>,
        pid: u32,
        closed: watch::Receiver<bool>,
    ) {
        let snapshot = self.start_snapshot(files, cwd);
        let note = {
            let this = Arc::clone(self);
            let snapshot = PendingSnapshot {
                rx: snapshot.rx.clone(),
            };
            let closed = closed.clone();
            async move {
                this.note_containers_for_crash_recovery(pid, snapshot, closed)
                    .await
            }
        };
        tokio::spawn(note);

        let this = Arc::clone(self);
        tokio::spawn(async move {
            let mut closed = closed;
            // A sender that is gone also means the process is.
            let _ = closed.wait_for(|closed| *closed).await;
            this.in_flight.fetch_add(1, Ordering::SeqCst);
            // Saturating: only a process followed through a SpawnWatch was counted as closing.
            this.settle_one_closing();
            let snapshot = snapshot.wait().await;
            this.reclaim_containers(snapshot).await;
            this.in_flight.fetch_sub(1, Ordering::SeqCst);
            this.idle.notify_waiters();
        });
    }

    /// Record this CLI's containers on its registry entry, so an app killed outright does not
    /// strand them.
    ///
    /// The normal reclaim runs when the CLI exits; an app killed outright never runs it, and by the
    /// next start there is no way to work out which containers were that CLI's. So they are written
    /// down while the answer is still knowable. Only chat CLIs have a registry entry, so recording
    /// is a no-op for everything else. Probing is skipped once the process has exited, which is
    /// what keeps short-lived commands from paying for two `docker ps` calls they cannot use.
    async fn note_containers_for_crash_recovery(
        &self,
        pid: u32,
        snapshot: PendingSnapshot,
        closed: watch::Receiver<bool>,
    ) {
        let Some(window) = snapshot.wait().await else {
            return;
        };
        let delays = lock(&self.note_delays).clone();
        for delay in delays {
            tokio::time::sleep(delay).await;
            if *closed.borrow() || window.is_ambiguous() {
                return;
            }
            match self.appeared_since_snapshot(&window).await {
                Ok(appeared) => {
                    if window.is_ambiguous() {
                        return;
                    }
                    self.registry.record_containers(pid, &appeared);
                }
                Err(error) => {
                    tracing::warn!(%error, "MCP container note skipped");
                    return;
                }
            }
        }
    }

    /// One owed reclaim has started (a process followed through a [`SpawnWatch`]) or is over (an
    /// [`McpContainerReclaimer::around`]): it no longer counts as closing. Saturating, because the
    /// close of a process that was never counted arrives here too.
    fn settle_one_closing(&self) {
        let _ = self
            .closing
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        self.idle.notify_waiters();
    }

    /// `drainMcpContainerReclaims(timeoutMs)`: wait for reclaims already under way, so shutdown
    /// does not exit out from under them. Bounded, because a hung docker daemon must not keep the
    /// app alive: whatever has not finished by then is left to the next start's own cleanup.
    pub async fn drain(&self, timeout: Duration) {
        let finished = async {
            loop {
                let notified = self.idle.notified();
                if self.in_flight.load(Ordering::SeqCst) + self.closing.load(Ordering::SeqCst) == 0
                {
                    return;
                }
                notified.await;
            }
        };
        let _ = tokio::time::timeout(timeout, finished).await;
    }

    /// The same, with the four seconds the Node backend allowed.
    pub async fn drain_default(&self) {
        self.drain(Duration::from_secs(4)).await;
    }

    // --- docker -----------------------------------------------------------------------------------

    /// Containers that appeared since the snapshot AND match a configured server. Both halves
    /// matter. The window says the container is one this CLI could have started; the argument match
    /// says it is one of the servers the workspace configures rather than something the user
    /// launched from the same image by hand. Neither alone is identity, which is why nothing acts
    /// on one of them.
    async fn appeared_since_snapshot(&self, window: &Arc<Window>) -> Result<Vec<String>, String> {
        let servers = window.servers();
        let now = self.list_container_ids(&servers).await?;
        let fresh: Vec<String> = {
            let existing = lock(&window.existing);
            now.into_iter()
                .filter(|id| !existing.contains(id))
                .collect()
        };
        let mut matching = Vec::new();
        for id in fresh {
            if self.matches_configured_command(&id, &servers).await {
                matching.push(id);
            }
        }
        Ok(matching)
    }

    /// Container ids (running or not) for every configured image, in the order docker listed them.
    async fn list_container_ids(&self, servers: &[DockerMcpServer]) -> Result<Vec<String>, String> {
        let mut ids: Vec<String> = Vec::new();
        let mut images: Vec<&str> = Vec::new();
        for server in servers {
            if !images.contains(&server.image.as_str()) {
                images.push(&server.image);
            }
        }
        for image in images {
            let stdout = self
                .docker
                .run(&words(&[
                    "ps",
                    "-aq",
                    "--filter",
                    &format!("ancestor={image}"),
                ]))
                .await?;
            for id in stdout
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
            {
                if !ids.iter().any(|seen| seen == id) {
                    ids.push(id.to_owned());
                }
            }
        }
        Ok(ids)
    }

    /// Whether a container was started with the image AND the command one of the configured servers
    /// specifies. Both have to match. The image alone is not identity: a user running the same MCP
    /// image by hand would look identical, and the point of this check is that their container is
    /// not ours to remove.
    async fn matches_configured_command(&self, id: &str, servers: &[DockerMcpServer]) -> bool {
        let stdout = match self
            .docker
            .run(&words(&[
                "inspect",
                id,
                "--format",
                "{{.Config.Image}}\t{{join .Config.Cmd \" \"}}",
            ]))
            .await
        {
            Ok(stdout) => stdout,
            // The container went away between listing it and inspecting it: a short-lived server
            // exiting on its own is exactly that. Not a match, and specifically not a reason to
            // abandon the other candidates: letting this fail aborted the whole reclaim for that
            // CLI, so one vanished container stranded every other one.
            Err(_) => return false,
        };
        let trimmed = stdout.trim();
        let (image, command) = trimmed.split_once('\t').unwrap_or((trimmed, ""));
        servers
            .iter()
            .any(|server| server.image == image && server.command == command.trim())
    }

    /// The delays of the crash-recovery notes (tests shorten them).
    pub fn set_note_delays(&self, delays: Vec<Duration>) {
        *lock(&self.note_delays) = delays;
    }
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn short(id: &str) -> &str {
    id.get(..12).unwrap_or(id)
}

/// A reclaim owed for the work of [`McpContainerReclaimer::around`], paid when the work is over -
/// or, when the caller goes away first, by a task of its own.
///
/// It counts in [`McpContainerReclaimer::closing`] from the start, so a shutdown that asks whether
/// anything is under way does not slip past a request that is being dropped at that moment.
struct OwedReclaim {
    reclaimer: Arc<McpContainerReclaimer>,
    /// `None` once paid, or once handed to the background task.
    pending: Option<PendingSnapshot>,
    paid: bool,
}

impl OwedReclaim {
    fn new(reclaimer: &Arc<McpContainerReclaimer>, pending: PendingSnapshot) -> Self {
        reclaimer.closing.fetch_add(1, Ordering::SeqCst);
        Self {
            reclaimer: Arc::clone(reclaimer),
            pending: Some(pending),
            paid: false,
        }
    }

    async fn wait_for_snapshot(&self) {
        if let Some(pending) = &self.pending {
            let _ = pending.wait().await;
        }
    }

    /// The normal end: reclaim and wait for it. Dropped halfway (the caller went away during the
    /// docker calls), the drop pays it again in the background; removing a container that is
    /// already gone is the outcome that was wanted.
    async fn reclaim(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        let snapshot = pending.wait().await;
        self.reclaimer.reclaim_containers(snapshot).await;
        self.paid = true;
    }
}

impl Drop for OwedReclaim {
    fn drop(&mut self) {
        let reclaimer = Arc::clone(&self.reclaimer);
        let pending = self.pending.take();
        match (self.paid, pending) {
            (false, Some(pending)) => {
                let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                    // No runtime left to pay it in: the app is going away, and the next start's
                    // sweep covers the CLIs it recorded.
                    reclaimer.settle_one_closing();
                    return;
                };
                runtime.spawn(async move {
                    let snapshot = pending.wait().await;
                    reclaimer.reclaim_containers(snapshot).await;
                    reclaimer.settle_one_closing();
                });
            }
            _ => reclaimer.settle_one_closing(),
        }
    }
}

/// A spawn that is being followed. See [`McpContainerReclaimer::watch_spawn`].
pub struct SpawnWatch {
    reclaimer: Arc<McpContainerReclaimer>,
    cwd: Option<String>,
    files: ClaudeConfig,
    closed: Arc<watch::Sender<bool>>,
    /// [`SpawnWatch::started`] was called: a process is being followed, so its close is counted.
    started: Arc<AtomicBool>,
}

impl SpawnWatch {
    /// A value to keep alive for as long as the process runs; dropping it says the process closed.
    /// `SpawnSpec::hold` drops it after the exit.
    pub fn exit_guard(&self) -> ExitGuard {
        ExitGuard {
            closed: Arc::clone(&self.closed),
            started: Arc::clone(&self.started),
            reclaimer: Arc::clone(&self.reclaimer),
        }
    }

    /// The process runs: follow it.
    pub fn started(self, pid: u32) {
        self.started.store(true, Ordering::SeqCst);
        let closed = self.closed.subscribe();
        self.reclaimer
            .watch_process(self.files, self.cwd, pid, closed);
    }
}

/// Says "the process closed" when it is dropped (the `close` event of a Node child).
pub struct ExitGuard {
    closed: Arc<watch::Sender<bool>>,
    started: Arc<AtomicBool>,
    reclaimer: Arc<McpContainerReclaimer>,
}

impl Drop for ExitGuard {
    fn drop(&mut self) {
        if self.started.load(Ordering::SeqCst) {
            self.reclaimer.closing.fetch_add(1, Ordering::SeqCst);
        }
        self.closed.send_replace(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    // --- find_docker_mcp_servers -------------------------------------------------------------------
    //
    // `find_docker_mcp_servers` decides what the reclaimer is allowed to touch, so it is the piece
    // worth pinning down: everything downstream only ever removes a container that matched one of
    // these entries. It is pure, so none of this needs a Docker daemon.

    fn stdio(command: &str, args: &[&str]) -> Value {
        json!({ "type": "stdio", "command": command, "args": args })
    }

    fn server(image: &str, command: &str) -> DockerMcpServer {
        DockerMcpServer {
            image: image.into(),
            command: command.into(),
        }
    }

    #[test]
    fn reads_the_image_and_the_command_out_of_a_plain_docker_run() {
        let config = stdio(
            "docker",
            &[
                "run",
                "-i",
                "--rm",
                "crystaldba/postgres-mcp:latest",
                "--access-mode=restricted",
            ],
        );
        assert_eq!(
            find_docker_mcp_servers(&[config]),
            [server(
                "crystaldba/postgres-mcp:latest",
                "--access-mode=restricted"
            )]
        );
    }

    #[test]
    fn skips_the_values_of_flags_that_take_one_so_dash_e_var_is_not_read_as_the_image() {
        let config = stdio(
            "docker",
            &[
                "run",
                "-i",
                "--rm",
                "-e",
                "DATABASE_URI",
                "--name",
                "pg",
                "my/image:1",
                "serve",
            ],
        );
        assert_eq!(
            find_docker_mcp_servers(&[config]),
            [server("my/image:1", "serve")]
        );
    }

    #[test]
    fn keeps_an_inline_flag_value_from_consuming_the_image() {
        let config = stdio("docker", &["run", "--network=host", "my/image:1"]);
        assert_eq!(
            find_docker_mcp_servers(&[config]),
            [server("my/image:1", "")]
        );
    }

    #[test]
    fn ignores_servers_that_are_not_run_through_docker_at_all() {
        assert!(find_docker_mcp_servers(&[stdio("npx", &["some-mcp-server"])]).is_empty());
    }

    #[test]
    fn ignores_docker_exec_which_addresses_a_container_it_did_not_start() {
        assert!(
            find_docker_mcp_servers(&[stdio("docker", &["exec", "-i", "running", "serve"])])
                .is_empty()
        );
    }

    #[test]
    fn ignores_docker_compose_run_whose_container_is_not_identified_this_way() {
        assert!(
            find_docker_mcp_servers(&[stdio("docker", &["compose", "run", "--rm", "svc"])])
                .is_empty()
        );
    }

    #[test]
    fn ignores_a_docker_run_with_no_image_argument_at_all() {
        assert!(find_docker_mcp_servers(&[stdio("docker", &["run", "-i", "--rm"])]).is_empty());
    }

    #[test]
    fn ignores_null_entries_which_is_how_unknown_configs_arrive() {
        assert!(find_docker_mcp_servers(&[Value::Null, json!("text")]).is_empty());
    }

    #[test]
    fn finds_every_docker_server_in_a_mixed_configuration() {
        let configs = [
            stdio("npx", &["a"]),
            stdio("docker", &["run", "-i", "--rm", "img/one", "x"]),
            json!({ "type": "http", "url": "http://localhost:1" }),
            stdio("docker", &["run", "img/two"]),
        ];
        assert_eq!(
            find_docker_mcp_servers(&configs),
            [server("img/one", "x"), server("img/two", "")]
        );
    }

    #[test]
    fn a_config_with_no_args_is_not_a_docker_run() {
        assert!(find_docker_mcp_servers(&[json!({ "command": "docker" })]).is_empty());
    }

    // --- the ownership windows ---------------------------------------------------------------------

    /// A docker daemon with a set of containers, like the one the Node tests scripted.
    #[derive(Default)]
    struct FakeDocker {
        containers: Mutex<BTreeSet<String>>,
        removed: Mutex<Vec<String>>,
        /// Containers that vanish between `ps` and `inspect`.
        vanish_on_inspect: Mutex<HashSet<String>>,
        unreachable: AtomicBool,
        calls: Mutex<Vec<Vec<String>>>,
        /// How long every call takes.
        delay: Mutex<Duration>,
    }

    impl FakeDocker {
        fn add(&self, id: &str) {
            self.containers.lock().unwrap().insert(id.to_owned());
        }

        fn containers(&self) -> Vec<String> {
            self.containers.lock().unwrap().iter().cloned().collect()
        }

        fn removed(&self) -> Vec<String> {
            self.removed.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl DockerCli for FakeDocker {
        async fn run(&self, args: &[String]) -> Result<String, String> {
            self.calls.lock().unwrap().push(args.to_vec());
            let delay = *self.delay.lock().unwrap();
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            if self.unreachable.load(Ordering::SeqCst) {
                return Err("Cannot connect to the Docker daemon".into());
            }
            match args[0].as_str() {
                "ps" => Ok(self
                    .containers
                    .lock()
                    .unwrap()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")),
                "inspect" => {
                    if self.vanish_on_inspect.lock().unwrap().contains(&args[1]) {
                        return Err("No such object".into());
                    }
                    Ok("fixture/mcp\tserve\n".into())
                }
                "rm" => {
                    self.removed.lock().unwrap().push(args[2].clone());
                    self.containers.lock().unwrap().remove(&args[2]);
                    Ok(args[2].clone())
                }
                other => panic!("unexpected fixture command {other}"),
            }
        }
    }

    struct Configs {
        configs: Vec<Value>,
        /// When set, `collect` waits for it: a configuration that is still loading.
        gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    }

    #[async_trait]
    impl McpConfigSource for Configs {
        async fn collect(&self, _: &ClaudeConfig, _: Option<&str>) -> Vec<Value> {
            let gate = self.gate.lock().unwrap().take();
            if let Some(gate) = gate {
                let _ = gate.await;
            }
            self.configs.clone()
        }
    }

    fn fixture_servers() -> Vec<DockerMcpServer> {
        vec![server("fixture/mcp", "serve")]
    }

    fn fixture_config() -> Vec<Value> {
        vec![stdio(
            "docker",
            &["run", "-i", "--rm", "fixture/mcp", "serve"],
        )]
    }

    struct Rig {
        _dir: tempfile::TempDir,
        docker: Arc<FakeDocker>,
        registry: Arc<CliRegistry>,
        reclaimer: Arc<McpContainerReclaimer>,
    }

    impl Rig {
        fn new(configs: Configs) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let docker = Arc::new(FakeDocker::default());
            let registry = Arc::new(CliRegistry::new(dir.path().join("cli-registry")));
            let reclaimer = McpContainerReclaimer::new(
                docker.clone(),
                Arc::new(configs),
                registry.clone(),
                dir.path(),
            );
            Self {
                _dir: dir,
                docker,
                registry,
                reclaimer,
            }
        }

        fn with_config() -> Self {
            Self::new(Configs {
                configs: fixture_config(),
                gate: Mutex::new(None),
            })
        }

        fn files(&self) -> ClaudeConfig {
            ClaudeConfig::new(None, self._dir.path())
        }
    }

    #[tokio::test]
    async fn does_not_remove_containers_of_another_live_cli_with_an_overlapping_identical_server_window(
    ) {
        let rig = Rig::with_config();
        let first = rig.reclaimer.snapshot_containers(fixture_servers()).await;
        rig.docker.add("container-a");
        let second = rig.reclaimer.snapshot_containers(fixture_servers()).await;
        rig.docker.add("container-b");
        assert!(rig.reclaimer.reclaim_containers(first).await.is_empty());
        assert!(rig.reclaimer.reclaim_containers(second).await.is_empty());
        assert!(rig.docker.removed().is_empty());
        assert_eq!(rig.docker.containers(), ["container-a", "container-b"]);
    }

    #[tokio::test]
    async fn retains_cleanup_for_an_isolated_cli_and_releases_its_completed_window() {
        let rig = Rig::with_config();
        let first = rig.reclaimer.snapshot_containers(fixture_servers()).await;
        rig.docker.add("container-a");
        assert_eq!(
            rig.reclaimer.reclaim_containers(first).await,
            ["container-a"]
        );
        let second = rig.reclaimer.snapshot_containers(fixture_servers()).await;
        rig.docker.add("container-b");
        assert_eq!(
            rig.reclaimer.reclaim_containers(second).await,
            ["container-b"]
        );
    }

    #[tokio::test]
    async fn windows_of_different_servers_do_not_make_each_other_ambiguous() {
        let rig = Rig::with_config();
        let first = rig
            .reclaimer
            .snapshot_containers(fixture_servers())
            .await
            .unwrap();
        let second = rig
            .reclaimer
            .snapshot_containers(vec![server("other/img", "")])
            .await
            .unwrap();
        assert!(!first.ambiguous() && !second.ambiguous());
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_persist_ambiguous_ids_for_destructive_cleanup_on_the_next_start() {
        let rig = Rig::with_config();
        rig.registry.register(42001, "s1", "/fixture");
        rig.registry.register(42002, "s2", "/fixture");
        let (first_close, second_close) = (watch::channel(false), watch::channel(false));
        rig.reclaimer.watch_process(
            rig.files(),
            Some("/fixture".into()),
            42001,
            first_close.1.clone(),
        );
        tokio::task::yield_now().await;
        rig.docker.add("container-a");
        rig.reclaimer.watch_process(
            rig.files(),
            Some("/fixture".into()),
            42002,
            second_close.1.clone(),
        );
        tokio::task::yield_now().await;
        rig.docker.add("container-b");
        tokio::time::sleep(Duration::from_secs(5)).await;
        tokio::task::yield_now().await;
        for entry in rig.registry.read_entries() {
            assert!(entry.mcp_containers.is_none(), "{entry:?}");
        }
        first_close.0.send_replace(true);
        second_close.0.send_replace(true);
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert!(rig.docker.removed().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn treats_a_still_loading_configuration_as_an_unknown_overlapping_owner() {
        let (finish, gate) = tokio::sync::oneshot::channel();
        let rig = Rig::new(Configs {
            configs: fixture_config(),
            gate: Mutex::new(Some(gate)),
        });
        let first_close = watch::channel(false);
        let second_close = watch::channel(false);
        rig.reclaimer.watch_process(
            rig.files(),
            Some("/fixture".into()),
            42101,
            first_close.1.clone(),
        );
        rig.reclaimer.watch_process(
            rig.files(),
            Some("/fixture".into()),
            42102,
            second_close.1.clone(),
        );
        tokio::task::yield_now().await;
        rig.docker.add("container-a");
        rig.docker.add("container-b");
        second_close.0.send_replace(true);
        tokio::task::yield_now().await;
        let _ = finish.send(());
        tokio::task::yield_now().await;
        first_close.0.send_replace(true);
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert!(rig.docker.removed().is_empty());
    }

    // --- the flow around a spawn --------------------------------------------------------------------

    #[tokio::test(start_paused = true)]
    async fn a_cli_that_exits_has_the_containers_it_started_removed() {
        let rig = Rig::with_config();
        let close = watch::channel(false);
        rig.reclaimer
            .watch_process(rig.files(), None, 7, close.1.clone());
        tokio::task::yield_now().await;
        rig.docker.add("started-by-the-cli");
        close.0.send_replace(true);
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        // `drain` only waits for a reclaim that has started; give the close task its turn first.
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert_eq!(rig.docker.removed(), ["started-by-the-cli"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_containers_of_a_running_cli_are_written_to_its_registry_entry() {
        let rig = Rig::with_config();
        rig.registry.register(7, "s1", "/fixture");
        let close = watch::channel(false);
        rig.reclaimer
            .watch_process(rig.files(), Some("/fixture".into()), 7, close.1.clone());
        tokio::task::yield_now().await;
        rig.docker.add("alive-1");
        tokio::time::sleep(Duration::from_secs(5)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        let entry = rig
            .registry
            .read_entries()
            .into_iter()
            .find(|e| e.pid == 7)
            .unwrap();
        assert_eq!(
            entry.mcp_containers.as_deref(),
            Some(&["alive-1".to_owned()][..])
        );
        // A slower server is added by the second probe, not substituted.
        rig.docker.add("alive-2");
        tokio::time::sleep(Duration::from_secs(13)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        let entry = rig
            .registry
            .read_entries()
            .into_iter()
            .find(|e| e.pid == 7)
            .unwrap();
        assert_eq!(entry.mcp_containers.unwrap(), ["alive-1", "alive-2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cli_that_has_already_exited_is_not_probed_for_the_registry() {
        let rig = Rig::with_config();
        rig.registry.register(8, "s1", "/fixture");
        let close = watch::channel(false);
        rig.reclaimer
            .watch_process(rig.files(), None, 8, close.1.clone());
        tokio::task::yield_now().await;
        rig.docker.add("late");
        close.0.send_replace(true);
        tokio::time::sleep(Duration::from_secs(5)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(rig.registry.read_entries()[0].mcp_containers.is_none());
    }

    #[tokio::test]
    async fn nothing_touches_docker_when_no_docker_server_is_configured() {
        let rig = Rig::new(Configs {
            configs: vec![stdio("npx", &["a"])],
            gate: Mutex::new(None),
        });
        let value = rig
            .reclaimer
            .around(rig.files(), Some("/ws"), async { 41 })
            .await;
        assert_eq!(value, 41);
        assert!(rig.docker.calls.lock().unwrap().is_empty());
        assert!(lock(&rig.reclaimer.active).is_empty());
    }

    #[tokio::test]
    async fn around_removes_what_the_wrapped_work_started_and_returns_its_value() {
        let rig = Rig::with_config();
        rig.docker.add("old");
        let docker = rig.docker.clone();
        let value = rig
            .reclaimer
            .around(rig.files(), None, async move {
                docker.add("born-during");
                "result"
            })
            .await;
        assert_eq!(value, "result");
        // Only the one that appeared during the window; the pre-existing one is never ours.
        assert_eq!(rig.docker.removed(), ["born-during"]);
        assert_eq!(rig.docker.containers(), ["old"]);
        assert!(lock(&rig.reclaimer.active).is_empty());
    }

    #[tokio::test]
    async fn around_closes_its_window_when_the_work_is_dropped_halfway() {
        let rig = Rig::with_config();
        let reclaimer = rig.reclaimer.clone();
        let files = rig.files();
        let work = reclaimer.around(files, None, std::future::pending::<()>());
        let _ = tokio::time::timeout(Duration::from_millis(100), work).await;
        // The reclaim the dropped request owed is paid by a task of its own.
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert!(lock(&rig.reclaimer.active).is_empty());
    }

    // `claude mcp list` / `get` and the tools probe are cancelled when the panel closes or the app
    // quits. The child dies with the dropped request, and what it started in docker does not.
    #[tokio::test(start_paused = true)]
    async fn a_cancelled_around_still_removes_what_its_work_started() {
        let rig = Rig::with_config();
        rig.docker.add("old");
        let docker = rig.docker.clone();
        let work = rig.reclaimer.around(rig.files(), None, async move {
            docker.add("born-before-the-cancel");
            std::future::pending::<()>().await
        });
        let _ = tokio::time::timeout(Duration::from_secs(5), work).await;
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert_eq!(rig.docker.removed(), ["born-before-the-cancel"]);
        assert_eq!(rig.docker.containers(), ["old"]);
        assert!(lock(&rig.reclaimer.active).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn drain_waits_for_the_reclaim_of_a_request_that_was_cancelled() {
        let rig = Rig::with_config();
        *rig.docker.delay.lock().unwrap() = Duration::from_millis(500);
        let docker = rig.docker.clone();
        let work = rig.reclaimer.around(rig.files(), None, async move {
            docker.add("born");
            std::future::pending::<()>().await
        });
        let _ = tokio::time::timeout(Duration::from_secs(5), work).await;
        // Under way, not done: `ps`, `inspect` and `rm` take half a second each.
        assert!(rig.docker.removed().is_empty());
        let before = tokio::time::Instant::now();
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert_eq!(rig.docker.removed(), ["born"]);
        assert!(
            before.elapsed() >= Duration::from_secs(1),
            "{:?}",
            before.elapsed()
        );
        assert_eq!(rig.reclaimer.closing.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_cancelled_before_its_snapshot_is_ready_does_not_leave_a_window_open() {
        let (open, gate) = tokio::sync::oneshot::channel();
        let rig = Rig::new(Configs {
            configs: fixture_config(),
            gate: Mutex::new(Some(gate)),
        });
        let work = rig
            .reclaimer
            .around(rig.files(), None, std::future::pending::<()>());
        let _ = tokio::time::timeout(Duration::from_secs(1), work).await;
        // The configuration answers late: the window it opens is closed by the owed reclaim.
        assert_eq!(lock(&rig.reclaimer.active).len(), 1);
        open.send(()).unwrap();
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert!(lock(&rig.reclaimer.active).is_empty());
    }

    #[tokio::test]
    async fn a_container_that_vanishes_before_inspection_does_not_strand_the_others() {
        // Observed once in real use (`docker inspect ... No such object`): the failure used to
        // abort the whole reclaim for that CLI.
        let rig = Rig::with_config();
        let window = rig.reclaimer.snapshot_containers(fixture_servers()).await;
        rig.docker.add("gone");
        rig.docker.add("stays-ours");
        rig.docker
            .vanish_on_inspect
            .lock()
            .unwrap()
            .insert("gone".into());
        assert_eq!(
            rig.reclaimer.reclaim_containers(window).await,
            ["stays-ours"]
        );
    }

    #[tokio::test]
    async fn only_a_container_with_the_configured_command_is_removed() {
        // The user started the same image by hand with another command.
        let rig = Rig::new(Configs {
            configs: vec![stdio("docker", &["run", "fixture/mcp", "other"])],
            gate: Mutex::new(None),
        });
        let window = rig
            .reclaimer
            .snapshot_containers(vec![server("fixture/mcp", "other")])
            .await;
        rig.docker.add("by-hand"); // inspect says `serve`, the config says `other`
        assert!(rig.reclaimer.reclaim_containers(window).await.is_empty());
        assert_eq!(rig.docker.containers(), ["by-hand"]);
    }

    #[tokio::test]
    async fn an_unreachable_docker_gives_no_snapshot_and_no_window() {
        let rig = Rig::with_config();
        rig.docker.unreachable.store(true, Ordering::SeqCst);
        assert!(rig
            .reclaimer
            .snapshot_containers(fixture_servers())
            .await
            .is_none());
        assert!(lock(&rig.reclaimer.active).is_empty());
        assert!(rig.reclaimer.reclaim_containers(None).await.is_empty());
    }

    #[tokio::test]
    async fn the_start_up_sweep_removes_recorded_ids_and_ignores_the_ones_already_gone() {
        let rig = Rig::with_config();
        rig.docker.add("recorded");
        let removed = rig
            .reclaimer
            .remove_containers_by_id(&["recorded".to_owned(), "never-existed".to_owned()])
            .await;
        // Removing an id docker does not know is "already gone", which the fake answers as success.
        assert_eq!(removed, ["recorded", "never-existed"]);
        rig.docker.unreachable.store(true, Ordering::SeqCst);
        assert!(rig
            .reclaimer
            .remove_containers_by_id(&["x".to_owned()])
            .await
            .is_empty());
    }

    #[tokio::test]
    async fn a_spawn_watch_follows_the_guard_it_handed_out() {
        let rig = Rig::with_config();
        let watching = rig.reclaimer.watch_spawn(Some(Path::new("/work")), None);
        let guard = watching.exit_guard();
        watching.started(99);
        tokio::task::yield_now().await;
        rig.docker.add("child");
        // The container belongs to the window; the guard dropping is the process closing.
        drop(guard);
        for _ in 0..50 {
            tokio::task::yield_now().await;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert_eq!(rig.docker.removed(), ["child"]);
    }

    #[tokio::test]
    async fn drain_returns_at_once_when_nothing_is_in_flight_and_gives_up_on_a_hung_one() {
        let rig = Rig::with_config();
        let started = std::time::Instant::now();
        rig.reclaimer.drain(Duration::from_secs(4)).await;
        assert!(started.elapsed() < Duration::from_secs(1));
        rig.reclaimer.in_flight.store(1, Ordering::SeqCst);
        let started = std::time::Instant::now();
        rig.reclaimer.drain(Duration::from_millis(50)).await;
        assert!(started.elapsed() >= Duration::from_millis(40));
    }
}
