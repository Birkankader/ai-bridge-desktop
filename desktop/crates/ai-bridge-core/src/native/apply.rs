//! Application of a retained child task's result to the parent workspace.
//!
//! Nothing here happens without the user's answer. A preview names every changed file with the
//! exact text the parent has now and the text the child recorded, and names a conflict per file.
//! One confirmation then writes through the same checkpoint ledger as `edit_file`: every file is
//! durably intended, installed atomically and recorded as a mutation, so the apply can be restored
//! like any other native edit. Commands and MCP effects remain outside this coverage.
//!
//! The confirmation is either the Background tasks panel's apply dialog, between turns, or the
//! approval of the `apply_task_result` tool, inside the turn that develops with child tasks.
//!
//! A task that stopped early can also hand its saved changes to the task that continues it. Those
//! go into the new child's own worktree, never into the parent workspace, so nothing is asked.
//!
//! A merge of several tasks (`merge_task_results`) comes in the same way: its worktree is captured
//! again and planned, shown and written like one task's result.
use super::{
    checkpoints::{self, MutationContext},
    tools::{files, paths, ToolContext},
    worktrees::{SavedChange, WorktreeIntent},
    NativeRuntime,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_FILE: usize = 2 * 1024 * 1024;
const PREVIEW_TTL: Duration = Duration::from_secs(300);
/// How much before/after text an `apply_task_result` approval card carries. Past it the card lists
/// the paths and points at the task's saved changes, so one huge result cannot bloat the journal.
const MAX_CARD_TEXT: usize = 256 * 1024;

struct Planned {
    path: PathBuf,
    relative: String,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

pub(crate) struct TaskApply {
    id: String,
    session: String,
    task_id: String,
    roots: Vec<PathBuf>,
    files: Vec<Planned>,
    expires: Instant,
}

#[derive(Default)]
pub(crate) struct Applies(Mutex<HashMap<String, TaskApply>>);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn read_current(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            paths::reject_link(path)?;
            let bytes = files::read_limited(path, MAX_FILE)?;
            Ok(Some(bytes))
        }
        Ok(_) => Err("Not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// A path a task recorded, under `root`. A task can make folders with a command, so the folders may
/// not exist here yet; what does exist is checked like any other path, and what does not cannot be a
/// link.
pub(super) fn resolve_recorded(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let roots = [root.to_path_buf()];
    let parts = Path::new(relative).components().collect::<Vec<_>>();
    let mut prefix = PathBuf::new();
    for (index, part) in parts.iter().enumerate() {
        prefix.push(part);
        if std::fs::symlink_metadata(root.join(&prefix))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            let first = prefix.to_str().ok_or("The path is not UTF-8")?;
            let mut path = paths::resolve(&roots, first, true)?;
            for rest in &parts[index + 1..] {
                if !matches!(rest, std::path::Component::Normal(_)) {
                    return Err("Parent traversal is forbidden".into());
                }
                path.push(rest);
            }
            return Ok(path);
        }
    }
    paths::resolve(&roots, relative, true)
}

/// The same check for a path already resolved, against the workspace root that holds it.
fn revalidate_recorded(roots: &[PathBuf], path: &Path) -> Result<PathBuf, String> {
    let root = roots
        .iter()
        .find(|root| path.starts_with(root))
        .ok_or("Path is outside workspace")?;
    let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
    resolve_recorded(root, &relative.to_string_lossy())
}

/// Make the folders a new file needs. Nothing is made for a file being removed.
pub(super) fn make_parents(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(parent) => std::fs::create_dir_all(parent).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

fn display(bytes: Option<&[u8]>) -> Result<String, String> {
    match bytes {
        None => Ok(String::new()),
        Some(bytes) => files::decode(bytes).map(|(text, _)| text),
    }
}

/// What to write, what the card shows and what conflicts.
type Plan = (Vec<Planned>, Vec<Value>, Vec<Value>);

/// One planned write per recorded change, with every conflict named against the parent file as it
/// is right now.
fn plan(
    intent: &WorktreeIntent,
    roots: &[PathBuf],
    data_dir: &Path,
    changes: Vec<SavedChange>,
) -> Result<Plan, String> {
    let source = std::path::PathBuf::from(&intent.source_cwd);
    if !roots.iter().any(|root| root == &source) {
        return Err(
            "The child worktree's source project is not one of this chat's workspace roots".into(),
        );
    }
    let mut plan = Vec::new();
    let mut shown = Vec::new();
    let mut conflicts = Vec::new();
    for change in changes {
        if let Err(error) = paths::reject_git_metadata(&change.path) {
            conflicts.push(json!({"path":change.path,"reason":error}));
            continue;
        }
        let path = match resolve_recorded(&source, &change.path) {
            Ok(path) => path,
            Err(error) => {
                conflicts.push(json!({"path":change.path,"reason":error}));
                continue;
            }
        };
        if revalidate_recorded(roots, &path).is_err() {
            conflicts.push(json!({"path":change.path,"reason":"The path leaves the workspace"}));
            continue;
        }
        if let Err(error) = paths::reject_app_data(Some(data_dir), roots, &path) {
            conflicts.push(json!({"path":change.path,"reason":error}));
            continue;
        }
        let mut before_text = String::new();
        let mut after_text = String::new();
        let mut conflict = change.error.clone();
        let mut current: Option<Option<Vec<u8>>> = None;
        if conflict.is_none() {
            match read_current(&path) {
                Ok(value) => current = Some(value),
                Err(error) => conflict = Some(error),
            }
        }
        if conflict.is_none() {
            let current_bytes = current.as_ref().and_then(|value| value.as_deref());
            match (display(current_bytes), display(change.after.as_deref())) {
                (Ok(before), Ok(after)) => {
                    // The diff is against the parent file as it is now, not the child's baseline.
                    before_text = before;
                    after_text = after;
                }
                _ => {
                    conflict = Some(
                        "Binary or non-text changes cannot be previewed or applied here".into(),
                    );
                }
            }
        }
        if conflict.is_none() {
            let current_bytes = current.flatten();
            if current_bytes != change.before {
                conflict = Some(if change.before.is_none() {
                    "This file already exists in the parent workspace".into()
                } else if current_bytes.is_none() {
                    "This file no longer exists in the parent workspace".into()
                } else {
                    "This file changed since the child task recorded it".into()
                });
            }
        }
        if let Some(reason) = &conflict {
            conflicts.push(json!({"path":change.path,"reason":reason}));
        }
        shown.push(json!({
            "path": change.path,
            "change": change.change,
            "beforeText": before_text,
            "afterText": after_text,
            "conflict": conflict,
        }));
        if conflict.is_none() && change.before != change.after {
            plan.push(Planned {
                path,
                relative: change.path,
                before: change.before,
                after: change.after,
            });
        }
    }
    Ok((plan, shown, conflicts))
}

/// The files an `apply_task_result` card shows: without their texts when together they pass
/// `MAX_CARD_TEXT`. Also whether the texts were left out and whether a file has other links.
fn card_files(mut shown: Vec<Value>, files: &[Planned]) -> (Vec<Value>, bool, bool) {
    let text = shown
        .iter()
        .map(|file| {
            file["beforeText"].as_str().map_or(0, str::len)
                + file["afterText"].as_str().map_or(0, str::len)
        })
        .sum::<usize>();
    let omitted = text > MAX_CARD_TEXT;
    if omitted {
        for file in &mut shown {
            if let Some(file) = file.as_object_mut() {
                file.remove("beforeText");
                file.remove("afterText");
            }
        }
    }
    let hardlinked = files
        .iter()
        .any(|file| super::has_multiple_links(&file.path.to_string_lossy()));
    (shown, omitted, hardlinked)
}

/// Build the exact apply preview the panel's confirmation refers to.
pub(crate) fn preview(
    runtime: &NativeRuntime,
    intent: &WorktreeIntent,
    cwd: &str,
    session: &str,
    task_id: &str,
    roots: &[PathBuf],
    changes: Vec<SavedChange>,
) -> Result<Value, String> {
    if changes.is_empty() {
        return Ok(
            json!({"applyId":null,"files":[],"conflicts":[],"canApply":false,"message":"This task recorded no file changes."}),
        );
    }
    let (plan, shown, conflicts) = plan(intent, roots, &runtime.data_dir, changes)?;
    let id = uuid::Uuid::new_v4().to_string();
    let can_apply = conflicts.is_empty() && !plan.is_empty();
    let has_plan = !plan.is_empty();
    if can_apply {
        let mut previews = lock(&runtime.task_applies.0);
        previews.retain(|_, preview| preview.expires > Instant::now());
        if previews.len() >= 16 {
            return Err("Too many task applies are waiting; close an older preview".into());
        }
        previews.insert(
            id.clone(),
            TaskApply {
                id: id.clone(),
                session: session.into(),
                task_id: task_id.into(),
                roots: roots.to_vec(),
                files: plan,
                expires: Instant::now() + PREVIEW_TTL,
            },
        );
    }
    Ok(json!({
        "applyId": if can_apply { Value::String(id) } else { Value::Null },
        "files": shown,
        "conflicts": conflicts,
        "canApply": can_apply,
        "message": (!has_plan && conflicts.is_empty())
            .then_some("This task's recorded changes are already in the workspace."),
        "expiresAt": crate::time::iso_from_millis(crate::time::now_millis() + 300_000),
        "cwd": cwd,
    }))
}

/// Apply exactly the previewed bytes after the user's confirmation.
pub(crate) async fn apply(
    runtime: &NativeRuntime,
    cwd: &str,
    session: &str,
    task_id: &str,
    roots: &[PathBuf],
    id: &str,
) -> Result<Value, String> {
    let preview = lock(&runtime.task_applies.0)
        .remove(id)
        .ok_or("This apply preview is expired, stale or already used")?;
    if preview.id != id
        || preview.session != session
        || preview.task_id != task_id
        || preview.roots != roots
        || preview.expires <= Instant::now()
    {
        return Err("This apply preview is stale; request a fresh preview".into());
    }
    if !runtime.store.exists(cwd, session) {
        return Err("Native conversation not found".into());
    }
    let _gate = runtime.checkpoints.reserve_apply(session, roots)?;
    let dir = runtime.store.directory(cwd, session)?;
    let journal = runtime.store.shared(cwd, session)?;
    let files_list = preview
        .files
        .iter()
        .map(|file| json!({"path":file.relative}))
        .collect::<Vec<_>>();
    let event = json!({
        "type":"native_apply",
        "applyId":id,
        "kind":"task_result",
        "taskId":preview.task_id,
        "label":format!("Applied the result of task {} to this workspace", preview.task_id),
        "message":"An explicit user action applied retained child-task file changes to this workspace through the file checkpoint ledger. Commands and MCP effects are outside this coverage.",
        "files":files_list,
    });
    runtime.emit(&journal, id, event, None)?;
    let seq = {
        let journal = lock(&journal);
        journal
            .records
            .last()
            .and_then(|record| record["seq"].as_u64())
            .ok_or("The apply intent could not be recorded")?
    };
    let context = MutationContext {
        dir,
        session_id: session.into(),
        run_id: id.into(),
        tool_call_id: preview.task_id.clone(),
        turn_seq: seq,
        intent_seq: seq,
    };
    let (applied, failure) = write(&preview.files, &context, roots).await;
    let finished = json!({
        "type":"native_apply_finished",
        "applyId":id,
        "kind":"task_result",
        "status":if failure.is_some(){"failed"}else{"applied"},
        "applied":applied,
        "error":failure,
        "message":if failure.is_some(){"The apply stopped part-way. Files already written are recorded in the checkpoint ledger and can be restored. Inspect the workspace before continuing."}else{"The recorded child-task changes are now in this workspace. They can be restored from the file checkpoint ledger."},
    });
    runtime.emit(&journal, id, finished, None)?;
    match failure {
        Some(error) => Err(format!(
            "The apply stopped after {} file(s): {error}",
            applied.len()
        )),
        None => Ok(json!({"status":"applied","applyId":id,"files":applied})),
    }
}

/// The ledgered writes, in order, stopping at the first failure. Returns what was written.
async fn write(
    planned: &[Planned],
    context: &MutationContext,
    roots: &[PathBuf],
) -> (Vec<String>, Option<String>) {
    let mut applied = Vec::new();
    let mut failure = None;
    for file in planned {
        let result: Result<(), String> = async {
            let lock = files::lock(&file.path);
            let _guard = lock.lock().await;
            if revalidate_recorded(roots, &file.path)? != file.path {
                return Err("The file path changed during review".into());
            }
            let current = read_current(&file.path)?;
            if current != file.before {
                return Err(
                    "The file changed after the preview; no further files were applied".into(),
                );
            }
            if current == file.after {
                return Ok(());
            }
            let stamp = current
                .as_ref()
                .map(|_| crate::search::fs::stamp(&file.path).map_err(|e| e.to_string()))
                .transpose()?;
            if file.after.is_some() {
                make_parents(&file.path)?;
            }
            let stage = file
                .after
                .as_ref()
                .map(|bytes| files::stage(&file.path, bytes, None))
                .transpose()?;
            let mut mutation = match &stage {
                Some(stage) => checkpoints::prepare_mutation(
                    context,
                    roots,
                    &file.path,
                    current.as_deref(),
                    stamp.as_ref(),
                    file.after.as_deref().unwrap_or_default(),
                    stage,
                )?,
                None => checkpoints::prepare_absent_mutation(
                    context,
                    roots,
                    &file.path,
                    current.as_deref(),
                    stamp.as_ref(),
                )?,
            };
            match &stage {
                Some(stage) => files::install(stage, &file.path, current.is_none())?,
                None => std::fs::remove_file(&file.path).map_err(|e| e.to_string())?,
            }
            checkpoints::finish_mutation(context, &mut mutation, &file.path)
                .map_err(|error| format!("CHECKPOINT_FATAL: {error}"))?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => applied.push(file.relative.clone()),
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    (applied, failure)
}

/// What a task that continues an earlier one starts from.
pub struct Continuation {
    pub task_id: String,
    /// The workspace root the earlier task copied, which the new child copies too.
    pub source: PathBuf,
    pub report: String,
    pub changes: Vec<SavedChange>,
}

/// Put an earlier task's saved changes into a new child's worktree, which is a copy of the parent
/// workspace, and return the files they touched. A file that already has the result is left alone,
/// so a result the parent applied before continuing is fine; one that has neither version is a
/// conflict, because writing it would silently drop what changed since.
pub(crate) fn carry_over(tree: &Path, changes: &[SavedChange]) -> Result<Vec<PathBuf>, String> {
    let mut touched = Vec::with_capacity(changes.len());
    for change in changes {
        paths::reject_git_metadata(&change.path)?;
        let path = resolve_recorded(tree, &change.path)?;
        let current = read_current(&path)?;
        if current != change.after {
            if current != change.before {
                return Err(format!(
                    "{} changed since the earlier task recorded it",
                    change.path
                ));
            }
            match &change.after {
                Some(bytes) => {
                    make_parents(&path)?;
                    let stage = files::stage(&path, bytes, None)?;
                    files::install(&stage, &path, current.is_none())?;
                }
                None => std::fs::remove_file(&path).map_err(|e| e.to_string())?,
            }
        }
        touched.push(path);
    }
    Ok(touched)
}

/// The `apply_task_result` tool's prepared writes: consumed once, by the approved call, inside a
/// root turn that already holds the workspace.
pub struct PreparedApply {
    task_id: String,
    files: Vec<Planned>,
    summary: Value,
    /// For a merge: where its record is and the record, marked applied once every file is in.
    merge: Option<(PathBuf, Value)>,
}

impl PreparedApply {
    pub(crate) fn summary(&self) -> Value {
        self.summary.clone()
    }
}

/// Run the approved writes. A failure part-way leaves the written files in the ledger.
pub(crate) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    prepared: PreparedApply,
) -> Result<Value, String> {
    let mutation = context
        .checkpoint
        .as_ref()
        .ok_or("Checkpoint context is missing; the apply was not started")?;
    let (applied, failure) = write(&prepared.files, mutation, roots).await;
    match failure {
        Some(error) if error.starts_with("CHECKPOINT_FATAL:") => Err(error),
        Some(error) => Err(format!(
            "The apply stopped after {} file(s): {error} Files already written can be restored from the file checkpoints; inspect the workspace before continuing.",
            applied.len()
        )),
        None => match prepared.merge {
            // The files are in, so the merge is done even when its record cannot say so: the
            // result names that, and the next merge replaces the record.
            Some((path, mut record)) => {
                record["state"] = json!("applied");
                record["appliedAt"] = json!(crate::time::iso_now());
                let saved = super::merge::save(&path, &record);
                Ok(json!({"status":"applied","mergeId":prepared.task_id,"files":applied,"recordError":saved.err()}))
            }
            None => Ok(json!({"status":"applied","taskId":prepared.task_id,"files":applied})),
        },
    }
}

impl NativeRuntime {
    /// A finished task of any run of this chat, with its verified saved changes.
    pub(super) fn saved_task(
        &self,
        cwd: &str,
        session: &str,
        task_id: &str,
    ) -> Result<(Value, WorktreeIntent, Vec<SavedChange>), String> {
        let records = self.store.read(cwd, session)?;
        let (run, task) = records
            .iter()
            .rev()
            .find(|record| {
                record["event"]["type"] == "delegation_task_updated"
                    && record["event"]["task"]["taskId"] == task_id
            })
            .and_then(|record| {
                Some((
                    record["runId"].as_str()?.to_owned(),
                    record["event"]["task"].clone(),
                ))
            })
            .ok_or("This task does not belong to this conversation")?;
        if !super::delegation::terminal(task["status"].as_str().unwrap_or("")) {
            return Err("This task has not finished. Call wait_for_tasks first.".into());
        }
        if task["status"] == "uncertain" || task["result"]["inspectionRequired"] == true {
            return Err(
                "This task's outcome needs inspection by the user; its changes cannot be used."
                    .into(),
            );
        }
        if task["workspace"].is_null() && task["readOnly"] == true {
            return Err("This read-only task ran in the chat's own folders and saved no changes. To say more to it, use follow_up_task.".into());
        }
        if task["result"]["changes"]["state"] != "ready" {
            return Err("This task has no verified saved changes.".into());
        }
        let child = task["childSessionId"]
            .as_str()
            .ok_or("Native child identity invalid")?;
        let intent = self
            .native_task_worktree_intent(cwd, session, &run, task_id, child)?
            .ok_or("This task ran before retained worktrees and has no saved changes.")?;
        let page = self.worktrees.changes_page(&intent, 0)?;
        if page["changes"]["manifestSha256"] != task["result"]["changes"]["manifestSha256"] {
            return Err("Saved changes differ from the terminal task receipt".into());
        }
        let changes = self.worktrees.saved_changes(&intent)?;
        Ok((task, intent, changes))
    }

    /// `delegate_task` with `continue_from`: what the new child starts from. Refused now, while no
    /// child has been spent, when the parent workspace no longer fits those changes.
    pub(crate) fn prepare_continuation(
        &self,
        cwd: &str,
        session: &str,
        task_id: &str,
        roots: &[PathBuf],
    ) -> Result<Continuation, String> {
        let (task, intent, changes) = self.saved_task(cwd, session, task_id)?;
        let source = PathBuf::from(&intent.source_cwd);
        if !roots.contains(&source) {
            return Err(
                "The earlier task's source project is not one of this chat's workspace roots"
                    .into(),
            );
        }
        let mut conflicts = Vec::new();
        for change in &changes {
            let current =
                resolve_recorded(&source, &change.path).and_then(|path| read_current(&path));
            let reason = match (&change.error, current) {
                (Some(error), _) => Some(error.clone()),
                (None, Err(error)) => Some(error),
                (None, Ok(current)) => (current != change.before && current != change.after)
                    .then(|| "This file changed since the earlier task recorded it".to_owned()),
            };
            if let Some(reason) = reason {
                conflicts.push(json!({"path":change.path,"reason":reason}));
            }
        }
        if !conflicts.is_empty() {
            return Err(format!(
                "The task cannot continue from these changes because of these conflicts: {}. Start a new task on the current files instead.",
                Value::Array(conflicts)
            ));
        }
        Ok(Continuation {
            task_id: task_id.into(),
            source,
            report: task["result"]["text"].as_str().unwrap_or_default().into(),
            changes,
        })
    }

    /// `apply_task_result`: the exact writes its approval shows, for a task of any run of this
    /// chat. `None` when the task's changes are already in the workspace or it recorded none.
    pub(crate) fn prepare_task_apply(
        &self,
        cwd: &str,
        session: &str,
        task_id: &str,
        roots: &[PathBuf],
    ) -> Result<Option<PreparedApply>, String> {
        self.checkpoints.check_admission(roots)?;
        let (task, intent, changes) = self.saved_task(cwd, session, task_id)?;
        if changes.is_empty() {
            return Ok(None);
        }
        let child = task["childSessionId"]
            .as_str()
            .ok_or("Native child identity invalid")?;
        let (files, shown, conflicts) = plan(&intent, roots, &self.data_dir, changes)?;
        if !conflicts.is_empty() {
            return Err(format!(
                "The task's changes were not applied because of these conflicts: {}. Resolve them, or have another task redo the work on the current files.",
                Value::Array(conflicts)
            ));
        }
        if files.is_empty() {
            return Ok(None);
        }
        let (shown, omitted, hardlinked) = card_files(shown, &files);
        Ok(Some(PreparedApply {
            task_id: task_id.into(),
            summary: json!({
                "tool":"apply_task_result",
                "taskId":task_id,
                "title":task["title"],
                "childSessionId":child,
                "sourceCwd":intent.source_cwd,
                "files":shown,
                "textOmitted":omitted,
                "hardlinked":hardlinked,
            }),
            files,
            merge: None,
        }))
    }

    /// `apply_task_result` with `merge_id`: the merge worktree as it is now, planned and shown
    /// like one task's result. A merge that holds nothing for the project is done here, since
    /// bringing it in writes nothing: `None`.
    pub(crate) async fn prepare_merge_apply(
        &self,
        cwd: &str,
        session: &str,
        merge_id: &str,
        roots: &[PathBuf],
        cancel: &Arc<AtomicBool>,
    ) -> Result<Option<PreparedApply>, String> {
        self.checkpoints.check_admission(roots)?;
        let (path, mut record, intent, changes) =
            self.captured_merge(cwd, session, merge_id, cancel).await?;
        let (files, shown, conflicts) = plan(&intent, roots, &self.data_dir, changes)?;
        if !conflicts.is_empty() {
            return Err(format!(
                "The merge was not applied because of these conflicts: {}. A project file that changed since the merge began conflicts: bring that change into the merge worktree too, or merge the tasks again.",
                Value::Array(conflicts)
            ));
        }
        if files.is_empty() {
            record["state"] = json!("applied");
            record["appliedAt"] = json!(crate::time::iso_now());
            super::merge::save(&path, &record)?;
            return Ok(None);
        }
        let (shown, omitted, hardlinked) = card_files(shown, &files);
        let tasks = record["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|task| json!({"taskId":task["taskId"],"title":task["title"]}))
            .collect::<Vec<_>>();
        Ok(Some(PreparedApply {
            task_id: merge_id.into(),
            summary: json!({
                "tool":"apply_task_result",
                "mergeId":merge_id,
                "tasks":tasks,
                "worktree":record["tree"],
                "sourceCwd":intent.source_cwd,
                "files":shown,
                "textOmitted":omitted,
                "hardlinked":hardlinked,
            }),
            files,
            merge: Some((path, record)),
        }))
    }

    /// `PREVIEW_NATIVE_TASK_APPLY`: the exact diff the confirmation would write, or the per-file
    /// conflicts that prevent it. Nothing is written here.
    pub(crate) fn preview_task_apply(
        &self,
        intent: &WorktreeIntent,
        cwd: &str,
        session: &str,
        task_id: &str,
        roots: &[PathBuf],
    ) -> Result<Value, String> {
        self.checkpoints.check_admission(roots)?;
        let changes = self.worktrees.saved_changes(intent)?;
        preview(self, intent, cwd, session, task_id, roots, changes)
    }

    /// `APPLY_NATIVE_TASK_RESULT`: the one confirmed write.
    pub(crate) async fn apply_task_result(
        &self,
        cwd: &str,
        session: &str,
        task_id: &str,
        roots: &[PathBuf],
        id: &str,
    ) -> Result<Value, String> {
        apply(self, cwd, session, task_id, roots, id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> SavedChange {
        SavedChange {
            path: path.into(),
            change: "modified".into(),
            before: before.map(|text| text.as_bytes().to_vec()),
            after: after.map(|text| text.as_bytes().to_vec()),
            error: None,
        }
    }

    #[test]
    fn carrying_over_writes_new_changed_and_deleted_files_and_skips_what_is_already_there() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path();
        std::fs::write(tree.join("changed.txt"), "old").unwrap();
        std::fs::write(tree.join("deleted.txt"), "gone").unwrap();
        std::fs::write(tree.join("applied.txt"), "new").unwrap();
        let touched = carry_over(
            tree,
            &[
                change("changed.txt", Some("old"), Some("new")),
                change("deleted.txt", Some("gone"), None),
                change("applied.txt", Some("old"), Some("new")),
                change("deep/er/added.txt", None, Some("added")),
            ],
        )
        .unwrap();
        assert_eq!(touched.len(), 4);
        let read = |path: &str| std::fs::read_to_string(tree.join(path)).unwrap();
        assert_eq!(read("changed.txt"), "new");
        assert_eq!(read("applied.txt"), "new");
        assert_eq!(read("deep/er/added.txt"), "added");
        assert!(!tree.join("deleted.txt").exists());
    }

    #[test]
    fn a_recorded_path_may_be_in_folders_that_do_not_exist_yet_but_stays_in_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = paths::canonical_roots(&[dir.path().to_path_buf()])
            .unwrap()
            .remove(0);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let resolved = resolve_recorded(&root, "src/new/deep/file.txt").unwrap();
        assert_eq!(
            resolved,
            root.join("src").join("new").join("deep").join("file.txt")
        );
        assert_eq!(
            revalidate_recorded(std::slice::from_ref(&root), &resolved).unwrap(),
            resolved
        );
        assert!(resolve_recorded(&root, "new/../../outside.txt").is_err());
        assert!(resolve_recorded(&root, "../outside.txt").is_err());
        assert!(revalidate_recorded(&[root.join("src")], &root.join("other.txt")).is_err());
    }

    #[tokio::test]
    async fn applying_a_new_file_makes_the_folders_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let root = paths::canonical_roots(&[dir.path().to_path_buf()])
            .unwrap()
            .remove(0);
        let journal = tempfile::tempdir().unwrap();
        let path = root.join("new").join("deep").join("file.txt");
        let planned = [Planned {
            path: path.clone(),
            relative: "new/deep/file.txt".into(),
            before: None,
            after: Some(b"made".to_vec()),
        }];
        let context = MutationContext {
            dir: journal.path().to_path_buf(),
            session_id: "session".into(),
            run_id: "run".into(),
            tool_call_id: "call".into(),
            turn_seq: 1,
            intent_seq: 1,
        };
        let (applied, failure) = write(&planned, &context, std::slice::from_ref(&root)).await;
        assert_eq!(failure, None);
        assert_eq!(applied, ["new/deep/file.txt"]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "made");
    }

    #[test]
    fn carrying_over_refuses_a_file_that_has_neither_version_and_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("file.txt"), "someone else's").unwrap();
        let error =
            carry_over(dir.path(), &[change("file.txt", Some("old"), Some("new"))]).unwrap_err();
        assert!(error.contains("file.txt"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "someone else's"
        );
        assert!(carry_over(dir.path(), &[change(".git/config", None, Some("x"))]).is_err());
    }
}
