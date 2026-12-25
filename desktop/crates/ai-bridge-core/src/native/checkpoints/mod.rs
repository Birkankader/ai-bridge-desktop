//! Exact-byte, app-owned file checkpoints. This ledger records what the file tools wrote; what
//! commands changed in a Git work tree is restored from the per-turn snapshots of [`workspace`]. MCP
//! effects, and whatever a snapshot does not hold, are deliberately outside both.
mod storage;
#[cfg(test)]
mod tests;
pub(crate) mod workspace;
#[cfg(test)]
mod workspace_tests;
use super::{
    store,
    tools::{files, paths},
    NativeRuntime,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
pub use storage::MutationContext;
use storage::*;
pub(crate) use storage::{
    amend_mutation, finish_mutation, prepare_absent_mutation, prepare_mutation, Mutation,
};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn overlaps(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter()
        .any(|a| b.iter().any(|b| a.starts_with(b) || b.starts_with(a)))
}
/// How an error names a chat the user has to open: its title, else what it was first asked, else
/// its id. Quoted, so the name is never read as part of the sentence.
fn chat_name(dir: &Path) -> String {
    let title = std::fs::read_to_string(dir.join("title.txt"))
        .ok()
        .or_else(|| {
            let index: Value =
                serde_json::from_slice(&std::fs::read(dir.join("index.json")).ok()?).ok()?;
            index["title"].as_str().map(str::to_owned)
        })
        .map(|title| title.trim().chars().take(80).collect::<String>())
        .filter(|title| !title.is_empty());
    let id = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("\u{201c}{}\u{201d}", title.unwrap_or(id))
}
/// Every folder a chat is known to work in: its project folder, and each folder its readable
/// checkpoint records and workspace snapshots name. Empty when none can be told.
fn chat_roots(dir: &Path, mutations: &[Mutation], restores: &[Restore]) -> Vec<PathBuf> {
    let project = std::fs::read(dir.join("metadata.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|metadata| metadata["cwd"].as_str().map(PathBuf::from))
        .filter(|cwd| !cwd.as_os_str().is_empty())
        // The same spelling as the canonical roots a turn has.
        .map(crate::native::sandbox::plain_canonical);
    let mut roots: Vec<PathBuf> = project
        .into_iter()
        .chain(mutations.iter().map(|m| m.canonical_root.clone()))
        .chain(restores.iter().flat_map(|r| r.roots.iter().cloned()))
        .chain(workspace::recorded_roots(dir))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}
/// The same folders, in whatever order the chat lists them.
fn same_roots(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.len() == b.len() && a.iter().all(|root| b.contains(root))
}
/// How many recorded file changes one chat keeps for Restore. Past this the oldest settled ones are
/// pruned at the start of a turn, with the blobs nothing kept names, so a chat that runs for days
/// stays bounded on disk.
const KEPT_MUTATIONS: usize = 2048;
/// What pruning took: a restore to a turn at or before `through_seq`, and the whole-edit revert of a
/// file it named, would be incomplete, so both are refused.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pruned {
    through_seq: u64,
    paths: std::collections::BTreeSet<PathBuf>,
}
fn pruned_path(dir: &Path) -> PathBuf {
    dir.join("checkpoints/pruned.json")
}
/// A record that cannot be read counts as everything pruned: a restore is refused, never partial.
fn read_pruned(dir: &Path) -> Pruned {
    match std::fs::read(pruned_path(dir)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Pruned {
            through_seq: u64::MAX,
            paths: Default::default(),
        }),
        Err(_) => Pruned::default(),
    }
}
fn prune(dir: &Path, keep: usize) -> Result<(), String> {
    let mut all = read_manifests::<Mutation>(dir, "mutations")?;
    if all.len() <= keep {
        return Ok(());
    }
    all.sort_by_key(|m| m.intent_seq);
    let excess = all.len() - keep;
    let mut pruned = read_pruned(dir);
    let mut removed = vec![];
    // Only a settled change goes; one that still needs recovery stays, however old.
    for m in all
        .iter()
        .take(excess)
        .filter(|m| matches!(m.state.as_str(), "applied" | "not_applied" | "acknowledged"))
    {
        pruned.through_seq = pruned.through_seq.max(m.intent_seq);
        pruned.paths.insert(m.canonical_root.join(&m.relative_path));
        removed.push(m.mutation_id.clone());
    }
    if removed.is_empty() {
        return Ok(());
    }
    // What goes is on record before it goes, so a restore never sees fewer changes without it.
    write_json(&pruned_path(dir), &pruned)?;
    for id in &removed {
        match std::fs::remove_file(dir.join("checkpoints/mutations").join(format!("{id}.json"))) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error.to_string())
            }
            _ => {}
        }
    }
    // A blob stays while any kept record names it, whatever field it is under.
    let mut named = std::collections::HashSet::new();
    for kind in ["mutations", "restores"] {
        for manifest in read_manifests::<Value>(dir, kind)? {
            hashes(&manifest, &mut named);
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir.join("checkpoints/blobs")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name
                .strip_suffix(".bin")
                .is_some_and(|hash| !named.contains(hash))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}
fn hashes(value: &Value, into: &mut std::collections::HashSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if let (true, Some(hash)) = (key == "sha256", value.as_str()) {
                    into.insert(hash.to_owned());
                }
                hashes(value, into);
            }
        }
        Value::Array(items) => items.iter().for_each(|value| hashes(value, into)),
        _ => {}
    }
}
struct Operation {
    session: String,
    roots: Vec<PathBuf>,
    exclusive: bool,
    compaction: bool,
}
#[derive(Default)]
struct Gate {
    operations: Mutex<HashMap<String, Operation>>,
}
pub struct OperationGuard {
    gate: Arc<Gate>,
    id: String,
}
impl Drop for OperationGuard {
    fn drop(&mut self) {
        lock(&self.gate.operations).remove(&self.id);
    }
}
impl Gate {
    fn reserve(
        self: &Arc<Self>,
        session: &str,
        roots: &[PathBuf],
        exclusive: bool,
        compaction: bool,
    ) -> Result<OperationGuard, String> {
        let mut operations = lock(&self.operations);
        if operations.values().any(|op| {
            op.session == session || ((op.exclusive || exclusive) && overlaps(roots, &op.roots))
        }) {
            return Err("A turn or a file restore is running in this chat or in another chat on the same folder.".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        operations.insert(
            id.clone(),
            Operation {
                session: session.into(),
                roots: roots.to_vec(),
                exclusive,
                compaction,
            },
        );
        Ok(OperationGuard {
            gate: self.clone(),
            id,
        })
    }
    fn conflict(&self, session: &str, roots: &[PathBuf]) -> bool {
        lock(&self.operations)
            .values()
            .any(|op| op.session == session || overlaps(roots, &op.roots))
    }
}
#[derive(Clone)]
struct PlannedFile {
    path: PathBuf,
    original: FileState,
    target: FileState,
    /// Where a file a command changed gets its target from; `None` for a file of the ledger.
    snapshot: Option<workspace::Source>,
}
struct Preview {
    session: String,
    cwd: String,
    checkpoint: String,
    roots: Vec<PathBuf>,
    seq: u64,
    generation: String,
    expires: Instant,
    files: Vec<PlannedFile>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreFile {
    path: PathBuf,
    #[serde(default)]
    attempted: bool,
    original: FileState,
    target: FileState,
    staged_identity: Option<crate::search::fs::FileStamp>,
    applied_state: Option<FileState>,
    #[serde(default)]
    rollback_staged_identity: Option<crate::search::fs::FileStamp>,
    rollback_state: Option<FileState>,
    status: String,
    /// Restored from a workspace snapshot: it never joins the ledger's chain of a later preview,
    /// where the snapshots account for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    snapshot: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Restore {
    schema_version: u8,
    restore_id: String,
    session_id: String,
    checkpoint_id: String,
    journal_seq: u64,
    roots: Vec<PathBuf>,
    state: String,
    files: Vec<RestoreFile>,
    notice_recorded: bool,
    error: Option<String>,
}
impl Restore {
    fn path(&self, dir: &Path) -> Result<PathBuf, String> {
        if uuid::Uuid::parse_str(&self.restore_id).is_err() {
            return Err("Invalid restore ID".into());
        }
        Ok(dir
            .join("checkpoints/restores")
            .join(format!("{}.json", self.restore_id)))
    }
    fn save(&self, dir: &Path) -> Result<(), String> {
        write_json(&self.path(dir)?, self)
    }
    fn rows(&self) -> Vec<Value> {
        self.files
            .iter()
            .map(|f| json!({"path":f.path,"status":f.status}))
            .collect()
    }
    fn response(&self) -> Value {
        let mut value = json!({"restoreId":self.restore_id,"checkpointId":self.checkpoint_id,"status":if self.state=="resolved"{"completed"}else{&self.state},"files":self.rows()});
        if let Some(e) = &self.error {
            value["error"] = json!(e);
        }
        value
    }
    fn terminal(&self) -> bool {
        matches!(
            self.state.as_str(),
            "completed" | "cancelled" | "failed" | "resolved"
        )
    }
}
pub struct Checkpoints {
    gate: Arc<Gate>,
    previews: Mutex<HashMap<String, Preview>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    root: PathBuf,
}
/// One file's recorded edit chain, read only to offer a revert.
pub(crate) struct RecordedChain {
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
    pub current: Option<Vec<u8>>,
    /// A recorded change did not start where the one before it ended: something outside the ledger
    /// wrote the file in between, and going back to `before` would also undo that write.
    pub broken: bool,
}
type Inspection = (PathBuf, Vec<Value>, Vec<Mutation>, Vec<Restore>);
impl Checkpoints {
    pub fn owned_file_paths(
        &self,
        journal_dir: &Path,
        session: &str,
        run: &str,
        execution_root: &Path,
    ) -> Result<Vec<PathBuf>, String> {
        let mut paths = Vec::new();
        for mutation in read_manifests::<Mutation>(journal_dir, "mutations")? {
            // An earlier task of a followed-up child had a worktree of its own.
            if mutation.session_id == session && mutation.run_id != run {
                continue;
            }
            if mutation.session_id != session || mutation.canonical_root != execution_root {
                return Err(
                    "Child checkpoint ownership does not match its execution worktree".into(),
                );
            }
            let path = mutation.path()?;
            if !path.starts_with(execution_root) {
                return Err("Child checkpoint path escapes its worktree".into());
            }
            paths.push(path);
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
    pub fn new(paths: &crate::Paths) -> Self {
        Self {
            gate: Arc::default(),
            previews: Mutex::default(),
            cancels: Mutex::default(),
            root: paths.data_dir().join("native-sessions"),
        }
    }
    /// Shared admission boundary; ordinary turns in different sessions remain concurrent.
    pub fn reserve_run(&self, session: &str, roots: &[PathBuf]) -> Result<OperationGuard, String> {
        let guard = self.gate.reserve(session, roots, false, false)?;
        self.check_recovery(roots, None)?;
        Ok(guard)
    }
    /// A delete takes away nothing but the chat's own folder, so the turns of other chats on the
    /// project go on beside it. A restore, which acts on what the chats there recorded, does not.
    pub fn reserve_delete(
        &self,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<OperationGuard, String> {
        self.reserve_run(session, roots)
    }
    /// Admission and synchronous limiter enqueue share the gate mutex. Ordinary turns may
    /// queue behind ordinary turns, but cannot queue behind a same-session compaction.
    pub fn enqueue_native<T>(
        &self,
        session: &str,
        roots: &[PathBuf],
        enqueue: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let operations = lock(&self.gate.operations);
        if operations.values().any(|op| {
            (op.compaction && op.session == session) || (op.exclusive && overlaps(roots, &op.roots))
        }) {
            return Err(
                "A native compaction or file restore is running. Wait or cancel it before sending."
                    .into(),
            );
        }
        self.check_recovery(roots, None)?;
        let result = enqueue();
        drop(operations);
        result
    }
    /// An explicit, user-confirmed apply or revert of recorded file bytes: exclusive in the
    /// overlapping workspace, like a restore, and blocked by unfinished recovery.
    pub fn reserve_apply(
        &self,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<OperationGuard, String> {
        let guard = self.gate.reserve(session, roots, true, false)?;
        self.check_recovery(roots, None)?;
        Ok(guard)
    }
    pub fn reserve_compaction(
        &self,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<OperationGuard, String> {
        let guard = self.gate.reserve(session, roots, false, true)?;
        self.check_recovery(roots, None)?;
        Ok(guard)
    }
    pub fn check_admission(&self, roots: &[PathBuf]) -> Result<(), String> {
        if lock(&self.gate.operations)
            .values()
            .any(|op| op.exclusive && overlaps(roots, &op.roots))
        {
            return Err("A file restore is running in this folder.".into());
        }
        self.check_recovery(roots, None)
    }
    fn check_recovery(&self, roots: &[PathBuf], except: Option<&Path>) -> Result<(), String> {
        let projects = match std::fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
        };
        // Only folders are chats here. A file such as the `desktop.ini` Windows writes is no chat
        // and must not stop every turn of every chat.
        let folders = |entries: std::fs::ReadDir| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.path())
        };
        for project in folders(projects) {
            let sessions = std::fs::read_dir(&project).map_err(|e| e.to_string())?;
            for dir in folders(sessions) {
                if except == Some(dir.as_path()) {
                    continue;
                }
                let (restores, unread_restores) =
                    read_manifest_entries::<Restore>(&dir, "restores");
                let (mutations, unread_mutations) =
                    read_manifest_entries::<Mutation>(&dir, "mutations");
                // A record that cannot be read may be an unfinished restore or an uncertain change.
                // It holds up the folders its chat works in, and only those: one broken file must not
                // stop every project. A chat whose folders cannot be told holds up everything.
                if let Some(unread) = unread_restores.iter().chain(&unread_mutations).next() {
                    let scope = chat_roots(&dir, &mutations, &restores);
                    if scope.is_empty() || overlaps(roots, &scope) {
                        return Err(format!("A checkpoint record of the chat {} cannot be read: {unread}. Native work in that chat's folders waits until the file is repaired or moved out of that folder.", chat_name(&dir)));
                    }
                }
                for restore in &restores {
                    if !restore.terminal() && overlaps(roots, &restore.roots) {
                        return Err(format!("An unfinished file restore in the chat {} needs recovery before native work can continue. Open that chat to resolve it.", chat_name(&dir)));
                    }
                }
                for mutation in mutations {
                    if mutation.state == "prepared"
                        && overlaps(roots, std::slice::from_ref(&mutation.canonical_root))
                        && !restores
                            .iter()
                            .any(|r| r.restore_id == mutation.mutation_id && r.state == "resolved")
                    {
                        let path = mutation.path()?;
                        let scope = vec![mutation.canonical_root.clone()];
                        if !mutation
                            .before
                            .matches(&scope, &path, true)
                            .unwrap_or(false)
                            && !mutation
                                .after
                                .matches(&scope, &path, false)
                                .unwrap_or(false)
                        {
                            return Err(format!("An uncertain file change in the chat {} needs recovery before native work can continue. Open that chat to resolve it.", chat_name(&dir)));
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn inspect(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<Inspection, String> {
        let (dir, mutations, restores) = self.ledger(runtime, cwd, session, roots)?;
        let records = runtime.store.read(cwd, session)?;
        Ok((dir, records, mutations, restores))
    }
    /// What `inspect` finds without reading the journal, which the start of every turn does not need:
    /// the journal of a chat that ran for days is long.
    fn ledger(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<(PathBuf, Vec<Mutation>, Vec<Restore>), String> {
        if !runtime.store.exists(cwd, session) {
            return Err("Native conversation not found".into());
        }
        let dir = runtime.store.directory(cwd, session)?;
        let mut mutations = read_manifests::<Mutation>(&dir, "mutations")?;
        // What was recorded for folders this chat does not have now is left alone, not refused: a
        // folder taken off the chat, or away for a moment, must not stop every turn. When it is back,
        // its records count again. Each task of a followed-up child has its own worktree, so these
        // roots answer for one of them the same way. An unfinished restore still holds off work in
        // the folders it names, through `check_recovery`, whichever roots this turn has.
        mutations.retain(|m| roots.contains(&m.canonical_root));
        for m in &mut mutations {
            if m.schema_version != 1
                || m.session_id != session
                || !store::valid_id(&m.mutation_id)
                || !roots.contains(&m.canonical_root)
            {
                return Err("Checkpoint workspace changed or manifest is invalid".into());
            }
            let path = m.path()?;
            // A record's blobs are checked where they are used, by a restore or a revert: one
            // unreadable blob must not stop every turn, and reading every blob made the start of
            // each turn grow with the chat.
            if m.state == "prepared" {
                m.changed = true;
                m.state = if m.before.matches(roots, &path, true).unwrap_or(false) {
                    "not_applied"
                } else if m.after.matches(roots, &path, false).unwrap_or(false) {
                    receipt_race(&dir, &path, "mutation")?;
                    match m.after.verified_observation(roots, &path) {
                        Ok(actual) => {
                            m.after = actual;
                            "applied"
                        }
                        Err(_) => "uncertain",
                    }
                } else {
                    "uncertain"
                }
                .into();
            }
            if !matches!(
                m.state.as_str(),
                "applied" | "not_applied" | "uncertain" | "acknowledged"
            ) {
                return Err("Unknown checkpoint mutation state".into());
            }
        }
        let mut restores = read_manifests::<Restore>(&dir, "restores")?;
        restores.retain(|r| same_roots(&r.roots, roots));
        for r in &mut restores {
            if r.schema_version != 1 || r.session_id != session {
                return Err("Restore workspace changed or manifest is invalid".into());
            }
            r.path(&dir)?;
            let terminal = r.terminal();
            for f in &mut r.files {
                paths::validate_input(
                    &f.path
                        .strip_prefix(
                            roots
                                .iter()
                                .find(|root| f.path.starts_with(root))
                                .ok_or("Restore path escapes workspace")?,
                        )
                        .map_err(|e| e.to_string())?
                        .to_string_lossy(),
                )?;
                f.original.check_kept(&dir)?;
                f.target.check_kept(&dir)?;
                if !terminal {
                    classify_file(f, roots);
                }
            }
            if !terminal {
                r.state =
                    if lock(&self.cancels).contains_key(&format!("{session}/{}", r.restore_id)) {
                        "running"
                    } else {
                        "recovery_required"
                    }
                    .into();
            }
        }
        restores.sort_by_key(|r| r.journal_seq);
        for mutation in &mut mutations {
            if mutation.state == "uncertain"
                && restores
                    .iter()
                    .any(|r| r.restore_id == mutation.mutation_id && r.state == "resolved")
            {
                mutation.state = "acknowledged".into();
                mutation.changed = true;
            }
        }
        mutations.sort_by_key(|m| m.intent_seq);
        Ok((dir, mutations, restores))
    }
    /// Approved commands dispatched in a turn. Their file effects are outside this ledger; the
    /// workspace snapshots account for them.
    fn commands(records: &[Value], run: &str) -> (Vec<Value>, bool) {
        let mut out: Vec<Value> = Vec::new();
        for record in records.iter().filter(|r| r["runId"] == run) {
            let event = &record["event"];
            if event["type"] == "tool_intent" && event["name"] == "run_command" && out.len() < 64 {
                out.push(json!({"toolCallId":event["toolCallId"],"outcome":"unknown"}));
            }
        }
        for record in records
            .iter()
            .filter(|r| r["runId"] == run && r["event"]["type"] == "tool_result")
        {
            let event = &record["event"];
            let Some(id) = event["toolCallId"].as_str() else {
                continue;
            };
            if let Some(row) = out.iter_mut().find(|c| c["toolCallId"] == id) {
                row["outcome"] = json!(if event["outcome"] == "unknown" {
                    "unknown"
                } else if event["outcome"] == "terminated" {
                    "terminated"
                } else if event["isError"] == true {
                    "error"
                } else {
                    "success"
                });
            }
        }
        let unknown = out.iter().any(|c| c["outcome"] == "unknown");
        (out, unknown)
    }
    /// The exact bytes a run of recorded mutations left for one file: the first before, the last
    /// after, and what is on disk now. Only an unbroken, applied chain of native edits answers;
    /// a file the agent never edited has no mutations and is not offered. A chain that something
    /// outside the ledger broke is reported as `broken`, by the same continuity check a checkpoint
    /// preview makes.
    pub(crate) fn recorded_chain(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
        path: &Path,
    ) -> Result<RecordedChain, String> {
        let (dir, mutations, restores) = self.ledger(runtime, cwd, session, roots)?;
        let selected = mutations
            .iter()
            .filter(|m| m.state == "applied")
            .filter(|m| m.path().is_ok_and(|candidate| candidate == path))
            .collect::<Vec<_>>();
        let first = selected.first().ok_or("The agent did not edit this file")?;
        if read_pruned(&dir).paths.contains(path) {
            return Err("The oldest edits of this file were pruned to bound the chat's size, so the bytes before the agent's edits are not kept.".into());
        }
        let last = selected.last().unwrap();
        // Every write the ledger knows of, in order: the edits and what a restore left. Each must
        // start where the one before it ended, as in `preview_with`.
        let mut steps = selected
            .iter()
            .map(|m| (m.intent_seq, m.before.clone(), m.after.clone()))
            .collect::<Vec<_>>();
        steps.extend(
            restore_steps(&restores, first.intent_seq)
                .into_iter()
                .filter(|step| step.1 == path)
                .map(|(seq, _, before, after)| (seq, before, after)),
        );
        steps.sort_by_key(|step| step.0);
        let broken = steps.windows(2).any(|pair| !pair[0].2.chain_eq(&pair[1].1));
        let before = first.before.bytes(&dir)?;
        let after = last.after.bytes(&dir)?;
        let current = match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => {
                paths::reject_link(path)?;
                Some(files::read_limited(path, 2 * 1024 * 1024)?)
            }
            Ok(_) => return Err("The file is not a regular file".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.to_string()),
        };
        Ok(RecordedChain {
            before,
            after,
            current,
            broken,
        })
    }
    pub fn get(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        let (dir, records, mutations, restores) = self.inspect(runtime, cwd, session, roots)?;
        let snapshots = workspace::read_snapshots(&dir);
        let mut checkpoints = vec![];
        for record in records.iter().filter(|r| {
            matches!(
                r["event"]["type"].as_str(),
                Some("turn_started" | "native_apply")
            )
        }) {
            let run = record["runId"].as_str().unwrap_or("");
            let paths: std::collections::HashSet<_> = mutations
                .iter()
                .filter(|m| m.run_id == run && m.state == "applied")
                .map(|m| m.relative_path.clone())
                .collect();
            let edited = mutations
                .iter()
                .filter(|m| m.run_id == run && m.state == "applied")
                .filter_map(|m| m.path().ok())
                .collect();
            let command_files = workspace::command_files(&snapshots, &records, run, &edited);
            if paths.is_empty() && command_files == 0 {
                continue;
            }
            let applied = record["event"]["type"] == "native_apply";
            let label = if applied {
                record["event"]["label"]
                    .as_str()
                    .unwrap_or("Applied recorded file content")
                    .chars()
                    .take(120)
                    .collect::<String>()
            } else {
                record["event"]["content"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect::<String>()
            };
            let message_id = if applied {
                record["event"]["applyId"].clone()
            } else {
                record["event"]["messageId"].clone()
            };
            checkpoints.push(json!({"checkpointId":run,"runId":run,"messageId":message_id,"turnSeq":record["seq"],"createdAt":record["timestamp"],"label":label,"fileCount":paths.len(),"commandFileCount":command_files,"commandCount":Self::commands(&records, run).0.len(),"status":"recorded"}));
        }
        let recovery=restores.iter().find(|r|r.state=="recovery_required").map(Restore::response).or_else(||mutations.iter().find(|m|m.state=="uncertain").map(|m|json!({"restoreId":m.mutation_id,"checkpointId":m.run_id,"status":"recovery_required","files":[{"path":m.path().ok(),"status":"conflicted"}],"error":"A file mutation was interrupted and its outcome is uncertain. Keep current files to acknowledge it."})));
        Ok(
            json!({"checkpoints":checkpoints,"restore":restores.last().map(Restore::response),"recovery":recovery}),
        )
    }
    /// The ledger's preview and the files of the workspace snapshots, as one preview. Checking the
    /// snapshots is bounded and never fails the preview: what it could not check is reported.
    pub async fn preview_workspace(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        checkpoint: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        let dir = runtime.store.directory(cwd, session)?;
        let records = runtime.store.read(cwd, session)?;
        let plan = workspace::plan(&dir, &records, checkpoint, roots).await;
        self.preview_with(runtime, cwd, session, checkpoint, roots, plan)
    }
    #[cfg(test)]
    pub fn preview(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        checkpoint: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        let plan = workspace::Plan::default();
        self.preview_with(runtime, cwd, session, checkpoint, roots, plan)
    }
    fn preview_with(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        checkpoint: &str,
        roots: &[PathBuf],
        mut snapshots: workspace::Plan,
    ) -> Result<Value, String> {
        let (dir, records, mutations, restores) = self.inspect(runtime, cwd, session, roots)?;
        let selected = records
            .iter()
            .find(|r| {
                r["runId"] == checkpoint
                    && matches!(
                        r["event"]["type"].as_str(),
                        Some("turn_started" | "native_apply")
                    )
            })
            .ok_or("Checkpoint is not a recorded native user turn")?;
        let turn = selected["seq"].as_u64().ok_or("Invalid checkpoint turn")?;
        let seq = journal_seq(&records);
        let mut conflicts = vec![];
        if turn <= read_pruned(&dir).through_seq {
            conflicts.push(json!({"path":"","reason":"This checkpoint is older than the file changes this chat keeps: the oldest were pruned to bound its size, so restoring it would be incomplete."}));
        }
        if self.gate.conflict(session, roots) {
            conflicts.push(json!({"path":"","reason":"A turn or a restore is running in another chat on the same folder."}));
        }
        if let Err(error) = self.check_recovery(roots, None) {
            conflicts.push(json!({"path":"","reason":error}));
        }
        if mutations.iter().any(|m| m.state == "uncertain")
            || restores.iter().any(|r| !r.terminal())
        {
            conflicts.push(json!({"path":"","reason":"Checkpoint recovery is required."}));
        }
        let mut operations = mutations
            .iter()
            .filter(|m| m.state == "applied" && m.intent_seq >= turn)
            .map(|m| Ok((m.intent_seq, m.path()?, m.before.clone(), m.after.clone())))
            .collect::<Result<Vec<_>, String>>()?;
        operations.extend(restore_steps(&restores, turn));
        operations.sort_by_key(|o| o.0);
        let mut folded: BTreeMap<PathBuf, (FileState, FileState)> = BTreeMap::new();
        let mut broken = std::collections::BTreeSet::new();
        for (_, path, before, after) in operations {
            if let Some((_, head)) = folded.get_mut(&path) {
                if !head.chain_eq(&before) {
                    broken.insert(path.clone());
                }
                *head = after;
            } else {
                folded.insert(path, (before, after));
            }
        }
        let mut display = vec![];
        let mut plan = vec![];
        for (path, (target, original)) in folded {
            let conflict = match original.matches(roots, &path, true) {
                Ok(true) => None,
                Ok(false) => {
                    Some("File identity or bytes changed outside this checkpoint".to_owned())
                }
                Err(e) => Some(e),
            };
            // A command that changed a file the agent also edited breaks the ledger's chain. The
            // snapshots saw it happen in the turn, so their answer stands; a change they did not
            // see stays the conflict it is. Without such a change the ledger's exact bytes win.
            let chain_break = broken
                .contains(&path)
                .then(|| "An intervening file change breaks checkpoint continuity.".to_owned());
            let ledger_conflict = chain_break.is_some() || conflict.is_some();
            if ledger_conflict && snapshots.takes_over(&path) {
                continue;
            }
            snapshots.remove(&path);
            if let Some(reason) = &chain_break {
                conflicts.push(json!({"path":path,"reason":reason}));
            }
            if let Some(reason) = &conflict {
                conflicts.push(json!({"path":path,"reason":reason}));
            }
            let before = original.bytes(&dir)?.unwrap_or_default();
            let after = target.bytes(&dir)?.unwrap_or_default();
            if target.content_eq(&original) && conflict.is_none() {
                continue;
            }
            let (before_text, encoding) = files::decode(&before)?;
            let after_text = files::decode(&after)?.0;
            display.push(json!({"path":path,"action":if target.exists{"modify"}else{"delete"},"beforeText":before_text,"afterText":after_text,"encoding":encoding_name(encoding),"beforeHash":original.sha256,"afterHash":target.sha256,"conflict":conflict}));
            plan.push(PlannedFile {
                path,
                original,
                target,
                snapshot: None,
            });
        }
        let snapshot_covered = snapshots.covered;
        let coverage = std::mem::take(&mut snapshots.coverage);
        conflicts.append(&mut snapshots.conflicts);
        for row in std::mem::take(&mut snapshots.rows) {
            if let Some(reason) = &row.conflict {
                conflicts.push(json!({"path":row.path,"reason":reason}));
            }
            display.push(row.display);
            if let (None, Some(original), Some(source)) = (row.conflict, row.original, row.source) {
                plan.push(PlannedFile {
                    path: row.path,
                    original,
                    target: FileState::raw_target(&dir, None, None)?,
                    snapshot: Some(source),
                });
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        let expires = Instant::now() + Duration::from_secs(300);
        let can_restore = conflicts.is_empty() && !plan.is_empty();
        if can_restore {
            let mut previews = lock(&self.previews);
            previews.retain(|_, p| p.expires > Instant::now());
            if previews.len() >= 64 {
                return Err(
                    "Too many checkpoint previews; close an older preview and retry".into(),
                );
            }
            previews.insert(
                id.clone(),
                Preview {
                    session: session.into(),
                    cwd: cwd.into(),
                    checkpoint: checkpoint.into(),
                    roots: roots.to_vec(),
                    seq,
                    generation: generation(&mutations, &restores)?,
                    expires,
                    files: plan,
                },
            );
        }
        let (commands, command_inspection_required) = Self::commands(&records, checkpoint);
        Ok(
            json!({"previewId":id,"checkpointId":checkpoint,"expiresAt":crate::time::iso_from_millis(crate::time::now_millis()+300_000),"journalSeq":seq,"files":display,"conflicts":conflicts,"canRestore":can_restore,"commands":commands,"commandInspectionRequired":command_inspection_required,"commandChangesExcluded":!snapshot_covered,"mcpEffectsExcluded":true,"workspaceSnapshot":coverage}),
        )
    }
    pub fn cancel(&self, session: &str, id: &str) -> Result<Value, String> {
        let cancels = lock(&self.cancels);
        let key = format!("{session}/{id}");
        if let Some(cancel) = cancels.get(&key) {
            cancel.store(true, Ordering::SeqCst);
            Ok(json!({"status":"cancelling"}))
        } else {
            Ok(json!({"status":"not_running"}))
        }
    }
    pub async fn restore(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        id: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        while lock(&self.cancels).contains_key(&format!("{session}/{id}")) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let existing_dir = runtime.store.directory(cwd, session)?;
        if let Some(existing) = read_manifests::<Restore>(&existing_dir, "restores")?
            .into_iter()
            .find(|r| r.restore_id == id && r.session_id == session && r.terminal())
        {
            return Ok(existing.response());
        }
        let _guard = self.gate.reserve(session, roots, true, false)?;
        let (dir, records, mutations, restores) = self.inspect(runtime, cwd, session, roots)?;
        if let Some(restore) = restores.iter().find(|r| r.restore_id == id) {
            return Ok(restore.response());
        }
        self.check_recovery(roots, None)?;
        let mut preview = lock(&self.previews)
            .remove(id)
            .ok_or("Checkpoint preview is expired, stale or already consumed")?;
        if preview.session != session
            || preview.cwd != cwd
            || preview.roots != roots
            || preview.expires <= Instant::now()
            || preview.seq != journal_seq(&records)
            || preview.generation != generation(&mutations, &restores)?
        {
            return Err("Checkpoint preview is stale; request a fresh preview".into());
        }
        let locks: Vec<_> = preview.files.iter().map(|f| files::lock(&f.path)).collect();
        let mut guards = vec![];
        for lock in &locks {
            guards.push(lock.lock().await);
        }
        // Every byte a snapshot holds is kept before the first write, so a snapshot that cannot be
        // read fails here with nothing touched and the record stands alone after pruning.
        workspace::materialize(&dir, &mut preview.files).await?;
        let mut restore = Restore {
            schema_version: 1,
            restore_id: id.into(),
            session_id: session.into(),
            checkpoint_id: preview.checkpoint,
            journal_seq: preview.seq,
            roots: roots.to_vec(),
            state: "prepared".into(),
            files: preview
                .files
                .into_iter()
                .map(|f| RestoreFile {
                    path: f.path,
                    attempted: false,
                    snapshot: f.snapshot.is_some(),
                    original: f.original,
                    target: f.target,
                    staged_identity: None,
                    applied_state: None,
                    rollback_staged_identity: None,
                    rollback_state: None,
                    status: "original".into(),
                })
                .collect(),
            notice_recorded: false,
            error: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let key = format!("{session}/{id}");
        lock(&self.cancels).insert(key.clone(), cancel.clone());
        let result = self.apply(runtime, cwd, &dir, &mut restore, &cancel).await;
        lock(&self.cancels).remove(&key);
        workspace::after_restore(runtime, cwd, session, &dir, id, roots).await;
        result
    }
    async fn apply(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        dir: &Path,
        restore: &mut Restore,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        let mut stages = vec![];
        // Validate every destination and every blob before the first workspace mutation.
        for f in &mut restore.files {
            if !f.original.matches(&restore.roots, &f.path, true)? {
                return Err("File changed after preview; no files were restored".into());
            }
            if f.snapshot && f.target.exists {
                if let Some(parent) = f.path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }
            let stage = f
                .target
                .bytes(dir)?
                .map(|b| files::stage(&f.path, &b, f.target.permissions()))
                .transpose()?;
            f.staged_identity = stage.as_ref().map(|s| s.stamp.clone());
            stages.push(stage);
        }
        restore.save(dir)?;
        self.event(runtime,cwd,restore,json!({"type":"checkpoint_restore_started","restoreId":restore.restore_id,"checkpointId":restore.checkpoint_id}))?;
        tokio::task::yield_now().await;
        let mut failure = None;
        for (i, stage) in stages.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                failure = Some("Cancelled".to_owned());
                break;
            }
            restore.files[i].status = "installing".into();
            restore.files[i].attempted = true;
            if let Err(error) = restore.save(dir) {
                failure = Some(error);
                break;
            }
            let file = &mut restore.files[i];
            let result = (|| {
                if !file.original.matches(&restore.roots, &file.path, true)? {
                    return Err("File changed immediately before restore".into());
                }
                if let Some(stage) = stage {
                    files::install(stage, &file.path, !file.original.exists)?;
                } else {
                    std::fs::remove_file(&file.path).map_err(|e| e.to_string())?;
                }
                sync_parent(&file.path)?;
                fault(dir, "restore-after-install")?;
                let mut expected = file.target.clone();
                expected.stamp = file.staged_identity.clone();
                let actual = expected.verified_observation(&restore.roots, &file.path)?;
                file.applied_state = Some(actual);
                file.status = "restored".into();
                Ok(())
            })();
            if let Err(error) = result {
                failure = Some(error);
                break;
            }
            if let Err(error) = restore.save(dir) {
                failure = Some(error);
                break;
            }
            tokio::task::yield_now().await;
        }
        if failure.is_none() && cancel.load(Ordering::SeqCst) {
            failure = Some("Cancelled".into());
        }
        if let Some(error) = failure {
            restore.error = Some(error.clone());
            let rollback = self.rollback_files(dir, restore);
            restore.state = if rollback.is_err() {
                "recovery_required"
            } else if cancel.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "failed"
            }
            .into();
            if let Err(e) = rollback {
                restore.error = Some(format!("{error}; rollback stopped: {e}"));
            }
        } else {
            restore.state = "completed".into();
        }
        restore.save(dir)?;
        fault(dir, "restore-committed")?;
        self.notice(runtime, cwd, dir, restore)?;
        Ok(restore.response())
    }
    fn rollback_files(&self, dir: &Path, restore: &mut Restore) -> Result<(), String> {
        for i in (0..restore.files.len()).rev() {
            let f = &mut restore.files[i];
            // Only an attempted prefix belongs to this transaction. An external edit to an
            // untouched suffix must never prevent safe compensation of our earlier writes.
            if !f.attempted {
                continue;
            }
            classify_file(f, &restore.roots);
            if f.status == "original" || f.status == "rolled_back" {
                continue;
            }
            if f.status != "restored" {
                return Err(format!(
                    "{} changed outside the restore; backups retained",
                    f.path.display()
                ));
            }
            let expected = f
                .applied_state
                .as_ref()
                .ok_or("Missing installed receipt")?;
            if !expected.matches(&restore.roots, &f.path, true)? {
                return Err("Installed file changed during rollback".into());
            }
            let expected = expected.clone();
            let stage = f
                .original
                .bytes(dir)?
                .map(|bytes| files::stage(&f.path, &bytes, f.original.permissions()))
                .transpose()?;
            f.rollback_staged_identity = stage.as_ref().map(|s| s.stamp.clone());
            f.status = "rolling_back".into();
            restore.save(dir)?;
            let f = &mut restore.files[i];
            if !expected.matches(&restore.roots, &f.path, true)? {
                return Err("File changed during rollback staging".into());
            }
            if let Some(stage) = stage {
                files::install(&stage, &f.path, !expected.exists)?;
            } else {
                std::fs::remove_file(&f.path).map_err(|e| e.to_string())?;
            }
            sync_parent(&f.path)?;
            receipt_race(dir, &f.path, "rollback")?;
            let mut expected = f.original.clone();
            expected.stamp = f.rollback_staged_identity.clone();
            let actual = expected.verified_observation(&restore.roots, &f.path)?;
            f.rollback_state = Some(actual);
            f.status = "rolled_back".into();
            restore.save(dir)?;
        }
        Ok(())
    }
    fn event(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        r: &Restore,
        event: Value,
    ) -> Result<(), String> {
        let journal = runtime.store.shared(cwd, &r.session_id)?;
        runtime.emit(&journal, &r.restore_id, event, None)
    }
    fn notice(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        dir: &Path,
        r: &mut Restore,
    ) -> Result<(), String> {
        if r.notice_recorded {
            return Ok(());
        }
        let records = runtime.store.read(cwd, &r.session_id)?;
        if !records.iter().any(|v| {
            v["event"]["type"] == "checkpoint_restore_finished"
                && v["event"]["restoreId"] == r.restore_id
                && v["event"]["status"]
                    == if r.state == "resolved" {
                        "completed"
                    } else {
                        &r.state
                    }
        }) {
            let coverage = if r.files.iter().any(|f| f.snapshot) {
                "Files commands changed in a Git work tree were restored from a workspace snapshot; ignored and oversized files, effects outside the folders, running processes, databases and MCP effects were not."
            } else {
                "Command changes and MCP effects are outside checkpoint coverage."
            };
            let message=format!("Workspace file restore {}: {}. Files: {}. Conversation history was retained. {coverage} Inspect the current workspace before acting; never replay earlier tools automatically.",r.restore_id,r.state,r.files.iter().map(|f|f.path.to_string_lossy()).collect::<Vec<_>>().join(", "));
            let message = if r.state == "resolved" {
                format!("{message} The user kept current files; they may differ from earlier conversation and tool results.")
            } else {
                message
            };
            self.event(runtime,cwd,r,json!({"type":"checkpoint_restore_finished","restoreId":r.restore_id,"checkpointId":r.checkpoint_id,"status":if r.state=="resolved"{"completed"}else{&r.state},"files":r.rows(),"message":message}))?;
        }
        // A child notice is complete only once its verified parent also retained it.
        if let Some(record) = runtime
            .store
            .read(cwd, &r.session_id)?
            .iter()
            .rev()
            .find(|record| {
                record["event"]["type"] == "checkpoint_restore_finished"
                    && record["event"]["restoreId"] == r.restore_id
            })
        {
            runtime.mirror_native_child_notice(cwd, &r.session_id, record)?;
        }
        r.notice_recorded = true;
        r.save(dir)
    }
    /// Called under run ownership before opening the run journal. Finishes durable notices once.
    pub fn reconcile(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
    ) -> Result<(), String> {
        if !runtime.store.exists(cwd, session) {
            return Ok(());
        }
        let (dir, mutations, mut restores) = self.ledger(runtime, cwd, session, roots)?;
        for mutation in mutations {
            if mutation.state == "uncertain" {
                return Err("An uncertain native file mutation requires recovery".into());
            }
            // Only a record this reading settled: rewriting every one, each with a sync, made the
            // start of every turn grow with the chat.
            if mutation.changed {
                write_json(
                    &dir.join("checkpoints/mutations")
                        .join(format!("{}.json", mutation.mutation_id)),
                    &mutation,
                )?;
            }
        }
        for restore in &mut restores {
            if !restore.terminal() {
                return Err("An unfinished file restore requires recovery".into());
            }
            self.notice(runtime, cwd, &dir, restore)?;
        }
        // Bounding the ledger is housekeeping: it never costs the turn.
        if let Err(error) = prune(&dir, KEPT_MUTATIONS) {
            tracing::warn!(%error, "the checkpoint ledger could not be pruned");
        }
        Ok(())
    }
    pub async fn resolve(
        &self,
        runtime: &NativeRuntime,
        cwd: &str,
        session: &str,
        id: &str,
        resolution: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        if !matches!(resolution, "rollback" | "keep_current") {
            return Err("Invalid checkpoint recovery resolution".into());
        }
        let _guard = self.gate.reserve(session, roots, true, false)?;
        let (dir, records, mut mutations, mut restores) =
            self.inspect(runtime, cwd, session, roots)?;
        if resolution == "rollback" {
            self.check_recovery(roots, Some(&dir))?;
        }
        if let Some(m) = mutations
            .iter_mut()
            .find(|m| m.mutation_id == id && m.state == "uncertain")
        {
            if resolution != "keep_current" {
                return Err("An uncertain mutation cannot be rolled back safely; inspect the file and keep current files".into());
            }
            let mut r = Restore {
                schema_version: 1,
                restore_id: id.into(),
                session_id: session.into(),
                checkpoint_id: m.run_id.clone(),
                journal_seq: journal_seq(&records),
                roots: roots.to_vec(),
                state: "resolved".into(),
                files: vec![RestoreFile {
                    path: m.path()?,
                    attempted: false,
                    snapshot: false,
                    original: m.before.clone(),
                    target: m.after.clone(),
                    staged_identity: None,
                    applied_state: None,
                    rollback_staged_identity: None,
                    rollback_state: None,
                    status: "kept_current".into(),
                }],
                notice_recorded: false,
                error: None,
            };
            r.save(&dir)?;
            fault(&dir, "resolution-intent")?;
            m.state = "acknowledged".into();
            write_json(
                &dir.join("checkpoints/mutations")
                    .join(format!("{}.json", m.mutation_id)),
                m,
            )?;
            fault(&dir, "resolution-acknowledged")?;
            self.notice(runtime, cwd, &dir, &mut r)?;
            return Ok(r.response());
        }
        let r = restores
            .iter_mut()
            .find(|r| r.restore_id == id)
            .ok_or("Restore recovery not found")?;
        if r.terminal() {
            return Ok(r.response());
        }
        let locks: Vec<_> = r.files.iter().map(|f| files::lock(&f.path)).collect();
        let mut guards = vec![];
        for lock in &locks {
            guards.push(lock.lock().await);
        }
        if resolution == "keep_current" {
            r.state = "resolved".into();
            for f in &mut r.files {
                f.status = "kept_current".into();
            }
        } else {
            match self.rollback_files(&dir, r) {
                Ok(()) => {
                    r.state = "cancelled".into();
                    r.error = None;
                }
                Err(error) => {
                    r.state = "recovery_required".into();
                    r.error = Some(error);
                }
            }
        }
        r.notice_recorded = false;
        r.save(&dir)?;
        self.notice(runtime, cwd, &dir, r)?;
        workspace::after_restore(runtime, cwd, session, &dir, id, roots).await;
        let mut result = r.response();
        if r.state == "resolved" {
            result["status"] = json!("completed");
        }
        Ok(result)
    }
}
/// What each settled restore at or after `from` wrote to the files of the ledger, as (order, path,
/// before, after): the links between edits a continuity check needs. A file a snapshot restored is
/// left out, since the snapshots account for it.
fn restore_steps(restores: &[Restore], from: u64) -> Vec<(u64, PathBuf, FileState, FileState)> {
    let mut steps = vec![];
    for restore in restores.iter().filter(|r| r.journal_seq >= from) {
        for f in restore.files.iter().filter(|f| !f.snapshot) {
            let endpoint = match restore.state.as_str() {
                "completed" => f.applied_state.clone(),
                "cancelled" | "failed" => f.rollback_state.clone(),
                _ => None,
            };
            if let Some(endpoint) = endpoint {
                steps.push((
                    restore.journal_seq + 1,
                    f.path.clone(),
                    f.original.clone(),
                    endpoint,
                ));
            }
        }
    }
    steps
}
fn journal_seq(records: &[Value]) -> u64 {
    records.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0)
}
fn generation(mutations: &[Mutation], restores: &[Restore]) -> Result<String, String> {
    Ok(files::hash(
        &serde_json::to_vec(&(mutations, restores)).map_err(|e| e.to_string())?,
    ))
}
fn encoding_name(e: files::Encoding) -> &'static str {
    match e {
        files::Encoding::Utf8 => "utf-8",
        files::Encoding::Utf8Bom => "utf-8-bom",
        files::Encoding::Utf16Le => "utf-16le",
        files::Encoding::Utf16Be => "utf-16be",
    }
}
fn classify_file(f: &mut RestoreFile, roots: &[PathBuf]) {
    if !f.attempted {
        f.status = "original".into();
        return;
    }
    if f.rollback_state.is_none()
        && (f.status == "rolling_back" || f.rollback_staged_identity.is_some())
    {
        let mut state = f.original.clone();
        state.stamp = f.rollback_staged_identity.clone();
        if let Ok(observed) = state.verified_observation(roots, &f.path) {
            f.rollback_state = Some(observed);
            f.status = "rolled_back".into();
            return;
        }
    }
    if f.rollback_state
        .as_ref()
        .is_some_and(|s| s.matches(roots, &f.path, true).unwrap_or(false))
    {
        f.status = "rolled_back".into();
        return;
    }
    if f.original.matches(roots, &f.path, true).unwrap_or(false) {
        f.status = "original".into();
        return;
    }
    let installed = if let Some(state) = &f.applied_state {
        state.matches(roots, &f.path, true).unwrap_or(false)
    } else {
        let mut expected = f.target.clone();
        expected.stamp = f.staged_identity.clone();
        match expected.verified_observation(roots, &f.path) {
            Ok(actual) => {
                f.applied_state = Some(actual);
                true
            }
            Err(_) => false,
        }
    };
    if installed {
        f.status = "restored".into();
    } else {
        f.status = "conflicted".into();
    }
}
