//! `apply_patch`: exact edits across several files, answered on one approval card.
//!
//! The whole patch is checked before an action exists, so a patch with one wrong edit asks nothing
//! and writes nothing. After the approval every file goes through `files::execute`, the path
//! `edit_file` writes through, so each one is durably intended, installed atomically and restorable
//! on its own. The files are not one transaction: a write that fails stops the patch, and the
//! result names exactly which files were written.
use super::{files, paths, uncertain_error, ToolContext};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const MAX_EDITS: usize = 64;
/// The before and after text one card may carry. The card shows every diff, so a larger patch is
/// refused instead of being approved unseen.
const MAX_CARD_TEXT: usize = 4 * 1024 * 1024;
/// The bytes of changed lines a whole patch's result shows, shared by its edited files.
const PATCH_SNIPPETS: usize = 6 * 1024;

pub(super) struct PreparedPatch {
    files: Vec<files::PreparedFile>,
}

impl PreparedPatch {
    pub(super) fn summary(&self) -> Value {
        let hardlinked = self
            .files
            .iter()
            .any(|file| crate::native::has_multiple_links(&file.path().to_string_lossy()));
        json!({
            "tool": "apply_patch",
            "files": self.files.iter().map(files::PreparedFile::summary).collect::<Vec<_>>(),
            "hardlinked": hardlinked,
        })
    }
}

/// One spelling for one file. An existing path is already canonical; a new one keeps the model's
/// spelling, which these systems compare without case.
fn path_key(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

fn check_shape(entry: &Value) -> Result<(&str, bool), String> {
    let object = entry.as_object().ok_or("each edit must be an object")?;
    if let Some(key) = object.keys().find(|key| {
        !matches!(
            key.as_str(),
            "path" | "old_string" | "new_string" | "content"
        )
    }) {
        return Err(format!(
            "Unknown argument `{key}`. An edit takes path with old_string and new_string, or path with content."
        ));
    }
    let path = entry["path"].as_str().ok_or("path must be a string")?;
    let write = object.contains_key("content");
    let edit = object.contains_key("old_string") || object.contains_key("new_string");
    if write == edit {
        return Err(
            "An edit takes old_string and new_string to replace text, or content to write the whole file; not both."
                .into(),
        );
    }
    // A card with Git metadata in it could not take the same care as the one-file tools, which
    // always ask for that path. There is no reason to patch it among other files.
    if path
        .split(['/', '\\'])
        .any(|part| part.eq_ignore_ascii_case(".git"))
    {
        return Err("apply_patch does not write Git metadata.".into());
    }
    Ok((path, write))
}

/// The one-file error text, without the advice that belongs to the one-file tool.
fn patch_error(error: String) -> String {
    error.replace(", or set replace_all to true to replace every match", "")
}

pub(super) fn prepare(
    context: &ToolContext,
    roots: &[PathBuf],
    args: &Value,
) -> Result<PreparedPatch, String> {
    context.check_cancelled()?;
    let entries = args
        .get("edits")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .ok_or("edits must be a list of at least one edit")?;
    if entries.len() > MAX_EDITS {
        return Err(format!(
            "A patch holds at most {MAX_EDITS} edits; this one has {}. Split the change. No file was written.",
            entries.len()
        ));
    }
    let mut prepared: Vec<files::PreparedFile> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut failed: HashSet<String> = HashSet::new();
    let mut problems = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let number = index + 1;
        let (path, write) = match check_shape(entry) {
            Ok(shape) => shape,
            Err(problem) => {
                problems.push(format!("edit {number}: {problem}"));
                continue;
            }
        };
        let key = match paths::resolve(roots, path, true) {
            // The spelling the model sent is checked above; the resolved path also catches a
            // short name such as `GIT~1`, which reaches `.git` on a volume that has short names.
            Ok(resolved) if paths::is_git_metadata(&resolved) => {
                problems.push(format!(
                    "edit {number}: apply_patch does not write Git metadata."
                ));
                continue;
            }
            Ok(resolved) => path_key(&resolved),
            Err(error) => {
                let problem = paths::missing_hint(roots, path).unwrap_or(error);
                problems.push(format!("{path}: {problem}"));
                continue;
            }
        };
        // Its first problem is on the list already, and what follows it depends on that edit.
        if failed.contains(&key) {
            continue;
        }
        let outcome = match known.get(&key) {
            Some(&at) if write || !prepared[at].is_edit() => Err("This path appears twice, and a whole-file write cannot be combined with another edit of the same file.".to_owned()),
            Some(&at) => match (entry["old_string"].as_str(), entry["new_string"].as_str()) {
                (Some(old), Some(new)) => prepared[at].replace_next(old, new),
                _ => Err("old_string and new_string must be strings".to_owned()),
            },
            None => {
                let name = if write { "write_file" } else { "edit_file" };
                files::prepare(context, roots, name, entry).map(|file| {
                    known.insert(key.clone(), prepared.len());
                    prepared.push(file);
                })
            }
        };
        if let Err(problem) = outcome {
            failed.insert(key);
            problems.push(format!("{path}: {}", patch_error(problem)));
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "No file was written and nothing was asked. Fix these and send the whole patch again:\n{}",
            problems.join("\n")
        ));
    }
    let text = prepared
        .iter()
        .map(files::PreparedFile::text_len)
        .sum::<usize>();
    if text > MAX_CARD_TEXT {
        return Err(format!(
            "This patch carries {text} bytes of text, over the {MAX_CARD_TEXT} one approval can show. Split the change. No file was written."
        ));
    }
    Ok(PreparedPatch { files: prepared })
}

fn listed(paths: &[PathBuf]) -> String {
    if paths.is_empty() {
        return "none".to_owned();
    }
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    patch: PreparedPatch,
) -> Result<Value, String> {
    // The answer can come long after the card appeared. A file that moved while it was open stops
    // the patch here, with nothing written, not halfway through.
    for file in &patch.files {
        file.check_current(roots)
            .map_err(|error| format!("{}: {error} No file was written.", file.path().display()))?;
    }
    write_all(context, roots, patch.files).await
}

async fn write_all(
    context: &ToolContext,
    roots: &[PathBuf],
    files: Vec<files::PreparedFile>,
) -> Result<Value, String> {
    let mut written: Vec<PathBuf> = Vec::new();
    let mut results = Vec::new();
    // The files' changed lines share what one edit may show and a little more, at least 512
    // bytes each, so a long patch's result stays readable.
    let edits = files.iter().filter(|file| file.is_edit()).count().max(1);
    let snippet_budget = (PATCH_SNIPPETS / edits).clamp(512, super::edit_snippet::MAX_BYTES);
    let mut remaining = files.into_iter();
    while let Some(file) = remaining.next() {
        let path = file.path().to_path_buf();
        match files::execute(context, roots, file, snippet_budget).await {
            Ok(result) => {
                if let (Some(mutation), Some(emit)) = (
                    result["checkpointMutationId"].as_str(),
                    &context.journal_emitter,
                ) {
                    emit(json!({"type":"checkpoint_recorded","checkpointId":context.run_id,"mutationId":mutation,"toolCallId":context.tool_call_id}))
                        .map_err(|error| format!("CHECKPOINT_FATAL: {error}"))?;
                }
                written.push(path);
                results.push(result);
            }
            Err(error) => {
                let not_written = std::iter::once(path.clone())
                    .chain(remaining.map(|file| file.path().to_path_buf()))
                    .collect::<Vec<_>>();
                // The ledger cannot vouch for this file, and the turn reports it as it does for
                // one `edit_file`: the prefix stays first.
                if uncertain_error(&error) {
                    return Err(format!(
                        "{error} This happened in apply_patch at {}; its state is unknown. Written before it: {}.",
                        path.display(),
                        listed(&written)
                    ));
                }
                let report = format!(
                    "apply_patch stopped at {}: {error} Written: {}. Not written: {}.",
                    path.display(),
                    listed(&written),
                    listed(&not_written),
                );
                if written.is_empty() {
                    return Err(report);
                }
                return Ok(json!({
                    "error": format!("{report} The written files can be restored from the file checkpoints; inspect them before continuing."),
                    "written": written,
                    "notWritten": not_written,
                    "inspectionRequired": true,
                }));
            }
        }
    }
    Ok(json!({"status":"applied","files":results}))
}

/// Every file on a patch's card, for what the runtime checks per file before it asks.
pub(crate) fn targets(preview: &Value) -> Vec<&str> {
    preview["files"]
        .as_array()
        .map(|files| {
            files
                .iter()
                .filter_map(|file| file["path"].as_str())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{PreparedTool, ToolContext, ToolExecutor};
    use serde_json::{json, Value};
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    fn context(root: &Path) -> ToolContext {
        ToolContext {
            roots: vec![root.canonicalize().unwrap()],
            isolated_worktree: false,
            session_id: "session".into(),
            run_id: "run".into(),
            tool_call_id: "call".into(),
            plan_mode: false,
            cancelled: Arc::new(AtomicBool::new(false)),
            output_dir: root.join("output"),
            credential_env: None,
            command_env: vec![],
            toolchain_home: None,
            skills_dir: root.join("skills"),
            data_dir: None,
            touched_dirs: Arc::new(Mutex::new(HashSet::new())),
            read_files: None,
            checkpoint: None,
            processes: None,
            journal_emitter: None,
            on_process_change: None,
            web_search: None,
            code_search: None,
            force_card: false,
            formatter: None,
            command_sandbox: true,
        }
    }

    async fn prepare(context: &ToolContext, edits: Value) -> Result<PreparedTool, String> {
        ToolExecutor::new()
            .prepare(context, "apply_patch", &json!({ "edits": edits }))
            .await
    }

    fn action(prepared: Result<PreparedTool, String>) -> super::super::PreparedAction {
        match prepared.unwrap() {
            PreparedTool::Action(action) => *action,
            PreparedTool::ReadOnly(_) => panic!("a patch is an action"),
        }
    }

    #[tokio::test]
    async fn a_patch_with_one_wrong_edit_writes_nothing_and_names_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "same\nsame\n").unwrap();
        std::fs::write(dir.path().join("c.txt"), "three\n").unwrap();
        let context = context(dir.path());
        let error = prepare(
            &context,
            json!([
                {"path":"a.txt","old_string":"one","new_string":"1"},
                {"path":"b.txt","old_string":"same","new_string":"new"},
                {"path":"c.txt","old_string":"absent","new_string":"new"},
            ]),
        )
        .await
        .err()
        .unwrap();
        assert!(error.contains("No file was written"), "{error}");
        assert!(
            error.contains("b.txt: old_string matches 2 times"),
            "{error}"
        );
        assert!(error.contains("c.txt: old_string was not found"), "{error}");
        assert!(!error.contains("a.txt:"), "{error}");
        // A patch replaces one match at a time, so the one-file tool's advice would mislead.
        assert!(!error.contains("replace_all"), "{error}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "one\ntwo\n"
        );
    }

    #[tokio::test]
    async fn one_card_lists_every_file_and_the_writes_land_in_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\r\ntwo\r\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "keep\n").unwrap();
        let context = context(dir.path());
        let action = action(
            prepare(
                &context,
                json!([
                    {"path":"a.txt","old_string":"one\n","new_string":"1\n"},
                    {"path":"a.txt","old_string":"two","new_string":"2"},
                    {"path":"new.txt","content":"fresh\n"},
                    {"path":"b.txt","old_string":"keep","new_string":"kept"},
                ]),
            )
            .await,
        );
        let summary = action.summary();
        assert_eq!(summary["tool"], "apply_patch");
        let files = summary["files"].as_array().unwrap();
        assert_eq!(files.len(), 3, "one row per file, not per edit");
        assert_eq!(files[0]["before"], "one\r\ntwo\r\n");
        assert_eq!(
            files[0]["after"], "1\r\n2\r\n",
            "the file's newlines are kept"
        );
        assert_eq!(files[1]["createsFile"], true);
        assert_eq!(super::targets(&summary).len(), 3);
        // Prepared, not written.
        assert!(!dir.path().join("new.txt").exists());
        let result = ToolExecutor::new().execute(&context, action).await.unwrap();
        assert_eq!(result["status"], "applied");
        assert_eq!(result["files"].as_array().unwrap().len(), 3);
        assert_eq!(
            std::fs::read(dir.path().join("a.txt")).unwrap(),
            b"1\r\n2\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("new.txt")).unwrap(),
            "fresh\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
            "kept\n"
        );
    }

    #[tokio::test]
    async fn a_file_that_moved_under_the_card_stops_it_before_the_first_write() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "two\n").unwrap();
        let context = context(dir.path());
        let action = action(
            prepare(
                &context,
                json!([
                    {"path":"a.txt","old_string":"one","new_string":"1"},
                    {"path":"b.txt","old_string":"two","new_string":"2"},
                ]),
            )
            .await,
        );
        std::fs::write(dir.path().join("b.txt"), "someone else\n").unwrap();
        let error = ToolExecutor::new()
            .execute(&context, action)
            .await
            .err()
            .unwrap();
        assert!(error.contains("b.txt"), "{error}");
        assert!(error.contains("No file was written"), "{error}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "one\n"
        );
    }

    #[tokio::test]
    async fn a_write_that_fails_midway_says_exactly_what_was_written() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [("a.txt", "one\n"), ("b.txt", "two\n"), ("c.txt", "three\n")] {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let context = context(dir.path());
        let roots = super::super::paths::canonical_roots(&context.roots).unwrap();
        let args = json!({"edits":[
            {"path":"a.txt","old_string":"one","new_string":"1"},
            {"path":"b.txt","old_string":"two","new_string":"2"},
            {"path":"c.txt","old_string":"three","new_string":"3"},
        ]});
        let patch = super::prepare(&context, &roots, &args).unwrap();
        // Past the check of all files, so the second file's own check at its write meets this.
        std::fs::write(dir.path().join("b.txt"), "someone else\n").unwrap();
        let result = super::write_all(&context, &roots, patch.files)
            .await
            .unwrap();
        assert_eq!(result["inspectionRequired"], true);
        let error = result["error"].as_str().unwrap();
        assert!(error.contains("stopped at"), "{error}");
        assert_eq!(result["written"].as_array().unwrap().len(), 1);
        assert_eq!(result["notWritten"].as_array().unwrap().len(), 2);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "1\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("c.txt")).unwrap(),
            "three\n"
        );
    }

    #[tokio::test]
    async fn plan_mode_git_metadata_and_mixed_paths_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        let mut plan = context(dir.path());
        plan.plan_mode = true;
        let error = prepare(&plan, json!([{"path":"a.txt","content":"x"}]))
            .await
            .err()
            .unwrap();
        assert!(error.contains("Plan mode"), "{error}");
        let context = context(dir.path());
        let error = prepare(&context, json!([{"path":".git/config","content":"x"}]))
            .await
            .err()
            .unwrap();
        assert!(error.contains("Git metadata"), "{error}");
        // B3: on a volume with short names, `GIT~1` reaches `.git` and passed the spelling check.
        std::fs::create_dir_all(dir.path().join(".git").join("hooks")).unwrap();
        if dir.path().join("GIT~1").exists() {
            let error = prepare(
                &context,
                json!([{"path":"GIT~1/hooks/pre-commit","content":"x"}]),
            )
            .await
            .err()
            .unwrap();
            assert!(error.contains("Git metadata"), "{error}");
            assert!(!dir.path().join(".git/hooks/pre-commit").exists());
        } else {
            println!("no short names on this volume: the GIT~1 case was not run");
        }
        let error = prepare(
            &context,
            json!([
                {"path":"a.txt","content":"whole"},
                {"path":"a.txt","old_string":"whole","new_string":"part"},
            ]),
        )
        .await
        .err()
        .unwrap();
        assert!(error.contains("cannot be combined"), "{error}");
        let error = prepare(&context, json!([{"path":"a.txt"}]))
            .await
            .err()
            .unwrap();
        assert!(error.contains("old_string and new_string"), "{error}");
        let error = prepare(&context, json!([])).await.err().unwrap();
        assert!(error.contains("at least one"), "{error}");
    }
}
