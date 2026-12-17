//! Bringing several finished child tasks together before anything reaches the project.
//!
//! `merge_task_results` prepares one more retained worktree, owned by the lead's run: a fresh copy
//! of the source project, made the way a child's is. Each task's saved changes go in, in the order
//! given, with a three-way merge against the files that task started from (`git merge-file`, the
//! official command, run in a scratch folder of the package). A change that does not overlap goes
//! in by itself; an overlap is written with conflict markers and listed; what cannot be merged as
//! text is left as it is and listed. A task that cannot be merged is named with its reason and the
//! others go on.
//!
//! The merge worktree is one of the lead's folders until the lead brings it in with
//! `apply_task_result` and `merge_id`: the tree is captured again and goes through the same plan,
//! card and checkpoint ledger as one task's result, so a project file that changed since the merge
//! began is a conflict and nothing is overwritten. The project changes only there. The chat's
//! `merge.json` records its last merge; a newer merge replaces an open one, whose package stays.
use super::{
    apply,
    tools::{files, paths},
    workspace::{child_scope, ChildEffect},
    worktrees::{SavedChange, WorktreeIntent},
    NativeRuntime, Run, Turn,
};
use crate::cli::command::CommandErrorKind;
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

pub const TOOL: &str = "merge_task_results";
pub const MAX_TASKS: usize = 16;
const RECORD: &str = "merge.json";
const MAX_RECORD_BYTES: u64 = 8 * 1024 * 1024;
const PREPARE_SECONDS: u64 = 1800;
/// Saving the merge worktree's result copies the whole project, of any size, like preparing it.
const CAPTURE_SECONDS: u64 = PREPARE_SECONDS;
const GIT_LIMIT: Limits = Limits {
    timeout: Duration::from_secs(30),
    max_buffer: 1024 * 1024,
};
/// The labels of the conflict markers. The apply refuses a merged file that still carries them.
const OURS: &str = "merge worktree";
const BASE: &str = "task start";

pub fn definition() -> Value {
    json!({"type":"function","function":{"name":TOOL,"description":"Bring several finished child tasks' saved changes together in one merge worktree, a fresh copy of their source project, before anything reaches the project. The changes go in task by task, in this order, with a three-way merge against the files each task started from: what does not overlap goes in by itself, overlapping lines are written with conflict markers and listed, and a task that cannot be merged is named with its reason while the others go in. The merge worktree becomes one of your folders: resolve the conflicts there with your file tools, run the tests there if you like, then bring the whole result into the project with apply_task_result and merge_id, on one approval card. The project's files do not change before that card. A new merge replaces an open one.","parameters":{"type":"object","properties":{"task_ids":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":MAX_TASKS,"uniqueItems":true}},"required":["task_ids"],"additionalProperties":false}}})
}

pub fn parse(args: &Value) -> Result<Vec<String>, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Args {
        task_ids: Vec<String>,
    }
    let ids = serde_json::from_value::<Args>(args.clone())
        .map_err(|_| "Invalid merge_task_results arguments")?
        .task_ids;
    let mut seen = std::collections::HashSet::new();
    if ids.is_empty() || ids.len() > MAX_TASKS || !ids.iter().all(|id| seen.insert(id)) {
        return Err(format!(
            "merge_task_results needs 1 to {MAX_TASKS} different task ids"
        ));
    }
    Ok(ids)
}

fn record_path(runtime: &NativeRuntime, cwd: &str, session: &str) -> Result<PathBuf, String> {
    Ok(runtime.store.directory(cwd, session)?.join(RECORD))
}

/// The chat's last merge. A record that cannot be read is no merge: the worktree package stays,
/// and a new merge starts over.
pub(crate) fn record(runtime: &NativeRuntime, cwd: &str, session: &str) -> Option<Value> {
    let path = record_path(runtime, cwd, session).ok()?;
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_RECORD_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (value["schemaVersion"] == 1 && value["mergeId"].is_string()).then_some(value)
}

pub(crate) fn save(path: &Path, record: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(record).map_err(|e| e.to_string())?;
    crate::settings::atomic_json::atomic_write_bytes(path, &bytes, true)
        .map_err(|e| format!("The merge record could not be saved: {e}"))
}

/// The open merge's worktree, which a root turn adds to its folders.
pub(crate) fn open_tree(runtime: &NativeRuntime, cwd: &str, session: &str) -> Option<PathBuf> {
    let record = record(runtime, cwd, session)?;
    if record["state"] != "open" {
        return None;
    }
    paths::canonical_roots(&[PathBuf::from(record["tree"].as_str()?)])
        .ok()?
        .pop()
}

/// A root turn's folders: without a merge worktree the chat no longer has open, and with the one it
/// has. A goal's next turn carries the folders of the turn before, so a merge brought in since then
/// is taken out here. The chat's own folder is never taken out.
pub(crate) fn lead_roots(
    runtime: &NativeRuntime,
    cwd: &str,
    session: &str,
    roots: &mut Vec<PathBuf>,
) {
    let open = open_tree(runtime, cwd, session);
    if let Some(packages) = paths::canonical_roots(&[runtime.data_dir.join("native-worktrees")])
        .ok()
        .and_then(|mut packages| packages.pop())
    {
        let mut index = 0;
        roots.retain(|root| {
            index += 1;
            index == 1 || !root.starts_with(&packages) || Some(root) == open.as_ref()
        });
    }
    if let Some(tree) = open {
        if !roots.contains(&tree) {
            roots.push(tree);
        }
    }
}

/// What the task board shows of the chat's last merge: the record without what only the app needs.
pub(crate) fn board(runtime: &NativeRuntime, cwd: &str, session: &str) -> Value {
    let Some(mut record) = record(runtime, cwd, session) else {
        return Value::Null;
    };
    if let Some(fields) = record.as_object_mut() {
        for name in ["intent", "effectRoots", "written"] {
            fields.remove(name);
        }
    }
    record
}

/// What one change of one task did in the merge worktree.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The worktree already had the task's version.
    Already,
    Clean,
    /// Left for the lead. `markers` when the file now carries conflict markers.
    Conflict {
        reason: String,
        markers: bool,
    },
}

fn text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0)
}

/// The label of a task's side of a conflict: its title, kept to characters any command line keeps.
fn label(task: &Value) -> String {
    let title: String = task["title"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .take(40)
        .collect();
    let title = title.trim();
    if title.is_empty() {
        format!("task {}", task["taskId"].as_str().unwrap_or_default())
    } else {
        format!("task {title}")
    }
}

/// One three-way merge of text with `git merge-file`, which writes the result over `ours`.
/// `Ok((bytes, true))` when the result carries conflict markers.
async fn merge_text(
    git: &SafeGit,
    scratch: &Path,
    ours: &[u8],
    base: &[u8],
    theirs: &[u8],
    label: &str,
) -> Result<(Vec<u8>, bool), String> {
    for (name, bytes) in [("ours", ours), ("base", base), ("theirs", theirs)] {
        std::fs::write(scratch.join(name), bytes)
            .map_err(|e| format!("The merge could not write its scratch file: {e}"))?;
    }
    let dir = scratch.to_str().ok_or("Merge folder path is not UTF-8")?;
    let args = [
        "merge-file",
        "--diff3",
        "-L",
        OURS,
        "-L",
        BASE,
        "-L",
        label,
        "ours",
        "base",
        "theirs",
    ];
    let conflicted = match git.exec_raw(dir, &[], &args, GIT_LIMIT).await {
        Ok(_) => false,
        // The exit status is the number of conflicts, at most 127; anything else is a failure.
        Err(GitError::Failed(error))
            if matches!(error.kind, CommandErrorKind::Exited(Some(1..=127))) =>
        {
            true
        }
        Err(error) => return Err(format!("git merge-file failed: {error}")),
    };
    let merged = std::fs::read(scratch.join("ours"))
        .map_err(|e| format!("The merge could not read its result: {e}"))?;
    Ok((merged, conflicted))
}

fn write(path: &Path, bytes: Option<&[u8]>, exists: bool) -> Result<(), String> {
    match bytes {
        Some(bytes) => {
            apply::make_parents(path)?;
            let stage = files::stage(path, bytes, None)?;
            files::install(&stage, path, !exists)
        }
        None => std::fs::remove_file(path).map_err(|e| e.to_string()),
    }
}

/// Put one task's change into the merge worktree: as it is when the file there is still what the
/// task started from, merged when both sides changed text, and otherwise left for the lead.
async fn merge_change(
    git: &SafeGit,
    scratch: &Path,
    tree: &Path,
    change: &SavedChange,
    label: &str,
) -> Result<Step, String> {
    let conflict = |reason: &str| {
        Ok(Step::Conflict {
            reason: reason.into(),
            markers: false,
        })
    };
    if let Some(error) = &change.error {
        return conflict(error);
    }
    if let Err(error) = paths::reject_git_metadata(&change.path) {
        return conflict(&error);
    }
    let path = match apply::resolve_recorded(tree, &change.path) {
        Ok(path) => path,
        Err(error) => return conflict(&error),
    };
    let current = apply::read_current(&path)?;
    if current == change.after {
        return Ok(Step::Already);
    }
    if current == change.before {
        write(&path, change.after.as_deref(), current.is_some())?;
        return Ok(Step::Clean);
    }
    match (&change.before, &current, &change.after) {
        (Some(base), Some(ours), Some(theirs)) if text(base) && text(ours) && text(theirs) => {
            let (merged, markers) = merge_text(git, scratch, ours, base, theirs, label).await?;
            write(&path, Some(&merged), true)?;
            Ok(if markers {
                Step::Conflict {
                    reason: "Both changed the same lines; the file carries conflict markers".into(),
                    markers: true,
                }
            } else {
                Step::Clean
            })
        }
        (None, Some(_), _) => {
            conflict("This task created the file, and an earlier task created it too")
        }
        (_, _, None) => conflict("This task deleted the file, and an earlier task changed it"),
        (_, None, _) => conflict("An earlier task deleted the file, and this task changed it"),
        _ => conflict("Binary or non-text changes cannot be merged"),
    }
}

/// The bare line between the two sides of a conflict. Unlike the three labelled marker lines it
/// can be a file's own text (a Markdown or reStructuredText underline), so it is counted, never
/// matched on its own.
const SEPARATOR: &str = "=======";

/// Whether a line is one of the labelled marker lines this merge writes: `<<<<<<< merge worktree`,
/// `||||||| task start` or `>>>>>>> task …` (every task's label starts with `task `).
fn labelled_marker(line: &str) -> bool {
    line.starts_with(&format!("<<<<<<< {OURS}"))
        || line.starts_with(&format!("||||||| {BASE}"))
        || line.starts_with(">>>>>>> task ")
}

/// Whether a merged file still carries the markers this merge wrote. A labelled marker line counts
/// in any file. A bare `=======` counts only in a file the merge left with markers, and only beyond
/// `separators`, the file's own bare lines the merge counted there (`own_separators`); with `None`
/// (a file that merged cleanly, or a record written before the count was kept) only the labelled
/// lines are looked at, so an underline in a clean file is never taken for a marker.
#[cfg(test)]
fn has_markers(bytes: &[u8], separators: Option<u64>) -> bool {
    marker_line(bytes, separators).is_some()
}

/// The 1-based line `has_markers` stops at: the first labelled marker line, else the last bare
/// `=======` once there are more than the file's own. The refusal names it, so a line of the
/// file's own text that only looks like a marker can be written another way.
fn marker_line(bytes: &[u8], separators: Option<u64>) -> Option<usize> {
    let mut bare = 0u64;
    let mut last_bare = 0;
    for (at, line) in String::from_utf8_lossy(bytes).lines().enumerate() {
        if labelled_marker(line) {
            return Some(at + 1);
        }
        if line == SEPARATOR {
            bare += 1;
            last_bare = at + 1;
        }
    }
    separators
        .is_some_and(|own| bare > own)
        .then_some(last_bare)
}

/// The bare `=======` lines a file the merge left with markers holds of its own: all of them less
/// one for each conflict the merge opened in it.
fn own_separators(bytes: &[u8]) -> u64 {
    let (bare, opened) =
        String::from_utf8_lossy(bytes)
            .lines()
            .fold((0u64, 0u64), |(bare, opened), line| {
                if line == SEPARATOR {
                    (bare + 1, opened)
                } else if line.starts_with(&format!("<<<<<<< {OURS}")) {
                    (bare, opened + 1)
                } else {
                    (bare, opened)
                }
            });
    bare.saturating_sub(opened)
}

impl NativeRuntime {
    /// `merge_task_results`: the merge worktree, each task's changes in it, and the record.
    pub(super) async fn merge_task_results(
        &self,
        turn: &Turn,
        run: &Run,
        call_id: &str,
        roots: &[PathBuf],
        args: &Value,
    ) -> Result<Value, String> {
        let ids = parse(args)?;
        self.checkpoints.check_admission(roots)?;
        let (cwd, session) = (&turn.working_dir, &turn.session_id);
        let mut tasks = Vec::new();
        let mut skipped = Vec::new();
        for id in &ids {
            match self.saved_task(cwd, session, id) {
                Ok(task) => tasks.push(task),
                Err(reason) => skipped.push(json!({"taskId":id,"reason":reason})),
            }
        }
        if tasks.is_empty() {
            return Err(format!(
                "None of these tasks can be merged: {}",
                Value::Array(skipped)
            ));
        }
        let source = tasks[0].1.source_cwd.clone();
        if let Some((task, ..)) = tasks
            .iter()
            .find(|(_, intent, _)| intent.source_cwd != source)
        {
            return Err(format!(
                "Task {} copied another project than {source}. Merge the tasks of one project at a time.",
                task["taskId"]
            ));
        }
        if !roots.contains(&PathBuf::from(&source)) {
            return Err(
                "The tasks' source project is not one of this chat's workspace roots".into(),
            );
        }
        let record_path = record_path(self, cwd, session)?;
        // The record holds the last merge only; an open one it replaces keeps its package.
        let replaced = record(self, cwd, session)
            .filter(|record| record["state"] == "open")
            .map(|record| record["mergeId"].clone());
        let merge_id = uuid::Uuid::new_v4().to_string();
        let intent = self.worktrees.create_intent(
            &merge_id, &source, roots, session, &run.id, session, &run.id, call_id,
        )?;
        let cancel = Arc::clone(&run.cancel);
        let deadline = Instant::now() + Duration::from_secs(PREPARE_SECONDS);
        let preflight = self
            .worktrees
            .preflight_effect_roots(&intent, cancel.clone(), deadline)
            .await?;
        // Held like a child's preparation: the Git metadata and the new tree alone, the source
        // shared. The lease stays while the tasks' changes go in.
        let (source_root, common_root) = preflight.effect_roots.split_at(1);
        let held = [common_root, &[intent.tree()]].concat();
        let _lease = self.effects.acquire(&held, source_root, &cancel).await?;
        let prepared = self
            .worktrees
            .prepare_with_preflight(&intent, cancel.clone(), deadline, &preflight)
            .await?;
        let scratch = self.worktrees.scratch_dir(&intent)?;
        let git = SafeGit::new();
        let mut merged = Vec::new();
        let mut conflicts = Vec::new();
        let mut written = Vec::new();
        for (task, _, changes) in &tasks {
            let label = label(task);
            let (mut clean, mut already, mut left) = (Vec::new(), Vec::new(), Vec::new());
            for change in changes {
                super::cancelled(run)?;
                match merge_change(&git, &scratch, &prepared.tree, change, &label).await? {
                    Step::Already => already.push(json!(change.path)),
                    Step::Clean => {
                        written.push(json!(change.path));
                        clean.push(json!(change.path));
                    }
                    Step::Conflict { reason, markers } => {
                        if markers {
                            written.push(json!(change.path));
                        }
                        let entry = json!({"path":change.path,"taskId":task["taskId"],"title":task["title"],"reason":reason,"markers":markers});
                        left.push(entry.clone());
                        conflicts.push(entry);
                    }
                }
            }
            merged.push(json!({"taskId":task["taskId"],"title":task["title"],"changedFiles":changes.len(),"merged":clean,"already":already,"conflicts":left}));
        }
        let _ = std::fs::remove_dir_all(&scratch);
        // Each file left with markers, as it is after every task went in: how many bare separator
        // lines are its own, so the apply can tell a separator left behind from an underline.
        let mut separators = serde_json::Map::new();
        for entry in conflicts.iter().filter(|entry| entry["markers"] == true) {
            let Some(relative) = entry["path"].as_str() else {
                continue;
            };
            if let Ok(bytes) = apply::resolve_recorded(&prepared.tree, relative)
                .and_then(|path| std::fs::read(path).map_err(|e| e.to_string()))
            {
                separators.insert(relative.to_owned(), json!(own_separators(&bytes)));
            }
        }
        let tree = prepared.tree.to_string_lossy().into_owned();
        let record = json!({
            "schemaVersion":1,
            "mergeId":merge_id,
            "state":"open",
            "runId":run.id,
            "toolCallId":call_id,
            "sourceCwd":source,
            "tree":tree,
            "intent":intent.metadata_json(),
            "effectRoots":prepared.effect_roots,
            "tasks":merged,
            "conflicts":conflicts,
            "separators":separators,
            "skipped":skipped,
            "written":written,
            "replaced":replaced,
            "createdAt":crate::time::iso_now(),
        });
        save(&record_path, &record)?;
        *super::lock(&run.merge_root) = paths::canonical_roots(&[prepared.tree.clone()])?.pop();
        let next = if conflicts.is_empty() {
            format!("Every change went in. The merge worktree {tree} is now one of your folders: check it or run the tests there, then call apply_task_result with merge_id \"{merge_id}\" to bring the result into the project on one approval card. The project's files have not changed.")
        } else {
            format!("The merge worktree {tree} is now one of your folders. Resolve the conflicts listed here in it with your file tools: a file with markers has <<<<<<< {OURS}, ||||||| {BASE}, ======= and >>>>>>> sections; a file without them still has the earlier version, so write the task's change into it yourself. Run the tests there if you like, then call apply_task_result with merge_id \"{merge_id}\". The project's files have not changed.")
        };
        Ok(json!({
            "status": if conflicts.is_empty() { "merged" } else { "conflicts" },
            "mergeId":merge_id,
            "worktree":tree,
            "sourceCwd":record["sourceCwd"],
            "tasks":record["tasks"],
            "conflicts":record["conflicts"],
            "skipped":record["skipped"],
            "next":next,
        }))
    }

    /// The open merge `merge_id`, captured again as it is now, with what an apply needs.
    pub(super) async fn captured_merge(
        &self,
        cwd: &str,
        session: &str,
        merge_id: &str,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(PathBuf, Value, WorktreeIntent, Vec<SavedChange>), String> {
        let path = record_path(self, cwd, session)?;
        let record = record(self, cwd, session).ok_or("This chat has no merge to bring in")?;
        if record["mergeId"] != merge_id {
            return Err(format!(
                "This is not the chat's last merge; that one is {}",
                record["mergeId"]
            ));
        }
        if record["state"] != "open" {
            return Err(format!("This merge is {} already", record["state"]));
        }
        let intent = self
            .worktrees
            .intent_from_metadata(&record["intent"], merge_id)?;
        let roots: Vec<PathBuf> = serde_json::from_value(record["effectRoots"].clone())
            .map_err(|_| "The merge record is invalid")?;
        let (exclusive, shared) = child_scope(&roots, ChildEffect::Git);
        let _lease = self.effects.acquire(&exclusive, &shared, cancel).await?;
        // The paths are relative to the folder the merge worked in, which is the project's folder
        // in the merge worktree when the project is a folder of a larger repository.
        let tree = self.worktrees.execution_root(&intent)?;
        let written: Vec<PathBuf> = record["written"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|relative| apply::resolve_recorded(&tree, relative).ok())
            .collect();
        let deadline = Instant::now() + Duration::from_secs(CAPTURE_SECONDS);
        self.worktrees
            .recapture(&intent, cancel.clone(), deadline, &written)
            .await?;
        let changes = self.worktrees.saved_changes(&intent)?;
        let separators = record["separators"].as_object();
        let marked: Vec<String> = changes
            .iter()
            .filter_map(|change| {
                let own = separators
                    .and_then(|counts| counts.get(&change.path))
                    .and_then(Value::as_u64);
                let line = marker_line(change.after.as_deref()?, own)?;
                Some(format!("{} (line {line})", change.path))
            })
            .collect();
        if !marked.is_empty() {
            return Err(format!(
                "These files in the merge worktree still carry conflict markers: {}. Resolve them there first; a line of the file's own text that only looks like a marker (`=======`, `<<<<<<< merge worktree`, `>>>>>>> task ...`) has to be written another way.",
                marked.join(", ")
            ));
        }
        Ok((path, record, intent, changes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(before: Option<&str>, after: Option<&str>) -> SavedChange {
        SavedChange {
            path: "a.txt".into(),
            change: "modified".into(),
            before: before.map(|text| text.as_bytes().to_vec()),
            after: after.map(|text| text.as_bytes().to_vec()),
            error: None,
        }
    }

    #[tokio::test]
    async fn changes_merge_by_themselves_overlaps_get_markers_and_the_rest_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        let scratch = dir.path().join("scratch");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        let tree = paths::canonical_roots(&[tree]).unwrap().pop().unwrap();
        let git = SafeGit::new();
        let file = tree.join("a.txt");
        let start = "one\ntwo\nthree\nfour\nfive\n";
        std::fs::write(&file, start).unwrap();
        let merge = |change: SavedChange| {
            let (git, scratch, tree) = (&git, &scratch, &tree);
            async move {
                merge_change(git, scratch, tree, &change, "task Second")
                    .await
                    .unwrap()
            }
        };
        // The first task's change goes in as it is.
        let first = "ONE\ntwo\nthree\nfour\nfive\n";
        assert_eq!(merge(change(Some(start), Some(first))).await, Step::Clean);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), first);
        assert_eq!(merge(change(Some(start), Some(first))).await, Step::Already);
        // The second changed other lines of the same start: both are kept.
        let second = "one\ntwo\nthree\nfour\nFIVE\n";
        assert_eq!(merge(change(Some(start), Some(second))).await, Step::Clean);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "ONE\ntwo\nthree\nfour\nFIVE\n"
        );
        // A third changed the first line too: markers, and the apply would refuse the file.
        let third = "uno\ntwo\nthree\nfour\nfive\n";
        let Step::Conflict { markers: true, .. } = merge(change(Some(start), Some(third))).await
        else {
            panic!("an overlap is a conflict with markers");
        };
        let marked = std::fs::read(&file).unwrap();
        assert!(has_markers(&marked, Some(own_separators(&marked))));
        let first_marker = String::from_utf8_lossy(&marked)
            .lines()
            .position(labelled_marker)
            .unwrap();
        assert_eq!(marker_line(&marked, None), Some(first_marker + 1));
        assert_eq!(
            marker_line(
                b"a
=======
b
=======
",
                Some(1)
            ),
            Some(4)
        );
        assert!(has_markers(&marked, None));
        assert_eq!(own_separators(&marked), 0);
        let text = String::from_utf8(marked).unwrap();
        for side in [
            "<<<<<<< merge worktree",
            "||||||| task start",
            ">>>>>>> task Second",
            "ONE",
            "uno",
            "FIVE",
        ] {
            assert!(text.contains(side), "{side}: {text}");
        }
        // A deletion against a change, and binary bytes, are left as they are.
        std::fs::write(&file, "changed\n").unwrap();
        let Step::Conflict { markers: false, .. } = merge(change(Some(start), None)).await else {
            panic!("a deletion of a changed file is a conflict");
        };
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed\n");
        let binary = change(Some("a\0b"), Some("a\0c"));
        let Step::Conflict { markers: false, .. } = merge(binary).await else {
            panic!("binary changes are not merged");
        };
        // A new file goes in; a task's own error is its conflict.
        let mut created = change(None, Some("new\n"));
        created.path = "dir/new.txt".into();
        assert_eq!(merge(created).await, Step::Clean);
        assert_eq!(
            std::fs::read_to_string(tree.join("dir/new.txt")).unwrap(),
            "new\n"
        );
        let mut broken = change(Some(start), Some(first));
        broken.error = Some("Too large".into());
        assert_eq!(
            merge(broken).await,
            Step::Conflict {
                reason: "Too large".into(),
                markers: false
            }
        );
        assert!(!has_markers(
            b"<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
            None
        ));
    }

    #[test]
    fn a_half_resolved_file_is_caught_and_an_underline_is_not() {
        let marked = "Title\n=======\n<<<<<<< merge worktree\nours\n||||||| task start\nbase\n=======\ntheirs\n>>>>>>> task Second\nend\n";
        // The file's own underline is counted apart from the separator the merge wrote.
        let own = own_separators(marked.as_bytes());
        assert_eq!(own, 1);
        assert!(has_markers(marked.as_bytes(), Some(own)));
        // The opening and base lines taken out, the separator and the closing line left behind.
        let half = "Title\n=======\nours\n=======\ntheirs\n>>>>>>> task Second\nend\n";
        assert!(has_markers(half.as_bytes(), Some(own)));
        assert!(has_markers(half.as_bytes(), None));
        // Only the bare separator left behind.
        let separator = "Title\n=======\nours\n=======\nend\n";
        assert!(has_markers(separator.as_bytes(), Some(own)));
        // Resolved: the underline alone stays, in CRLF too.
        assert!(!has_markers(b"Title\n=======\nours\nend\n", Some(own)));
        assert!(!has_markers(
            b"Title\r\n=======\r\nours\r\nend\r\n",
            Some(own)
        ));
        // A file that merged cleanly is never judged by its underlines.
        assert!(!has_markers(b"Title\n=======\n\nSub\n=======\n", None));
    }

    #[test]
    fn a_merge_names_one_to_sixteen_different_tasks() {
        assert_eq!(parse(&json!({"task_ids":["a","b"]})).unwrap(), ["a", "b"]);
        assert!(parse(&json!({"task_ids":[]})).is_err());
        assert!(parse(&json!({"task_ids":["a","a"]})).is_err());
        assert!(parse(&json!({"task_ids":["a"],"extra":1})).is_err());
        let many: Vec<String> = (0..=MAX_TASKS).map(|n| n.to_string()).collect();
        assert!(parse(&json!({ "task_ids": many })).is_err());
        assert_eq!(definition()["function"]["name"], TOOL);
        assert_eq!(
            label(&json!({"taskId":"t1","title":"Fix the *index* <now>"})),
            "task Fix the index now"
        );
        assert_eq!(label(&json!({"taskId":"t1","title":"???"})), "task t1");
    }
}
