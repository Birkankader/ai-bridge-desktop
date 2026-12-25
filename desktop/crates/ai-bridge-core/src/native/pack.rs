//! The default plugin pack: what the app's own plugins run, and whether each one can run here.
//!
//! The plugins themselves are compiled in (`bundled/plugins/`): their skills, hooks and server
//! definitions. The programs they start are files the installer puts next to the app
//! (`plugin-pack/`, made by `scripts/plugin-pack.sh` from a pinned lock), plus what the computer
//! must already have: Node.js for Context Mode and Playwright CLI, Edge for Playwright's browser.
//! Serena is a Python program: the pack's own `uv` installs it, at the pinned version, into the
//! app's data folder at the first start, with the Java and TypeScript language servers, so a chat
//! never waits for a download.
//!
//! [`readiness`] is what Settings shows and what decides whether a plugin's hooks and servers are
//! offered at all: a plugin whose program is missing starts nothing and says why. Nothing here
//! writes outside `~/.ai-bridge/plugin-data/` and the pack folder is only read.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Names the pack folder instead of the one next to the app (tests, development).
pub const PACK_ENV: &str = "AI_BRIDGE_PLUGIN_PACK";
const FOLDER: &str = "plugin-pack";
/// The app's own folder for what the pack's programs keep: `~/.ai-bridge/plugin-data/<plugin>/`.
pub const DATA_FOLDER: &str = "plugin-data";
/// How long a look at Node.js, a browser or a file is believed.
const RECHECK: Duration = Duration::from_secs(30);

/// What a plugin runs, from the `runtime` block of its `plugin.json`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Runtime {
    /// The plugin's folder inside the pack, which `${PLUGIN_ROOT}` names.
    pub root: Option<String>,
    /// Files that must be in `root`.
    pub files: Vec<String>,
    /// Programs that must be in the pack's `bin` (without `.exe`).
    pub bin: Vec<String>,
    /// The oldest Node.js it runs on.
    pub node: Option<String>,
    /// A browser it needs on this computer (`msedge`).
    pub browser: Option<String>,
    /// A Python program the pack's `uv` installs.
    pub python: Option<PythonProgram>,
    /// Variables its hooks and servers get, `${PLUGIN_DATA}` and `${PLUGIN_ROOT}` expanded.
    pub env: std::collections::BTreeMap<String, String>,
    /// Files of the plugin written into its data folder before its program first runs, by their
    /// path there (`home/serena_config.yml` from `seed/serena_config.yml`), `${PLUGIN_DATA}`
    /// expanded.
    pub seed: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PythonProgram {
    pub package: String,
    pub version: String,
    pub python: String,
    pub program: String,
    /// What the program runs once after its install (Serena's language servers), so a chat never
    /// waits for a download. A step that fails is a note, not a failed install.
    pub prepare: Vec<Vec<String>>,
}

/// Where a plugin stands on this computer, as Settings shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Readiness {
    /// Installed and usable; nothing of it is running.
    Ready,
    /// Running in at least one chat now.
    Active,
    /// Waits for the user to connect an account or an IDE.
    Waiting(String),
    /// Being installed (Serena at the first start).
    Preparing(String),
    /// Something it needs is not here.
    Missing(String),
    /// It cannot run on this operating system.
    Unsupported(String),
    /// It was started and failed; the reason is the last one seen.
    Failed(String),
}

impl Readiness {
    pub fn usable(&self) -> bool {
        matches!(
            self,
            Readiness::Ready | Readiness::Active | Readiness::Failed(_)
        )
    }
    pub fn to_json(&self) -> Value {
        let (state, detail) = match self {
            Readiness::Ready => ("ready", None),
            Readiness::Active => ("active", None),
            Readiness::Waiting(why) => ("waiting", Some(why)),
            Readiness::Preparing(why) => ("preparing", Some(why)),
            Readiness::Missing(why) => ("missing", Some(why)),
            Readiness::Unsupported(why) => ("unsupported", Some(why)),
            Readiness::Failed(why) => ("failed", Some(why)),
        };
        json!({"state": state, "detail": detail})
    }
}

/// The pack folder: [`PACK_ENV`], else `plugin-pack` next to the app (the installer's resources),
/// else, in a debug build outside the tests, the one `build.sh plugin-pack` fills in the checkout.
pub fn root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(PACK_ENV).filter(|value| !value.is_empty()) {
        let dir = PathBuf::from(dir);
        return dir.is_dir().then_some(dir);
    }
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?;
    // The app and its helper sit in the install folder; `aib` in its `bin`.
    for dir in [folder.join(FOLDER), folder.join("..").join(FOLDER)] {
        if dir.is_dir() {
            return Some(dir);
        }
    }
    // A development build of the app or its helper uses the checkout's; a test program never
    // does, so no test starts an install.
    #[cfg(debug_assertions)]
    {
        let stem = exe
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem.starts_with("ai-bridge-desktop") || stem.starts_with("ai-bridge-agent-tools") {
            let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/plugin-pack");
            if dev.is_dir() {
                return Some(dev);
            }
        }
    }
    None
}

/// Whether something answers on `127.0.0.1:port` (an IDE's MCP server), in at most 300 ms.
///
/// Every message of a chat asks this. Windows does not refuse a connection to a closed local port at
/// once, it tries for two seconds, so there the system's list of listening ports is read first and a
/// port nobody listens on costs nothing.
pub fn listening(port: u16) -> bool {
    #[cfg(windows)]
    if listed(port) == Some(false) {
        return false;
    }
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

/// Whether the system lists a program listening on this IPv4 port, on any address; `None` when it
/// gave no list.
#[cfg(windows)]
fn listed(port: u16) -> Option<bool> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_LH, TCP_TABLE_BASIC_LISTENER,
    };
    const AF_INET: u32 = 2;
    // The table is a count, then the rows. `u32` keeps the buffer aligned for both.
    let mut table = vec![0u32; 2048];
    // The list can grow between two calls, so the size it asked for is tried a few times.
    for _ in 0..4 {
        let mut bytes = u32::try_from(table.len() * 4).ok()?;
        // SAFETY: the buffer is `bytes` long, and the call writes no more than that and says in
        // `bytes` how much it needs.
        let status = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET,
                TCP_TABLE_BASIC_LISTENER,
                0,
            )
        };
        match status {
            0 => {
                let row = std::mem::size_of::<MIB_TCPROW_LH>() / 4;
                let count = table[0] as usize;
                // The third field, after the state and the address, in network byte order.
                return Some(
                    table[1..]
                        .chunks_exact(row)
                        .take(count)
                        .any(|row| u16::from_be(row[2] as u16) == port),
                );
            }
            // ERROR_INSUFFICIENT_BUFFER
            122 => table = vec![0; bytes as usize / 4 + 512],
            _ => return None,
        }
    }
    None
}

/// The pack's `bin`, which the built-in agent's commands have first on PATH.
pub fn bin_dir() -> Option<PathBuf> {
    root()
        .map(|root| root.join("bin"))
        .filter(|dir| dir.is_dir())
}

fn exe(name: &str) -> String {
    if cfg!(windows) && !name.contains('.') {
        // A shim for cmd and PowerShell, or a real program.
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// A program of the pack's `bin`: `name.exe`, else `name.cmd`, else `name` (Unix).
pub fn bin(name: &str) -> Option<PathBuf> {
    let dir = bin_dir()?;
    [exe(name), format!("{name}.cmd"), name.to_owned()]
        .into_iter()
        .map(|file| dir.join(file))
        .find(|path| path.is_file())
}

/// `~/.ai-bridge/plugin-data/<name>`, made when asked for.
pub fn data_dir(app_data: &Path, name: &str) -> PathBuf {
    let dir = app_data.join(DATA_FOLDER).join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// One Node.js found on this computer.
#[derive(Clone, Debug)]
pub struct Node {
    pub path: PathBuf,
    pub version: String,
}

fn version_parts(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split(['.', '-']);
    Some((
        parts.next()?.parse().ok()?,
        parts.next().unwrap_or("0").parse().ok()?,
        parts.next().unwrap_or("0").parse().ok()?,
    ))
}

/// `have` is at least `want` (both `x.y.z`, an optional `v` in front).
pub fn at_least(have: &str, want: &str) -> bool {
    match (version_parts(have), version_parts(want)) {
        (Some(have), Some(want)) => have >= want,
        _ => false,
    }
}

#[cfg(windows)]
fn quiet(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
fn quiet(_: &mut std::process::Command) {}

/// What `program args` prints, if it ends within a few seconds.
fn output_of(program: &Path, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    quiet(&mut command);
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Where Node.js may be besides PATH: an app started from the Start menu does not see a PATH
/// change made after the user signed in, and version managers keep it in their own folder.
fn node_candidates() -> Vec<PathBuf> {
    let env = crate::cli::Env::from_process();
    let mut found = vec![];
    if let Some(path) =
        crate::cli::locator::which("node", &env, crate::cli::env::Platform::current())
    {
        found.push(path);
    }
    if cfg!(windows) {
        for (variable, tail) in [
            ("ProgramFiles", "nodejs\\node.exe"),
            ("ProgramFiles(x86)", "nodejs\\node.exe"),
            ("LOCALAPPDATA", "Programs\\nodejs\\node.exe"),
            ("NVM_SYMLINK", "node.exe"),
            ("LOCALAPPDATA", "Volta\\bin\\node.exe"),
            ("APPDATA", "nvm\\nodejs\\node.exe"),
            ("LOCALAPPDATA", "fnm_multishells\\node.exe"),
        ] {
            if let Some(base) = std::env::var_os(variable) {
                found.push(PathBuf::from(base).join(tail));
            }
        }
    } else {
        for path in [
            "/usr/local/bin/node",
            "/usr/bin/node",
            "/opt/homebrew/bin/node",
        ] {
            found.push(PathBuf::from(path));
        }
    }
    found
}

/// What a look found and when, kept for [`RECHECK`].
type Found<T> = Mutex<Option<(Instant, T)>>;

fn node_cache() -> &'static Found<Option<Node>> {
    static CACHE: OnceLock<Found<Option<Node>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// The newest Node.js of [`node_candidates`] that answers `--version`, looked for at most every
/// half minute.
pub fn node() -> Option<Node> {
    if let Some((at, node)) = &*super::lock(node_cache()) {
        if at.elapsed() < RECHECK {
            return node.clone();
        }
    }
    let mut best: Option<Node> = None;
    for path in node_candidates() {
        if !path.is_file() || best.as_ref().is_some_and(|node| node.path == path) {
            continue;
        }
        let Some(version) = output_of(&path, &["--version"]) else {
            continue;
        };
        if version_parts(&version).is_none() {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|node| !at_least(&node.version, &version))
        {
            best = Some(Node { path, version });
        }
    }
    *super::lock(node_cache()) = Some((Instant::now(), best.clone()));
    best
}

/// Forget what was found, so the next look starts over (Settings' "Check again").
pub fn forget() {
    *super::lock(node_cache()) = None;
    *super::lock(browser_cache()) = None;
}

fn browser_cache() -> &'static Found<HashMap<String, bool>> {
    static CACHE: OnceLock<Found<HashMap<String, bool>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Whether the browser Playwright drives (`msedge`, `chrome`) is installed.
fn browser_installed(name: &str) -> bool {
    {
        let cache = super::lock(browser_cache());
        if let Some((at, known)) = &*cache {
            if at.elapsed() < RECHECK {
                if let Some(found) = known.get(name) {
                    return *found;
                }
            }
        }
    }
    let tails: &[&str] = match (name, cfg!(windows)) {
        ("msedge", true) => &["Microsoft\\Edge\\Application\\msedge.exe"],
        ("chrome", true) => &["Google\\Chrome\\Application\\chrome.exe"],
        ("msedge", false) => &["/usr/bin/microsoft-edge", "/opt/microsoft/msedge/msedge"],
        ("chrome", false) => &["/usr/bin/google-chrome", "/opt/google/chrome/chrome"],
        _ => &[],
    };
    let found = if cfg!(windows) {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(std::env::var_os)
            .any(|base| {
                tails
                    .iter()
                    .any(|tail| PathBuf::from(&base).join(tail).is_file())
            })
    } else {
        tails.iter().any(|path| Path::new(path).is_file())
    };
    let mut cache = super::lock(browser_cache());
    let (_, known) = cache.get_or_insert_with(|| (Instant::now(), HashMap::new()));
    known.insert(name.to_owned(), found);
    found
}

/// The last start failure of each app server, by server id, until one starts.
fn failures() -> &'static Mutex<HashMap<String, String>> {
    static FAILURES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    FAILURES.get_or_init(|| Mutex::new(HashMap::new()))
}
/// The app servers connected in a chat now, by server id, with how many chats hold one.
fn running() -> &'static Mutex<HashMap<String, usize>> {
    static RUNNING: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn record_failure(server: &str, error: &str) {
    if is_app_server(server) {
        super::lock(failures()).insert(server.to_owned(), error.to_owned());
    }
}
/// A server answered its discovery: whatever failed before is over.
pub fn record_ready(server: &str) {
    if is_app_server(server) {
        super::lock(failures()).remove(server);
    }
}

/// Held by a connection to an app server for as long as it exists, so Settings can say the
/// plugin is active while one of its processes runs.
pub struct Running(Option<String>);
impl Running {
    pub fn new(server: &str) -> Self {
        if !is_app_server(server) {
            return Self(None);
        }
        *super::lock(running()).entry(server.to_owned()).or_default() += 1;
        Self(Some(server.to_owned()))
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let Some(server) = self.0.take() else {
            return;
        };
        let mut running = super::lock(running());
        if let Some(count) = running.get_mut(&server) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                running.remove(&server);
            }
        }
    }
}

/// App servers have ids of their own, in a range no stored server is given (`uuid::Uuid::new_v4`
/// never writes this variant group), beside the computer use server's `…-8000-…`.
pub const APP_SERVER_PREFIX: &str = "00000000-0000-4000-8001-";
pub fn is_app_server(id: &str) -> bool {
    id.starts_with(APP_SERVER_PREFIX)
}
/// The one id of one server of one of the app's plugins: the same in every chat and release, so
/// "allow in every chat" holds for it as for a stored server.
pub fn app_server_id(plugin: &str, server: &str) -> String {
    let digest = super::mcp::digest(format!("{plugin}\0{server}").as_bytes());
    format!("{APP_SERVER_PREFIX}{}", &digest[..12])
}

/// Whether `runtime` can run here now, and if not, why, in words for the user.
pub fn readiness(app_data: &Path, plugin: &str, runtime: &Runtime) -> Readiness {
    let needs_pack = runtime.root.is_some() || !runtime.bin.is_empty();
    let pack = root();
    if needs_pack && pack.is_none() {
        return Readiness::Missing(
            "The plugin pack is not next to the app. Install AI Bridge again, or in a checkout run `bash ./scripts/build.sh plugin-pack`.".into(),
        );
    }
    if let (Some(pack), Some(folder)) = (&pack, &runtime.root) {
        let folder = pack.join(folder);
        if let Some(missing) = runtime
            .files
            .iter()
            .find(|file| !folder.join(file).is_file())
        {
            return Readiness::Missing(format!(
                "{missing} is missing from the plugin pack. Install AI Bridge again."
            ));
        }
    }
    if let Some(missing) = runtime.bin.iter().find(|name| bin(name).is_none()) {
        return Readiness::Missing(format!(
            "{missing} is missing from the plugin pack. Install AI Bridge again."
        ));
    }
    if let Some(want) = &runtime.node {
        match node() {
            None => {
                return Readiness::Missing(format!(
                    "Node.js {want} or newer is needed and none was found. Install it from nodejs.org, then press Check again."
                ))
            }
            Some(node) if !at_least(&node.version, want) => {
                return Readiness::Missing(format!(
                    "Node.js {want} or newer is needed; this computer has {} ({}).",
                    node.version,
                    node.path.display()
                ))
            }
            Some(_) => {}
        }
    }
    if let Some(browser) = &runtime.browser {
        if !browser_installed(browser) && !browser_installed("chrome") {
            return Readiness::Missing(format!(
                "Microsoft Edge or Google Chrome is needed for the test browser and neither was found ({browser})."
            ));
        }
    }
    if let Some(python) = &runtime.python {
        match provision_state(app_data, plugin, python) {
            Provision::Installed(_) => {}
            Provision::Running(step) => return Readiness::Preparing(step),
            Provision::Failed(error) => return Readiness::Missing(error),
            Provision::NotStarted => {
                return Readiness::Preparing("Waiting to be installed.".into())
            }
        }
    }
    Readiness::Ready
}

/// A usable plugin's state with what its servers did: running somewhere, or failed last time.
pub fn with_servers(readiness: Readiness, servers: &[String]) -> Readiness {
    if !matches!(readiness, Readiness::Ready) {
        return readiness;
    }
    if servers.iter().any(|id| {
        super::lock(running())
            .get(id)
            .is_some_and(|count| *count > 0)
    }) {
        return Readiness::Active;
    }
    if let Some(error) = servers
        .iter()
        .find_map(|id| super::lock(failures()).get(id).cloned())
    {
        return Readiness::Failed(error);
    }
    readiness
}

// ─── Python programs (Serena) ───────────────────────────────────────────────────────────────

enum Provision {
    NotStarted,
    Running(String),
    Installed(PathBuf),
    Failed(String),
}

fn provisions() -> &'static Mutex<HashMap<String, String>> {
    static RUNNING: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_path(app_data: &Path, plugin: &str) -> PathBuf {
    app_data
        .join(DATA_FOLDER)
        .join(plugin)
        .join("installed.json")
}

/// The installed program, when the record says this version is installed and it is there.
pub fn python_program(app_data: &Path, plugin: &str, python: &PythonProgram) -> Option<PathBuf> {
    match provision_state(app_data, plugin, python) {
        Provision::Installed(path) => Some(path),
        _ => None,
    }
}

fn provision_state(app_data: &Path, plugin: &str, python: &PythonProgram) -> Provision {
    if let Some(step) = super::lock(provisions()).get(plugin) {
        return Provision::Running(step.clone());
    }
    let record = std::fs::read(record_path(app_data, plugin))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let Some(record) = record else {
        return Provision::NotStarted;
    };
    if record["version"] != python.version {
        return Provision::NotStarted;
    }
    if let Some(error) = record["error"].as_str() {
        return Provision::Failed(error.to_owned());
    }
    match record["program"].as_str().map(PathBuf::from) {
        Some(program) if program.is_file() => Provision::Installed(program),
        _ => Provision::NotStarted,
    }
}

/// The environment the pack's `uv` installs and runs a plugin's program with: everything of it in
/// the plugin's data folder, never the user's own uv tools or Python.
pub fn uv_env(app_data: &Path, plugin: &str) -> Vec<(String, String)> {
    let base = data_dir(app_data, plugin);
    let path = |tail: &str| base.join(tail).display().to_string();
    vec![
        ("UV_TOOL_DIR".into(), path("tools")),
        ("UV_TOOL_BIN_DIR".into(), path("bin")),
        ("UV_PYTHON_INSTALL_DIR".into(), path("python")),
        ("UV_CACHE_DIR".into(), path("cache")),
        ("UV_PYTHON_PREFERENCE".into(), "only-managed".into()),
        ("SERENA_HOME".into(), path("home")),
    ]
}

/// Install `python` with the pack's `uv` on a thread of its own, unless this version is already
/// installed, is being installed, or failed before and `again` is not set (Settings' "Install
/// again"), then run each of `prepare` (Serena's language servers), and write down the outcome.
/// [`readiness`] shows the step while it runs.
pub fn start_provision(
    app_data: &Path,
    plugin: &str,
    python: &PythonProgram,
    seeds: Vec<(String, String)>,
    again: bool,
) {
    match provision_state(app_data, plugin, python) {
        Provision::Installed(_) | Provision::Running(_) => return,
        Provision::Failed(_) if !again => return,
        _ => {}
    }
    {
        let mut running = super::lock(provisions());
        if running.contains_key(plugin) {
            return;
        }
        running.insert(
            plugin.to_owned(),
            format!("Installing {} {}.", python.package, python.version),
        );
    }
    let (app_data, plugin, python) = (app_data.to_path_buf(), plugin.to_owned(), python.clone());
    let spawned = std::thread::Builder::new()
        .name(format!("install {plugin}"))
        .spawn({
            let plugin = plugin.clone();
            move || provision(app_data, plugin, python, seeds)
        });
    if spawned.is_err() {
        super::lock(provisions()).remove(&plugin);
    }
}

fn provision(
    app_data: PathBuf,
    plugin: String,
    python: PythonProgram,
    seeds: Vec<(String, String)>,
) {
    let outcome = install_python(&app_data, &plugin, &python, &seeds);
    let record = match &outcome {
        Ok(program) => {
            json!({"version": python.version, "program": program, "at": crate::time::iso_now()})
        }
        Err(error) => {
            json!({"version": python.version, "error": error, "at": crate::time::iso_now()})
        }
    };
    let path = record_path(&app_data, &plugin);
    if let Err(error) = std::fs::write(&path, record.to_string()) {
        tracing::warn!("could not write {}: {error}", path.display());
    }
    match outcome {
        Ok(_) => tracing::info!("plugin pack: {plugin} {} installed", python.version),
        Err(error) => tracing::warn!("plugin pack: {plugin} could not be installed: {error}"),
    }
    super::lock(provisions()).remove(&plugin);
}

fn run_logged(
    program: &Path,
    args: &[String],
    env: &[(String, String)],
    log: &Path,
) -> Result<(), String> {
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(log_file.try_clone().map_err(|e| e.to_string())?)
        .stderr(log_file);
    for (key, value) in env {
        command.env(key, value);
    }
    quiet(&mut command);
    let status = command
        .status()
        .map_err(|error| format!("{} could not start: {error}", program.display()))?;
    if status.success() {
        Ok(())
    } else {
        let tail = std::fs::read_to_string(log)
            .map(|text| {
                let lines = text.lines().rev().take(6).collect::<Vec<_>>();
                lines.into_iter().rev().collect::<Vec<_>>().join(" ")
            })
            .unwrap_or_default();
        Err(format!(
            "`{} {}` failed: {tail}",
            program
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            args.join(" ")
        ))
    }
}

fn install_python(
    app_data: &Path,
    plugin: &str,
    python: &PythonProgram,
    seeds: &[(String, String)],
) -> Result<PathBuf, String> {
    let uv = bin("uv").ok_or("uv is missing from the plugin pack. Install AI Bridge again.")?;
    let base = data_dir(app_data, plugin);
    let log = base.join("install.log");
    let env = uv_env(app_data, plugin);
    run_logged(
        &uv,
        &[
            "tool".into(),
            "install".into(),
            "--force".into(),
            "--python".into(),
            python.python.clone(),
            format!("{}=={}", python.package, python.version),
        ],
        &env,
        &log,
    )?;
    let program = base.join("bin").join(exe(&python.program));
    if !program.is_file() {
        return Err(format!(
            "uv installed {} but {} is not there.",
            python.package,
            program.display()
        ));
    }
    // Its settings first: the preparation below already reads them.
    write_seeds(app_data, plugin, seeds, true);
    // What fails here (a language server behind a proxy) is fetched again by the program itself
    // when it first needs it, so it is a note in the record, not a failed install.
    let prepare = &python.prepare;
    let mut notes = vec![];
    for (index, args) in prepare.iter().enumerate() {
        super::lock(provisions()).insert(
            plugin.to_owned(),
            format!(
                "Preparing ({}/{}): {}.",
                index + 1,
                prepare.len(),
                args.join(" ")
            ),
        );
        if let Err(error) = run_logged(&program, args, &env, &log) {
            notes.push(error);
        }
    }
    let notes_path = base.join("install-notes.json");
    if notes.is_empty() {
        let _ = std::fs::remove_file(&notes_path);
    } else {
        let _ = std::fs::write(&notes_path, json!(notes).to_string());
    }
    Ok(program)
}

/// Write a plugin's seed files into its data folder: all of them after an install, else only the
/// ones that are missing, so what the program itself added to one later is kept.
pub fn write_seeds(app_data: &Path, plugin: &str, seeds: &[(String, String)], replace: bool) {
    let base = data_dir(app_data, plugin);
    for (path, text) in seeds {
        if path
            .split(['/', '\\'])
            .any(|part| part == ".." || part.is_empty())
        {
            continue;
        }
        let target = base.join(path);
        if !replace && target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(error) = std::fs::write(&target, text) {
            tracing::warn!("could not write {}: {error}", target.display());
        }
    }
}

/// What the last install could not prepare, in words (Settings shows them under the plugin).
pub fn install_notes(app_data: &Path, plugin: &str) -> Vec<String> {
    std::fs::read(
        app_data
            .join(DATA_FOLDER)
            .join(plugin)
            .join("install-notes.json"),
    )
    .ok()
    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    .unwrap_or_default()
}

/// Remove what a plugin's install put in its data folder, so the next start installs it again.
/// Nothing outside `plugin-data/<plugin>` is touched.
pub fn forget_install(app_data: &Path, plugin: &str) {
    let base = app_data.join(DATA_FOLDER).join(plugin);
    let _ = std::fs::remove_file(base.join("installed.json"));
    let _ = std::fs::remove_file(base.join("install-notes.json"));
}

// ─── Keys ───────────────────────────────────────────────────────────────────────────────────

type Stores = HashMap<PathBuf, std::sync::Arc<dyn crate::credential_store::CredentialStore>>;
fn stores() -> &'static Mutex<Stores> {
    static STORES: OnceLock<Mutex<Stores>> = OnceLock::new();
    STORES.get_or_init(Mutex::default)
}

/// Where the keys of the app's plugins live for this data folder: the host's answer.
pub fn set_credential_store(
    app_data: &Path,
    store: std::sync::Arc<dyn crate::credential_store::CredentialStore>,
) {
    super::lock(stores()).insert(app_data.to_path_buf(), store);
}

fn credential_name(plugin: &str, id: &str) -> String {
    format!("ai-bridge/plugin/{plugin}/{id}")
}

/// A secret store that keeps secrets, or `None` on a host that has none (the file holds the key).
fn secret_store(
    app_data: &Path,
) -> Option<std::sync::Arc<dyn crate::credential_store::CredentialStore>> {
    super::lock(stores())
        .get(app_data)
        .filter(|store| {
            store.kind() == crate::credential_store::CredentialStoreKind::WindowsCredentialManager
        })
        .cloned()
}

fn key_file(app_data: &Path, plugin: &str, id: &str) -> PathBuf {
    app_data
        .join(DATA_FOLDER)
        .join(plugin)
        .join(format!("{id}.key"))
}

/// The key the user gave one of the app's plugins (Context7's), if any. It goes only to the
/// plugin's own server.
pub fn credential(app_data: &Path, plugin: &str, id: &str) -> Option<String> {
    let value = match secret_store(app_data) {
        Some(store) => store.get(&credential_name(plugin, id)).ok().flatten(),
        None => std::fs::read_to_string(key_file(app_data, plugin, id)).ok(),
    };
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Save or remove (`None`) the key of one of the app's plugins.
pub fn set_credential(
    app_data: &Path,
    plugin: &str,
    id: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = value {
        crate::credential_store::check_blob(value)?;
        if value.contains(['\r', '\n', '\0']) {
            return Err("A key is one line of text.".into());
        }
    }
    match secret_store(app_data) {
        Some(store) => match value {
            Some(value) => store.set(&credential_name(plugin, id), value),
            None => store.delete(&credential_name(plugin, id)),
        },
        None => {
            let path = key_file(app_data, plugin, id);
            match value {
                None => match std::fs::remove_file(&path) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        Err("Could not remove the key.".into())
                    }
                    _ => Ok(()),
                },
                Some(value) => {
                    use std::io::Write;
                    let _ = std::fs::create_dir_all(path.parent().unwrap_or(app_data));
                    let mut options = std::fs::OpenOptions::new();
                    options.create(true).write(true).truncate(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    options
                        .open(&path)
                        .and_then(|mut file| file.write_all(value.as_bytes()))
                        .map_err(|_| "Could not save the key.".to_owned())
                }
            }
        }
    }
}

// ─── Commands ───────────────────────────────────────────────────────────────────────────────

/// The Playwright CLI sessions the agent's commands used, so the app can close their browsers.
fn browser_sessions() -> &'static Mutex<std::collections::BTreeSet<String>> {
    static SESSIONS: OnceLock<Mutex<std::collections::BTreeSet<String>>> = OnceLock::new();
    SESSIONS.get_or_init(Mutex::default)
}

/// The Playwright CLI session of one chat: its own browser, never another chat's.
pub fn browser_session(chat: &str) -> String {
    let short: String = chat
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect();
    format!("aib-{short}")
}

/// What the app adds to the environment of the built-in agent's commands: the pack's programs
/// first on PATH (`ast-grep`, `playwright-cli`), the browser Playwright drives, and the chat's own
/// Playwright session. A value the user selected for one of these names is kept. `command` is the
/// command's text: one that runs `playwright-cli` has its session closed with the app.
pub fn with_pack(mut env: crate::cli::Env, chat: &str, command: &str) -> crate::cli::Env {
    let Some(bin) = bin_dir() else {
        return env;
    };
    let separator = if cfg!(windows) { ";" } else { ":" };
    let path = env.get("PATH").map(str::to_owned).unwrap_or_default();
    let bin = bin.display().to_string();
    if !path.split(separator).any(|part| part == bin) {
        env.set(
            "PATH",
            if path.is_empty() {
                bin
            } else {
                format!("{bin}{separator}{path}")
            },
        );
    }
    if !env.contains("PLAYWRIGHT_MCP_BROWSER") {
        let browser = if browser_installed("msedge") || !browser_installed("chrome") {
            "msedge"
        } else {
            "chrome"
        };
        env.set("PLAYWRIGHT_MCP_BROWSER", browser);
    }
    if !env.contains("PLAYWRIGHT_CLI_SESSION") && !chat.is_empty() {
        let session = browser_session(chat);
        if command.contains("playwright-cli") {
            super::lock(browser_sessions()).insert(session.clone());
        }
        env.set("PLAYWRIGHT_CLI_SESSION", session);
    }
    env
}

/// Close the browsers of the Playwright CLI sessions the agent used (all of them, or one chat's),
/// as the app quits or the chat goes. Each waits a few seconds at most; a browser the user
/// started in a session of their own is not one of them.
pub fn close_browsers(chat: Option<&str>) {
    let sessions = {
        let mut known = super::lock(browser_sessions());
        match chat {
            Some(chat) => {
                let session = browser_session(chat);
                known.take(&session).into_iter().collect::<Vec<_>>()
            }
            None => std::mem::take(&mut *known).into_iter().collect(),
        }
    };
    if sessions.is_empty() {
        return;
    }
    let (Some(node), Some(root)) = (node(), root()) else {
        return;
    };
    let script = root
        .join("node_modules/@playwright/cli/playwright-cli.js")
        .display()
        .to_string();
    for session in sessions {
        let session = format!("-s={session}");
        let _ = output_of(&node.path, &[script.as_str(), session.as_str(), "close"]);
    }
}

/// `${NAME}` of `vars` in `text`; anything else stays as it is.
pub fn expand(text: &str, vars: &[(&str, &str)]) -> String {
    let mut out = text.to_owned();
    for (name, value) in vars {
        out = out.replace(&format!("${{{name}}}"), value);
    }
    out
}

/// The first of `roots` that is a project of the kind `markers` names: one of the files is in it,
/// or in one of its folders one level down (a repository with `backend/pom.xml` and
/// `frontend/package.json`). Hidden folders, `node_modules` and `target` are not looked into.
/// With no markers the first root is the project.
pub fn project_root(roots: &[PathBuf], markers: &[String]) -> Option<PathBuf> {
    if markers.is_empty() {
        return roots.first().cloned();
    }
    let has = |dir: &Path| markers.iter().any(|name| dir.join(name).is_file());
    roots.iter().find_map(|root| {
        if has(root) {
            return Some(root.clone());
        }
        let entries = std::fs::read_dir(root).ok()?;
        entries
            .filter_map(Result::ok)
            .take(512)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                !name.starts_with('.') && name != "node_modules" && name != "target"
            })
            .any(|entry| has(&entry.path()))
            .then(|| root.clone())
    })
}

// ─── Ponytail ───────────────────────────────────────────────────────────────────────────────

/// The levels of `ponytailMode`; `off` leaves the rules out.
pub const PONYTAIL_LEVELS: [&str; 4] = ["off", "lite", "full", "ultra"];
pub const PONYTAIL_DEFAULT: &str = "full";
/// The global setting that holds the level.
pub const PONYTAIL_SETTING: &str = "ponytailMode";

/// The level the user chose in the global settings file, `full` when it names none it knows.
/// Never read from a project.
pub fn ponytail_level(data_dir: &Path) -> String {
    std::fs::read(data_dir.join("settings.js"))
        .ok()
        .and_then(|bytes| {
            crate::settings::app::parse_settings_source(&String::from_utf8_lossy(&bytes)).ok()
        })
        .and_then(|settings| {
            settings
                .get(PONYTAIL_SETTING)
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .filter(|level| PONYTAIL_LEVELS.contains(&level.as_str()))
        .unwrap_or_else(|| PONYTAIL_DEFAULT.to_owned())
}

/// The message of Ponytail's rules a chat's prompt prefix carries, or none while the plugin is off
/// or its level is `off`. The prefix is set once when a chat's context starts (and again after a
/// summary), so the rules are said once, not with every message as a prompt hook would.
pub fn ponytail_prompt(data_dir: &Path) -> Option<String> {
    if !super::plugins::Plugins::at(data_dir).app_plugin_on("ponytail") {
        return None;
    }
    let skill = super::plugins::app_file("ponytail", "skills/ponytail/SKILL.md")?;
    ponytail_instructions(skill, &ponytail_level(data_dir))
}

/// Ponytail's rules at `level`, as its own activation hook builds them (`ponytail-instructions.js`):
/// the skill without its frontmatter, the rows of the levels table and the worked examples of the
/// other levels left out. `None` for `off` or a level it does not have.
pub fn ponytail_instructions(skill: &str, level: &str) -> Option<String> {
    if !PONYTAIL_LEVELS.contains(&level) || level == "off" {
        return None;
    }
    let body = skill
        .strip_prefix("---")
        .and_then(|rest| rest.find("\n---").map(|end| &rest[end + 4..]))
        .unwrap_or(skill)
        .trim_start();
    let mode_of = |label: &str| {
        let label = label.trim().to_ascii_lowercase();
        ["lite", "full", "ultra"]
            .contains(&label.as_str())
            .then_some(label)
    };
    let kept = body
        .lines()
        .filter(|line| {
            if let Some(rest) = line.strip_prefix("| **") {
                if let Some(label) = rest.split("**").next() {
                    if let Some(mode) = mode_of(label) {
                        return mode == level;
                    }
                }
            }
            if let Some(rest) = line.strip_prefix("- ") {
                if let Some((label, value)) = rest.split_once(':') {
                    if value.trim_start().starts_with('"') {
                        if let Some(mode) = mode_of(label) {
                            return mode == level;
                        }
                    }
                }
            }
            true
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "PONYTAIL MODE ACTIVE — level: {level}. These rules come from the Ponytail plugin the user keeps on; the user's and the project's instructions above win where they differ. The user can switch the level for this chat with /ponytail lite|full|ultra, or stop with \"stop ponytail\".\n\n{kept}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(at_least("v24.21.0", "24.15.0"));
        assert!(at_least("24.15.0", "24.15.0"));
        assert!(!at_least("v22.12.0", "24.15.0"));
        assert!(at_least("v100.0.0", "24.15.0"));
        assert!(!at_least("garbage", "1.0.0"));
    }

    #[test]
    fn a_port_nobody_listens_on_is_known_without_waiting_for_windows_to_refuse_it() {
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        assert!(listening(port));
        drop(server);
        assert!(!listening(port));
        #[cfg(windows)]
        assert_eq!(listed(port), Some(false));
    }

    #[test]
    fn ponytail_keeps_one_level() {
        let skill = "---\nname: ponytail\n---\n\n# Ponytail\n\nRule one.\n- Full: a rule that only starts with a level word.\n\n| Level | Behavior |\n| **lite** | L |\n| **full** | F |\n| **ultra** | U |\n- lite: \"small\"\n- ultra: \"big\"\n";
        let full = ponytail_instructions(skill, "full").unwrap();
        assert!(full.starts_with("PONYTAIL MODE ACTIVE — level: full."));
        assert!(full.contains("Rule one."));
        assert!(
            full.contains("- Full: a rule"),
            "a rule bullet is not an example"
        );
        assert!(full.contains("| **full** | F |"));
        assert!(!full.contains("| **lite** |"));
        assert!(!full.contains("\"small\""));
        assert!(
            !full.contains("name: ponytail"),
            "the frontmatter is left out"
        );
        assert!(ponytail_instructions(skill, "off").is_none());
        assert!(ponytail_instructions(skill, "loud").is_none());
        let ultra = ponytail_instructions(skill, "ultra").unwrap();
        assert!(ultra.contains("\"big\"") && !ultra.contains("| **full** |"));
    }

    #[test]
    fn ponytail_is_in_the_prompt_at_the_chosen_level_until_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let prompt = ponytail_prompt(dir.path()).expect("on by default");
        assert!(prompt.starts_with("PONYTAIL MODE ACTIVE — level: full."));
        std::fs::write(
            dir.path().join("settings.js"),
            "export default { ponytailMode: \"ultra\" };",
        )
        .unwrap();
        assert!(ponytail_prompt(dir.path())
            .unwrap()
            .starts_with("PONYTAIL MODE ACTIVE — level: ultra."));
        std::fs::write(
            dir.path().join("settings.js"),
            "export default { ponytailMode: \"loud\" };",
        )
        .unwrap();
        assert_eq!(ponytail_level(dir.path()), "full");
        std::fs::write(
            dir.path().join("settings.js"),
            "export default { ponytailMode: \"off\" };",
        )
        .unwrap();
        assert!(ponytail_prompt(dir.path()).is_none());
    }

    #[test]
    fn readiness_says_what_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        // No pack folder can be found from a test unless PACK_ENV names one.
        let runtime = Runtime {
            bin: vec!["nothing-of-the-kind".into()],
            ..Runtime::default()
        };
        let state = readiness(dir.path(), "x", &runtime);
        assert!(matches!(state, Readiness::Missing(_)), "{state:?}");
        assert!(readiness(dir.path(), "x", &Runtime::default()).usable());
        let python = PythonProgram {
            package: "p".into(),
            version: "1".into(),
            python: "3.12".into(),
            program: "p".into(),
            prepare: vec![],
        };
        let runtime = Runtime {
            python: Some(python.clone()),
            ..Runtime::default()
        };
        assert!(matches!(
            readiness(dir.path(), "py", &runtime),
            Readiness::Preparing(_)
        ));
        std::fs::create_dir_all(dir.path().join(DATA_FOLDER).join("py")).unwrap();
        std::fs::write(
            record_path(dir.path(), "py"),
            json!({"version": "1", "error": "no network"}).to_string(),
        )
        .unwrap();
        assert_eq!(
            readiness(dir.path(), "py", &runtime),
            Readiness::Missing("no network".into())
        );
        let program = dir.path().join("p.exe");
        std::fs::write(&program, b"").unwrap();
        std::fs::write(
            record_path(dir.path(), "py"),
            json!({"version": "1", "program": program}).to_string(),
        )
        .unwrap();
        assert_eq!(readiness(dir.path(), "py", &runtime), Readiness::Ready);
        assert_eq!(python_program(dir.path(), "py", &python), Some(program));
        // Another version recorded is not this one.
        std::fs::write(
            record_path(dir.path(), "py"),
            json!({"version": "0", "program": dir.path().join("p.exe")}).to_string(),
        )
        .unwrap();
        assert!(matches!(
            readiness(dir.path(), "py", &runtime),
            Readiness::Preparing(_)
        ));
    }

    #[test]
    fn a_project_is_found_by_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("notes");
        let java = dir.path().join("svc");
        let mono = dir.path().join("mono");
        for folder in [
            &plain,
            &java,
            &mono.join("web"),
            &dir.path().join("deps/node_modules/x"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(java.join("pom.xml"), "").unwrap();
        std::fs::write(mono.join("web/package.json"), "").unwrap();
        std::fs::write(dir.path().join("deps/node_modules/x/package.json"), "").unwrap();
        std::fs::write(plain.join("README.md"), "").unwrap();
        let markers = vec!["pom.xml".to_owned(), "package.json".to_owned()];
        assert_eq!(project_root(&[plain.clone()], &markers), None);
        assert_eq!(
            project_root(&[plain.clone(), java.clone()], &markers),
            Some(java)
        );
        assert_eq!(project_root(&[mono.clone()], &markers), Some(mono));
        assert_eq!(
            project_root(&[dir.path().join("deps")], &markers),
            None,
            "node_modules is not a project"
        );
        assert_eq!(project_root(&[plain.clone()], &[]), Some(plain));
        assert_eq!(
            expand("${PLUGIN_DATA}/x ${OTHER}", &[("PLUGIN_DATA", "/d")]),
            "/d/x ${OTHER}"
        );
    }

    #[test]
    fn server_states_follow_their_servers() {
        let id = app_server_id("t", "s");
        assert!(is_app_server(&id) && !is_app_server("3f2a"));
        record_failure(&id, "boom");
        assert_eq!(
            with_servers(Readiness::Ready, &[id.clone()]),
            Readiness::Failed("boom".into())
        );
        record_ready(&id);
        let running = Running::new(&id);
        assert_eq!(
            with_servers(Readiness::Ready, &[id.clone()]),
            Readiness::Active
        );
        drop(running);
        assert_eq!(
            with_servers(Readiness::Ready, &[id.clone()]),
            Readiness::Ready
        );
        let missing = Readiness::Missing("x".into());
        assert_eq!(with_servers(missing.clone(), &[id]), missing);
    }
}
