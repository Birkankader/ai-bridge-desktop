//! On-disk registry of live chat CLI processes, and the startup orphan sweep.
//!
//! Ports `backend/src/core/cli-registry.ts` and its tests (the platform tests that need real
//! processes are `tests/cli_registry.rs`, with the fake CLI as the process).
//!
//! The process-group / job-object hard binding covers every death of the app that still runs
//! code, but a hard kill of the app bypasses all of it: the CLI survives as an orphan, invisible
//! to any later run. This registry closes that loop: every chat CLI spawn writes a small entry
//! file, every clean CLI exit removes it, and a fresh app can then (a) sweep orphans at startup
//! and (b) refuse or kill a conflicting live writer before `--resume` (two CLIs appending to one
//! session JSONL branch its history and produce false task verdicts).
//!
//! Layout: one JSON file per CLI pid under `~/.ai-bridge/cli-registry/`, the same file names and
//! the same content as before (`{pid, sessionId, workingDir, startedAt, owner:{pid, argv1}}`,
//! pretty-printed with a final newline), so entries a previous build left behind are still read.
//! Per-entry files avoid read-modify-write races between concurrently running apps. Keys this
//! build does not know are kept when an entry is rewritten.
//!
//! PID reuse safety: a pid alone is not an identity. Before acting on an entry the live process's
//! argv is read (`ps -o args=` on POSIX, the command lines of a native process scan on Windows)
//! and must still contain the entry's session id (the chat spawn always passes `--session-id <id>`
//! or `--resume <id>`). If the argv is unreadable the identity stays unknown and nothing is
//! killed automatically: the conservative fallback, never a reused pid's casualty.
//!
//! `owner` is the app that spawned the CLI. Its `argv1` was the backend script's path; for the
//! desktop app it is the path of its executable. An entry written by the Node backend is read the
//! same way: the owner is "alive" while a process with that pid exists whose command line still
//! contains the basename of `argv1`.

use super::process_tree::pid_alive;
use crate::time::iso_now;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(windows)]
use super::windows_processes::{
    read_process_snapshot, session_process_ids, terminate_tree, ProcessSnapshot,
};

/// Where the registry lives: `<data dir>/cli-registry`.
pub fn registry_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cli-registry")
}

/// A session id identifies a CLI by appearing in its command line, which is safe only for a
/// non-empty, simple token: an empty id is part of every command line and would turn the orphan
/// kill into a machine-wide kill. Claude session ids are simple tokens (uuid-like), so they are
/// restricted to `[A-Za-z0-9._-]`; a malformed id means "match nothing".
pub fn is_valid_session_id(session_id: &str) -> bool {
    super::windows_processes::is_valid_session_id(session_id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub pid: u32,
    pub argv1: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegistryEntry {
    pub pid: u32,
    pub session_id: String,
    pub working_dir: String,
    pub started_at: String,
    /// The app that spawned the CLI; `argv1` lets liveness checks survive pid reuse.
    pub owner: Owner,
    /// Ids of the MCP docker containers this CLI started, recorded shortly after the spawn, so a
    /// container survives the same hole this registry exists for: the reclaim normally runs when
    /// the CLI exits, but a killed app never gets to run it (#363). Written here rather than
    /// derived at sweep time because by then there is no way to tell which containers were this
    /// CLI's.
    pub mcp_containers: Option<Vec<String>>,
    /// Keys of the file this build does not know, kept as they were.
    extra: Map<String, Value>,
}

impl RegistryEntry {
    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("pid".into(), json!(self.pid));
        map.insert("sessionId".into(), json!(self.session_id));
        map.insert("workingDir".into(), json!(self.working_dir));
        map.insert("startedAt".into(), json!(self.started_at));
        map.insert(
            "owner".into(),
            json!({ "pid": self.owner.pid, "argv1": self.owner.argv1 }),
        );
        if let Some(containers) = &self.mcp_containers {
            map.insert("mcpContainers".into(), json!(containers));
        }
        for (key, value) in &self.extra {
            map.entry(key.clone()).or_insert_with(|| value.clone());
        }
        Value::Object(map)
    }

    /// `Number.isInteger(pid) && pid > 1 && typeof sessionId === 'string' && owner`
    fn from_value(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let pid = map.get("pid")?.as_u64().filter(|pid| *pid > 1)?;
        let session_id = map.get("sessionId")?.as_str()?.to_owned();
        let owner = map.get("owner")?.as_object()?;
        let text = |key: &str| {
            map.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let known = [
            "pid",
            "sessionId",
            "workingDir",
            "startedAt",
            "owner",
            "mcpContainers",
        ];
        Some(Self {
            pid: u32::try_from(pid).ok()?,
            session_id,
            working_dir: text("workingDir"),
            started_at: text("startedAt"),
            owner: Owner {
                pid: owner
                    .get("pid")
                    .and_then(Value::as_u64)
                    .and_then(|p| u32::try_from(p).ok())
                    .unwrap_or(0),
                argv1: owner
                    .get("argv1")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
            mcp_containers: map.get("mcpContainers").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            }),
            extra: map
                .iter()
                .filter(|(key, _)| !known.contains(&key.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }
}

/// A live CLI already attached to a session.
#[derive(Debug, Clone, PartialEq)]
pub struct CliConflict {
    pub entry: RegistryEntry,
    /// The app that spawned it still runs (and is not this process): leave it alone.
    pub owner_alive: bool,
}

/// What the startup sweep did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SweepResult {
    pub killed: usize,
    pub skipped: usize,
    /// MCP containers belonging to CLIs that are gone by the end of the sweep. Returned rather
    /// than removed here so this module stays free of any docker knowledge; the caller hands them
    /// to the reclaimer. Entries owned by a LIVE app are skipped, exactly as their processes are,
    /// so a container another app's session is still using is never listed.
    pub mcp_containers: Vec<String>,
}

pub struct CliRegistry {
    dir: PathBuf,
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|i| seen.insert(i.clone()))
        .collect()
}

fn base_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl CliRegistry {
    /// The registry in `dir` (`<data dir>/cli-registry`, see [`registry_dir`]).
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn entry_path(&self, pid: u32) -> PathBuf {
        self.dir.join(format!("{pid}.json"))
    }

    fn own_owner() -> Owner {
        Owner {
            pid: std::process::id(),
            argv1: std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    /// Record a live CLI. Best effort: a failed write must never block the chat itself.
    pub fn register(&self, pid: u32, session_id: &str, working_dir: &str) {
        if pid == 0 {
            return;
        }
        let entry = RegistryEntry {
            pid,
            session_id: session_id.to_owned(),
            working_dir: working_dir.to_owned(),
            started_at: iso_now(),
            owner: Self::own_owner(),
            mcp_containers: None,
            extra: Map::new(),
        };
        if let Err(error) = self.write_entry(&entry) {
            tracing::error!(%error, "CLI registry write failed");
        }
    }

    fn write_entry(&self, entry: &RegistryEntry) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let mut text =
            serde_json::to_string_pretty(&entry.to_value()).map_err(std::io::Error::other)?;
        text.push('\n');
        std::fs::write(self.entry_path(entry.pid), text)
    }

    /// Attach the ids of the MCP containers a registered CLI started.
    ///
    /// A no-op when the pid has no entry, which is how short-lived CLIs (`--version`,
    /// `auth status`, the `mcp` commands) opt out: they are not registered, and they finish long
    /// before the app could be killed mid-flight. Merges rather than replaces, so a second
    /// observation can add a server that was slower to start without dropping the first.
    pub fn record_containers(&self, pid: u32, ids: &[String]) {
        if pid == 0 || ids.is_empty() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(self.entry_path(pid)) else {
            return;
        };
        let Some(mut entry) = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| RegistryEntry::from_value(&v))
        else {
            return;
        };
        let existing = entry.mcp_containers.clone().unwrap_or_default();
        let merged = unique(
            existing
                .iter()
                .cloned()
                .chain(ids.iter().cloned())
                .collect(),
        );
        if merged.len() == existing.len() {
            return;
        }
        entry.mcp_containers = Some(merged);
        let _ = self.write_entry(&entry);
    }

    /// Forget a CLI (it exited cleanly, or it is known dead).
    pub fn unregister(&self, pid: u32) {
        if pid == 0 {
            return;
        }
        if let Err(error) = std::fs::remove_file(self.entry_path(pid)) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::error!(%error, "CLI registry remove failed");
            }
        }
    }

    /// The valid entries. A corrupt or invalid file is dropped on the way.
    pub fn read_entries(&self) -> Vec<RegistryEntry> {
        let Ok(files) = std::fs::read_dir(&self.dir) else {
            return Vec::new(); // no registry dir yet: a clean world
        };
        let mut names: Vec<PathBuf> = files
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        names.sort();
        let mut entries = Vec::new();
        for path in names {
            let parsed = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|value| RegistryEntry::from_value(&value));
            match parsed {
                Some(entry) => entries.push(entry),
                None => {
                    let _ = std::fs::remove_file(&path); // corrupt entry: drop it
                }
            }
        }
        entries
    }

    /// A live, identity-checked CLI already attached to `session_id`, if any. Cleans up dead
    /// entries it meets on the way.
    ///
    /// Windows keys on the session id across ALL live processes, not the stored pid: with a
    /// launcher in between, the real `claude` can outlive the pid that was registered. Every
    /// process of the chat carries the id in `--session-id`/`--resume`, so matching on it finds
    /// the survivor. One process scan answers that and the owner check for every entry. A failed
    /// scan finds no carrier, so the entries are collected as dead, as a failed argv read is on
    /// POSIX.
    pub async fn find_live_cli_for_session(&self, session_id: &str) -> Option<CliConflict> {
        let entries: Vec<RegistryEntry> = self
            .read_entries()
            .into_iter()
            .filter(|e| e.session_id == session_id)
            .collect();
        if entries.is_empty() {
            return None;
        }
        self.find_live(entries).await
    }

    #[cfg(windows)]
    async fn find_live(&self, entries: Vec<RegistryEntry>) -> Option<CliConflict> {
        let snapshot = read_process_snapshot().await.unwrap_or_default();
        let own = std::process::id();
        for entry in entries {
            if session_process_ids(&snapshot, &entry.session_id, own).is_empty() {
                self.unregister(entry.pid);
                continue;
            }
            let owner_alive = windows_owner_alive(&entry, &snapshot);
            return Some(CliConflict { entry, owner_alive });
        }
        None
    }

    #[cfg(not(windows))]
    async fn find_live(&self, entries: Vec<RegistryEntry>) -> Option<CliConflict> {
        for entry in entries {
            if cli_state(&entry).await == CliState::Dead {
                self.unregister(entry.pid);
                continue;
            }
            let owner_alive = owner_alive(&entry).await;
            return Some(CliConflict { entry, owner_alive });
        }
        None
    }

    /// End an orphan's tree and forget it. POSIX: `SIGTERM` to its process group, `SIGKILL` after
    /// `grace`. Windows has no soft ladder: the tree is ended once its identity is re-verified.
    /// Fails (so the caller refuses a second writer) when the termination cannot be verified.
    pub async fn kill_registered_cli(
        &self,
        entry: &RegistryEntry,
        grace: Duration,
    ) -> Result<(), String> {
        self.kill_registered(entry, grace).await
    }

    #[cfg(windows)]
    async fn kill_registered(&self, entry: &RegistryEntry, _grace: Duration) -> Result<(), String> {
        if self.kill_windows_entry(entry).await {
            Ok(())
        } else {
            Err("Could not verify termination of the previous Claude process; refusing a second writer."
                .to_owned())
        }
    }

    #[cfg(not(windows))]
    async fn kill_registered(&self, entry: &RegistryEntry, grace: Duration) -> Result<(), String> {
        super::posix::terminate_group(entry.pid);
        let deadline = tokio::time::Instant::now() + grace;
        while tokio::time::Instant::now() < deadline && cli_state(entry).await == CliState::Live {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if cli_state(entry).await == CliState::Live {
            tracing::error!(
                pid = entry.pid,
                "Orphaned CLI ignored SIGTERM, escalating to SIGKILL"
            );
            super::posix::kill_group(entry.pid);
        }
        self.unregister(entry.pid);
        Ok(())
    }

    #[cfg(windows)]
    async fn kill_windows_entry(&self, entry: &RegistryEntry) -> bool {
        // Refresh identity immediately before termination. A snapshot used to classify earlier
        // entries is not sufficient evidence to kill a potentially reused PID.
        let Some(fresh) = read_process_snapshot().await else {
            return false;
        };
        let own = std::process::id();
        if windows_owner_alive(entry, &fresh) {
            return false;
        }
        let pids = session_process_ids(&fresh, &entry.session_id, own);
        if pids.is_empty()
            && pid_alive(entry.pid)
            && fresh.get(&entry.pid).cloned().flatten().is_none()
        {
            return false;
        }
        for (index, pid) in pids.iter().enumerate() {
            if index > 0 {
                // Ending the tree can already have ended the later processes in this list; during
                // its completion their PIDs may be reused by unrelated apps. Recheck each
                // remaining identity before acting on that numeric PID.
                let Some(latest) = read_process_snapshot().await else {
                    return false;
                };
                if windows_owner_alive(entry, &latest) {
                    return false;
                }
                if !session_process_ids(&latest, &entry.session_id, own).contains(pid) {
                    if pid_alive(*pid) && latest.get(pid).cloned().flatten().is_none() {
                        return false;
                    }
                    continue;
                }
            }
            let target = *pid;
            let ended = tokio::task::spawn_blocking(move || terminate_tree(target))
                .await
                .unwrap_or(false);
            if !ended {
                return false;
            }
        }
        self.unregister(entry.pid);
        true
    }

    /// Startup orphan sweep: kill every registered CLI whose owning app is gone. Entries owned by
    /// other LIVE apps are left alone (several instances are legitimate); dead or reused entries
    /// are garbage-collected.
    pub async fn sweep_orphans(&self) -> SweepResult {
        let entries = self.read_entries();
        if entries.is_empty() {
            return SweepResult::default();
        }
        self.sweep(entries).await
    }

    #[cfg(windows)]
    async fn sweep(&self, entries: Vec<RegistryEntry>) -> SweepResult {
        let mut result = SweepResult::default();
        let mut containers = Vec::new();
        // Unknown identity must not erase records or trigger orphan cleanup.
        let Some(snapshot) = read_process_snapshot().await else {
            return SweepResult {
                killed: 0,
                skipped: entries.len(),
                mcp_containers: Vec::new(),
            };
        };
        let own = std::process::id();
        for entry in entries {
            let pids = session_process_ids(&snapshot, &entry.session_id, own);
            if pids.is_empty() {
                if pid_alive(entry.pid) && snapshot.get(&entry.pid).cloned().flatten().is_none() {
                    result.skipped += 1;
                    continue;
                }
                containers.extend(entry.mcp_containers.clone().unwrap_or_default());
                self.unregister(entry.pid);
            } else if windows_owner_alive(&entry, &snapshot) {
                result.skipped += 1;
            } else if self.kill_windows_entry(&entry).await {
                containers.extend(entry.mcp_containers.clone().unwrap_or_default());
                result.killed += 1;
            } else {
                result.skipped += 1;
            }
        }
        result.mcp_containers = unique(containers);
        result
    }

    #[cfg(not(windows))]
    async fn sweep(&self, entries: Vec<RegistryEntry>) -> SweepResult {
        let mut result = SweepResult::default();
        let mut containers = Vec::new();
        for entry in entries {
            if cli_state(&entry).await == CliState::Dead {
                // The CLI is gone, so whatever it started is unreachable: collect it even though
                // nothing needs killing.
                containers.extend(entry.mcp_containers.clone().unwrap_or_default());
                self.unregister(entry.pid);
                continue;
            }
            if owner_alive(&entry).await {
                result.skipped += 1;
                continue;
            }
            containers.extend(entry.mcp_containers.clone().unwrap_or_default());
            tracing::error!(
                pid = entry.pid,
                session = %entry.session_id,
                owner = entry.owner.pid,
                "Orphan sweep: killing orphaned CLI (dead owner)"
            );
            let _ = self.kill_registered(&entry, Duration::from_secs(3)).await;
            result.killed += 1;
        }
        if result.killed > 0 || result.skipped > 0 {
            tracing::error!(
                killed = result.killed,
                skipped = result.skipped,
                "Orphan sweep done"
            );
        }
        result.mcp_containers = unique(containers);
        result
    }
}

/// Whether the app that spawned this CLI still runs. Conservative on ambiguity: an owner that is
/// alive but whose command line cannot be read is assumed alive, because a CLI that might belong
/// to a living app is never killed.
#[cfg(windows)]
fn windows_owner_alive(entry: &RegistryEntry, snapshot: &ProcessSnapshot) -> bool {
    if entry.owner.pid == std::process::id() || !pid_alive(entry.owner.pid) {
        return false; // our own stale record, or gone
    }
    let args = snapshot.get(&entry.owner.pid).cloned().flatten();
    let Some(args) = args.filter(|a| !a.is_empty()) else {
        return true;
    };
    let hint = base_name(&entry.owner.argv1);
    hint.is_empty() || args.contains(&hint)
}

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliState {
    /// The stored pid still carries the session id.
    Live,
    /// The pid is gone, or was reused by an unrelated process.
    Dead,
}

/// POSIX identity-checked liveness of an entry's CLI. POSIX spawns the CLI directly (no shell) in
/// its own group, so the stored pid IS the CLI: argv identity on that pid is exact. A transient
/// argv-read failure resolves to `Dead` (collect the record) rather than risk killing a reused
/// pid.
#[cfg(not(windows))]
async fn cli_state(entry: &RegistryEntry) -> CliState {
    // A malformed session id can never identify a live CLI: an empty id makes
    // `args.contains("")` always true, mis-declaring an unrelated pid live.
    if !is_valid_session_id(&entry.session_id) || !pid_alive(entry.pid) {
        return CliState::Dead;
    }
    let pid = entry.pid;
    let args = tokio::task::spawn_blocking(move || super::posix::process_args(pid))
        .await
        .ok()
        .flatten();
    match args {
        Some(args) if args.contains(&entry.session_id) => CliState::Live,
        _ => CliState::Dead,
    }
}

#[cfg(not(windows))]
async fn owner_alive(entry: &RegistryEntry) -> bool {
    if entry.owner.pid == std::process::id() || !pid_alive(entry.owner.pid) {
        return false;
    }
    let pid = entry.owner.pid;
    let args = tokio::task::spawn_blocking(move || super::posix::process_args(pid))
        .await
        .ok()
        .flatten();
    let Some(args) = args else {
        return true;
    };
    let hint = base_name(&entry.owner.argv1);
    hint.is_empty() || args.contains(&hint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn registry() -> (tempfile::TempDir, CliRegistry) {
        let home = tempfile::tempdir().unwrap();
        let registry = CliRegistry::new(registry_dir(&home.path().join(".ai-bridge")));
        (home, registry)
    }

    fn read(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    // ── isValidSessionId ───────────────────────────────────────────────────────────────────
    // The orphan kill finds a CLI by the session id in its command line. An empty id is part of
    // every command line and turns the orphan kill into a machine-wide kill. The guard rejects
    // anything outside a simple token so a malformed id matches nothing.

    #[test]
    fn rejects_an_empty_string_which_would_match_every_process() {
        assert!(!is_valid_session_id(""));
    }

    #[test]
    fn rejects_whitespace_only_ids() {
        assert!(!is_valid_session_id("   "));
    }

    #[test]
    fn rejects_ids_carrying_a_quote_and_whitespace() {
        assert!(!is_valid_session_id("abc'; Stop-Process"));
    }

    #[test]
    fn rejects_a_bare_wildcard_and_wildcard_bearing_ids() {
        assert!(!is_valid_session_id("*"));
        assert!(!is_valid_session_id("abc*"));
    }

    #[test]
    fn rejects_an_id_with_a_wildcard_character_class_bracket() {
        assert!(!is_valid_session_id("a[bc"));
    }

    #[test]
    fn accepts_the_sess_fixture_form_used_across_the_suite() {
        assert!(is_valid_session_id("sess-lifecycle"));
    }

    #[test]
    fn accepts_a_real_uuid_session_id() {
        assert!(is_valid_session_id("9f8b1c2d-4e5a-6789-abcd-0123456789ef"));
    }

    // ── the files ──────────────────────────────────────────────────────────────────────────

    #[test]
    fn register_writes_an_entry_file_unregister_removes_it() {
        let (_home, registry) = registry();
        registry.register(4242, "sess-lifecycle", "/tmp/proj");
        let path = registry.dir().join("4242.json");
        assert!(path.exists());
        let entry = read(&path);
        assert_eq!(entry["pid"], 4242);
        assert_eq!(entry["sessionId"], "sess-lifecycle");
        assert_eq!(entry["workingDir"], "/tmp/proj");
        assert_eq!(entry["owner"]["pid"], std::process::id());
        assert!(entry["owner"]["argv1"]
            .as_str()
            .is_some_and(|a| !a.is_empty()));
        assert!(entry["startedAt"]
            .as_str()
            .is_some_and(|d| d.ends_with('Z')));
        registry.unregister(4242);
        assert!(!path.exists());
        // Removing what is not there is fine.
        registry.unregister(4242);
    }

    #[test]
    fn the_file_is_pretty_printed_with_a_final_newline_in_the_documented_key_order() {
        let (_home, registry) = registry();
        registry.register(77, "sess-format", "C:/p");
        let text = fs::read_to_string(registry.dir().join("77.json")).unwrap();
        assert!(text.ends_with("}\n"));
        let keys: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with("  \""))
            .map(|l| l.trim().split('"').nth(1).unwrap())
            .collect();
        assert_eq!(
            keys,
            ["pid", "sessionId", "workingDir", "startedAt", "owner"]
        );
    }

    #[test]
    fn registering_pid_zero_writes_nothing() {
        let (_home, registry) = registry();
        registry.register(0, "sess-zero", "/p");
        assert!(!registry.dir().exists());
    }

    #[test]
    fn records_containers_onto_an_entry_merging_repeat_observations() {
        let (_home, registry) = registry();
        registry.register(500, "sess-containers", "/tmp/proj");
        registry.record_containers(500, &["aaa".into()]);
        registry.record_containers(500, &["aaa".into(), "bbb".into()]);
        // Merged, not replaced: a server that was slower to start must not drop the one seen first.
        assert_eq!(
            read(&registry.dir().join("500.json"))["mcpContainers"],
            json!(["aaa", "bbb"])
        );
    }

    #[test]
    fn ignores_container_ids_for_a_pid_that_was_never_registered() {
        // Short-lived CLIs have no entry, and that is how they opt out of crash recovery rather
        // than by a flag at every call site.
        let (_home, registry) = registry();
        registry.record_containers(999_999, &["aaa".into()]);
        assert!(!registry.dir().join("999999.json").exists());
    }

    #[test]
    fn keeps_the_keys_it_does_not_know_when_it_rewrites_an_entry() {
        let (_home, registry) = registry();
        fs::create_dir_all(registry.dir()).unwrap();
        fs::write(
            registry.dir().join("600.json"),
            json!({
                "pid": 600, "sessionId": "s", "workingDir": "/p", "startedAt": "x",
                "owner": { "pid": 1, "argv1": "a" }, "futureKey": { "n": 1 }
            })
            .to_string(),
        )
        .unwrap();
        registry.record_containers(600, &["c1".into()]);
        let written = read(&registry.dir().join("600.json"));
        assert_eq!(written["futureKey"], json!({ "n": 1 }));
        assert_eq!(written["mcpContainers"], json!(["c1"]));
    }

    #[test]
    fn drops_corrupt_and_invalid_entries_and_keeps_valid_ones() {
        let (_home, registry) = registry();
        registry.register(800, "sess-valid", "/p");
        for (name, content) in [
            ("bad-json.json", "{ nope".to_owned()),
            // pid <= 1 must never reach a kill.
            (
                "0.json",
                json!({ "pid": 0, "sessionId": "s", "owner": { "pid": 9, "argv1": "x" } })
                    .to_string(),
            ),
            (
                "1.json",
                json!({ "pid": 1, "sessionId": "s", "owner": { "pid": 9, "argv1": "x" } })
                    .to_string(),
            ),
            (
                "no-session.json",
                json!({ "pid": 5, "owner": {} }).to_string(),
            ),
            (
                "no-owner.json",
                json!({ "pid": 5, "sessionId": "s" }).to_string(),
            ),
            (
                "float.json",
                json!({ "pid": 5.5, "sessionId": "s", "owner": {} }).to_string(),
            ),
        ] {
            fs::write(registry.dir().join(name), content).unwrap();
        }
        // Not a .json file: left alone.
        fs::write(registry.dir().join("notes.txt"), "keep").unwrap();

        let entries = registry.read_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].pid, 800);
        let left: Vec<String> = fs::read_dir(registry.dir())
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(left.contains(&"800.json".to_owned()) && left.contains(&"notes.txt".to_owned()));
        assert_eq!(left.len(), 2, "{left:?}");
    }

    #[test]
    fn a_missing_registry_directory_is_a_clean_world() {
        let (_home, registry) = registry();
        assert!(registry.read_entries().is_empty());
    }

    #[tokio::test]
    async fn the_sweep_of_an_empty_registry_does_nothing() {
        let (_home, registry) = registry();
        assert_eq!(registry.sweep_orphans().await, SweepResult::default());
    }

    #[tokio::test]
    async fn a_bogus_pid_entry_is_dropped_by_the_sweep_without_ever_killing() {
        // readEntries rejects pid <= 1 up front: never swept, garbage-collected instead.
        let (_home, registry) = registry();
        fs::create_dir_all(registry.dir()).unwrap();
        let bogus = registry.dir().join("0.json");
        fs::write(
            &bogus,
            json!({
                "pid": 0, "sessionId": "sess-bogus", "workingDir": "/tmp/proj",
                "startedAt": "2026-01-01T00:00:00.000Z", "owner": { "pid": 999_999, "argv1": "node" }
            })
            .to_string(),
        )
        .unwrap();
        let result = registry.sweep_orphans().await;
        assert_eq!(result, SweepResult::default());
        assert!(!bogus.exists());
    }

    #[tokio::test]
    async fn finding_a_session_with_no_entries_is_none() {
        let (_home, registry) = registry();
        registry.register(900, "sess-other", "/p");
        assert!(registry
            .find_live_cli_for_session("sess-none")
            .await
            .is_none());
    }

    #[test]
    fn unique_keeps_first_appearances_in_order() {
        assert_eq!(
            unique(vec![
                "b".into(),
                "a".into(),
                "b".into(),
                "c".into(),
                "a".into()
            ]),
            ["b", "a", "c"]
        );
    }
}
