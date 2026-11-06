//! Reverting one recorded native edit from the review sheet.
//!
//! Only a file the agent itself edited is offered, only while its current bytes still equal the
//! edit's recorded result, and only while each recorded edit started where the one before it ended
//! (the continuity a checkpoint preview checks): a write outside the agent between two of its edits
//! would otherwise be undone with them. Anything else says why and offers nothing. A revert writes
//! through the same checkpoint ledger as `edit_file`, records a `native_apply` event in the
//! conversation journal, and can therefore be restored like any other native edit.
use super::{
    checkpoints::{self, MutationContext},
    tools::{files, paths},
    NativeRuntime,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

const PREVIEW_TTL: Duration = Duration::from_secs(300);
const MAX_HUNKS: usize = 2000;
const MAX_LCS_CELLS: usize = 4_000_000;
/// Why a file whose recorded edits something else wrote between is not offered: going back to the
/// bytes before the first edit would also undo that write.
const BROKEN_CHAIN: &str = "The file was changed outside the agent between its edits, so reverting them would also undo that change. It is not reverted here.";

#[derive(Clone)]
pub(crate) struct Hunk {
    after_start: usize,
    before_start: usize,
    before: Vec<String>,
    after: Vec<String>,
}

pub(crate) struct RevertPreview {
    id: String,
    session: String,
    roots: Vec<PathBuf>,
    path: PathBuf,
    relative: String,
    before_bytes: Option<Vec<u8>>,
    after: Option<String>,
    deleted: bool,
    encoding: files::Encoding,
    hunks: Vec<Hunk>,
    expires: Instant,
}

#[derive(Default)]
pub(crate) struct Reverts(Mutex<HashMap<String, RevertPreview>>);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn lines(text: &str) -> Vec<String> {
    // Split inclusively, so every line keeps its own `\n`/`\r\n` (or lacks one at the end).
    // Selecting all hunks then reproduces `before` byte for byte, including its final newline.
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').map(str::to_owned).collect()
}

fn join(rows: &[String]) -> String {
    rows.concat()
}

/// The line differences between two texts, as one hunk per run of removed and added lines. Shared
/// prefix and suffix are trimmed first; a pair too large for the bounded table becomes one hunk, so
/// the answer stays honest and the memory stays bounded.
pub(crate) fn hunks(before: &str, after: &str) -> Vec<Hunk> {
    let a = lines(before);
    let b = lines(after);
    let mut start = 0;
    while start < a.len() && start < b.len() && a[start] == b[start] {
        start += 1;
    }
    let mut end_a = a.len();
    let mut end_b = b.len();
    while end_a > start && end_b > start && a[end_a - 1] == b[end_b - 1] {
        end_a -= 1;
        end_b -= 1;
    }
    let left = &a[start..end_a];
    let right = &b[start..end_b];
    if left.is_empty() && right.is_empty() {
        return Vec::new();
    }
    if left.len().saturating_mul(right.len()) > MAX_LCS_CELLS {
        return vec![Hunk {
            before_start: start,
            after_start: start,
            before: left.to_vec(),
            after: right.to_vec(),
        }];
    }
    // Longest common subsequence table over the trimmed middle.
    let (n, m) = (left.len(), right.len());
    let mut table = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for (i, left_line) in left.iter().enumerate().rev() {
        for (j, right_line) in right.iter().enumerate().rev() {
            table[at(i, j)] = if left_line == right_line {
                table[at(i + 1, j + 1)] + 1
            } else {
                table[at(i + 1, j)].max(table[at(i, j + 1)])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut pending = Hunk {
        before_start: start,
        after_start: start,
        before: Vec::new(),
        after: Vec::new(),
    };
    while i < n || j < m {
        if i < n && j < m && left[i] == right[j] {
            if !pending.before.is_empty() || !pending.after.is_empty() {
                out.push(std::mem::replace(
                    &mut pending,
                    Hunk {
                        before_start: start + i,
                        after_start: start + j,
                        before: Vec::new(),
                        after: Vec::new(),
                    },
                ));
            }
            i += 1;
            j += 1;
            pending.before_start = start + i;
            pending.after_start = start + j;
        } else if j >= m || (i < n && table[at(i + 1, j)] >= table[at(i, j + 1)]) {
            pending.before.push(left[i].clone());
            i += 1;
        } else {
            pending.after.push(right[j].clone());
            j += 1;
        }
        if out.len() > MAX_HUNKS {
            return vec![Hunk {
                before_start: start,
                after_start: start,
                before: left.to_vec(),
                after: right.to_vec(),
            }];
        }
    }
    if !pending.before.is_empty() || !pending.after.is_empty() {
        out.push(pending);
    }
    out
}

/// How many lines [after] adds to and removes from [before], counted the way the hunks see them.
pub(crate) fn line_counts(before: &str, after: &str) -> (usize, usize) {
    hunks(before, after)
        .iter()
        .fold((0, 0), |(added, removed), hunk| {
            (added + hunk.after.len(), removed + hunk.before.len())
        })
}

/// Rebuild the target text by restoring the selected hunks into the recorded result.
pub(crate) fn apply_hunks(after: &str, hunks: &[Hunk], selected: &[usize]) -> String {
    let rows = lines(after);
    let mut out = Vec::with_capacity(rows.len());
    let mut cursor = 0;
    for (index, hunk) in hunks.iter().enumerate() {
        let start = hunk.after_start.min(rows.len());
        out.extend_from_slice(&rows[cursor..start]);
        if selected.contains(&index) {
            out.extend_from_slice(&hunk.before);
        } else {
            out.extend_from_slice(&hunk.after);
        }
        cursor = (start + hunk.after.len()).min(rows.len());
    }
    out.extend_from_slice(&rows[cursor..]);
    join(&out)
}

fn step_summary(change: &Hunk) -> Value {
    json!({
        "beforeStart": change.before_start,
        "afterStart": change.after_start,
        "beforeLines": change.before,
        "afterLines": change.after,
    })
}

pub(crate) fn preview(
    runtime: &NativeRuntime,
    cwd: &str,
    session: &str,
    roots: &[PathBuf],
    raw: &str,
) -> Result<Value, String> {
    let path = paths::resolve(roots, raw, true)?;
    paths::revalidate(roots, &path, true)?;
    let relative = path
        .strip_prefix(
            roots
                .iter()
                .find(|root| path.starts_with(*root))
                .ok_or("The file is outside the workspace")?,
        )
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .replace('\\', "/");
    let chain = runtime
        .checkpoints
        .recorded_chain(runtime, cwd, session, roots, &path)?;
    let (before, after, current) = (chain.before, chain.after, chain.current);
    let unchanged = |reason: &str| {
        Ok(json!({
            "path":relative,
            "canRevert":false,
            "reason":reason,
            "hunks":[],
        }))
    };
    if chain.broken {
        return unchanged(BROKEN_CHAIN);
    }
    if current != after {
        return unchanged(
            "The file changed since the agent edited it, so it is not reverted here.",
        );
    }
    let (after_text, encoding) = match after.as_deref() {
        Some(bytes) => files::decode(bytes)?,
        // A deletion's "recorded result" is the absence of the file; restoring it is a revert too.
        None => (String::new(), files::Encoding::Utf8),
    };
    let before_text = before
        .as_deref()
        .map(|bytes| files::decode(bytes).map(|decoded| decoded.0))
        .transpose()?
        .unwrap_or_default();
    let found = if after.is_some() {
        hunks(&before_text, &after_text)
    } else {
        Vec::new()
    };
    let id = uuid::Uuid::new_v4().to_string();
    let mut previews = lock(&runtime.task_reverts.0);
    previews.retain(|_, preview| preview.expires > Instant::now());
    if previews.len() >= 16 {
        return Err("Too many revert previews are waiting; close an older one".into());
    }
    previews.insert(
        id.clone(),
        RevertPreview {
            id: id.clone(),
            session: session.into(),
            roots: roots.to_vec(),
            path: path.clone(),
            relative: relative.clone(),
            before_bytes: before,
            after: after.is_some().then_some(after_text),
            deleted: after.is_none(),
            encoding,
            hunks: found.clone(),
            expires: Instant::now() + PREVIEW_TTL,
        },
    );
    Ok(json!({
        "previewId":id,
        "path":relative,
        "canRevert":true,
        "fileLevel":true,
        "hunks":found.iter().map(step_summary).collect::<Vec<_>>(),
        "expiresAt": crate::time::iso_from_millis(crate::time::now_millis() + 300_000),
    }))
}

pub(crate) async fn apply(
    runtime: &NativeRuntime,
    cwd: &str,
    session: &str,
    roots: &[PathBuf],
    id: &str,
    selected: Vec<usize>,
) -> Result<Value, String> {
    let preview = lock(&runtime.task_reverts.0)
        .remove(id)
        .ok_or("This revert preview is expired, stale or already used")?;
    if preview.id != id
        || preview.session != session
        || preview.roots != roots
        || preview.expires <= Instant::now()
    {
        return Err("This revert preview is stale; request a fresh one".into());
    }
    if selected.iter().any(|index| *index >= preview.hunks.len()) {
        return Err("The selected hunk does not exist".into());
    }
    if !runtime.store.exists(cwd, session) {
        return Err("Native conversation not found".into());
    }
    let after = preview.after.clone();
    let chain = runtime
        .checkpoints
        .recorded_chain(runtime, cwd, session, roots, &preview.path)?;
    if chain.broken {
        return Err(format!("{BROKEN_CHAIN} Nothing was reverted."));
    }
    let current = chain.current;
    let current_matches = if preview.deleted {
        current.is_none()
    } else {
        current == after.as_deref().map(|text| encode(text, preview.encoding))
    };
    if !current_matches {
        return Err("The file changed since the preview; nothing was reverted".into());
    }
    let file_level = selected.is_empty();
    if !file_level && preview.deleted {
        return Err("A deleted file can only be restored as a whole".into());
    }
    let before_text = preview
        .before_bytes
        .as_deref()
        .map(|bytes| files::decode(bytes).map(|(text, _)| text))
        .transpose()?;
    let target = if file_level {
        // The exact recorded bytes, not a re-encoding of them.
        preview.before_bytes
    } else {
        let text = apply_hunks(
            after.as_deref().unwrap_or_default(),
            &preview.hunks,
            &selected,
        );
        Some(encode(&text, preview.encoding))
    };
    let after_text = target
        .as_deref()
        .map(|bytes| files::decode(bytes).map(|(text, _)| text))
        .transpose()?;
    if target.as_deref() == current.as_deref() {
        return Ok(json!({"status":"unchanged","path":preview.relative}));
    }
    let _gate = runtime.checkpoints.reserve_apply(session, roots)?;
    let dir = runtime.store.directory(cwd, session)?;
    let journal = runtime.store.shared(cwd, session)?;
    let event = json!({
        "type":"native_apply",
        "applyId":id,
        "kind":"file_revert",
        "label": format!(
            "Reverted {}{}",
            preview.relative,
            if file_level { "" } else { " (selected hunks)" }
        ),
        "message":"The user reverted recorded native edits through the review sheet; this change went through the file checkpoint ledger and can be restored.",
        "files":[{
            "path": preview.path.to_string_lossy(),
            "displayPath": preview.relative,
            "fileLevel": file_level,
            "beforeText": before_text,
            "afterText": after_text.clone(),
        }],
    });
    runtime.emit(&journal, id, event, None)?;
    let seq = {
        let journal = lock(&journal);
        journal
            .records
            .last()
            .and_then(|record| record["seq"].as_u64())
            .ok_or("The revert intent could not be recorded")?
    };
    let context = MutationContext {
        dir,
        session_id: session.into(),
        run_id: id.into(),
        tool_call_id: id.into(),
        turn_seq: seq,
        intent_seq: seq,
    };
    let path_lock = files::lock(&preview.path);
    let _guard = path_lock.lock().await;
    if paths::revalidate(roots, &preview.path, true)? != preview.path {
        return Err("The file path changed during review".into());
    }
    // Compared again under the file's lock: a write that came after the first comparison and before
    // the lock is not overwritten.
    let now = match std::fs::read(&preview.path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
    if now != current {
        return Err("The file changed since the preview; nothing was reverted".into());
    }
    let stamp = current
        .as_ref()
        .map(|_| crate::search::fs::stamp(&preview.path).map_err(|e| e.to_string()))
        .transpose()?;
    let stage = target
        .as_ref()
        .map(|bytes| files::stage(&preview.path, bytes, None))
        .transpose()?;
    let mk_err = |error: String| format!("CHECKPOINT_FATAL: {error}");
    let mut mutation = match &stage {
        Some(stage) => checkpoints::prepare_mutation(
            &context,
            roots,
            &preview.path,
            current.as_deref(),
            stamp.as_ref(),
            target.as_deref().unwrap_or_default(),
            stage,
        )?,
        None => checkpoints::prepare_absent_mutation(
            &context,
            roots,
            &preview.path,
            current.as_deref(),
            stamp.as_ref(),
        )?,
    };
    match &stage {
        Some(stage) => files::install(stage, &preview.path, current.is_none())?,
        None => std::fs::remove_file(&preview.path).map_err(|e| e.to_string())?,
    }
    checkpoints::finish_mutation(&context, &mut mutation, &preview.path).map_err(mk_err)?;
    runtime.emit(
        &journal,
        id,
        json!({
            "type":"native_apply_finished",
            "applyId":id,
            "kind":"file_revert",
            "status":"applied",
            "files":[{"path":preview.relative,"status":"reverted"}],
            "message":"The revert is recorded in the checkpoint ledger and can be restored.",
        }),
        None,
    )?;
    Ok(json!({
        "status":"reverted",
        "path":preview.relative,
        "fileLevel":file_level,
        "hunks":selected,
        "afterText":after_text,
    }))
}

fn encode(text: &str, encoding: files::Encoding) -> Vec<u8> {
    match encoding {
        files::Encoding::Utf8 => text.as_bytes().to_vec(),
        files::Encoding::Utf8Bom => [vec![0xef, 0xbb, 0xbf], text.as_bytes().to_vec()].concat(),
        files::Encoding::Utf16Le | files::Encoding::Utf16Be => {
            let le = matches!(encoding, files::Encoding::Utf16Le);
            let mut bytes = if le {
                vec![0xff, 0xfe]
            } else {
                vec![0xfe, 0xff]
            };
            for word in text.encode_utf16() {
                bytes.extend_from_slice(&if le {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                });
            }
            bytes
        }
    }
}

impl NativeRuntime {
    /// `PREVIEW_NATIVE_EDIT_REVERT`: the recorded change and its hunks, or why nothing is offered.
    pub(crate) fn preview_revert(
        &self,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
        path: &str,
    ) -> Result<Value, String> {
        preview(self, cwd, session, roots, path)
    }

    /// `REVERT_NATIVE_EDIT`: one confirmed file revert or the selected hunks of one.
    pub(crate) async fn apply_revert(
        &self,
        cwd: &str,
        session: &str,
        roots: &[PathBuf],
        id: &str,
        hunks: Vec<usize>,
    ) -> Result<Value, String> {
        apply(self, cwd, session, roots, id, hunks).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_finds_each_changed_run_and_the_reverse_rebuilds_the_original() {
        let before = "one\ntwo\nthree\nfour\n";
        let after = "one\nTWO\nthree\nFOUR\nfive\n";
        let found = hunks(before, after);
        assert_eq!(found.len(), 2);
        let all = apply_hunks(after, &found, &[0, 1]);
        assert_eq!(all, before);
        // Only the second hunk goes back; the first stays as the edit left it.
        let second = apply_hunks(after, &found, &[1]);
        assert_eq!(second, "one\nTWO\nthree\nfour\n");
    }

    #[test]
    fn identical_texts_have_no_hunks_and_a_large_change_is_one_bounded_hunk() {
        assert!(hunks("same\n", "same\n").is_empty());
        let before = (0..3000)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let after = (0..3000)
            .map(|i| format!("b{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let found = hunks(&before, &after);
        assert_eq!(found.len(), 1);
        assert_eq!(apply_hunks(&after, &found, &[0]), before);
    }

    #[test]
    fn a_crlf_file_is_reverted_with_its_line_endings_intact() {
        let before = "one\r\ntwo\r\nthree\r\n";
        let after = "one\r\nTWO\r\nthree\r\nfour\r\n";
        let found = hunks(before, after);
        // The expectation was wrong, not the hunk logic: this edit is two changes (the replacement
        // and the added last line), so the whole file comes back only when both are selected.
        assert_eq!(found.len(), 2);
        let all = (0..found.len()).collect::<Vec<_>>();
        assert_eq!(apply_hunks(after, &found, &all), before);
        assert_eq!(apply_hunks(after, &found, &[0, 1]), before);
        assert_eq!(apply_hunks(after, &found, &[]), after);
    }

    #[test]
    fn selecting_all_hunks_restores_before_and_none_keeps_after() {
        for (before, after) in [
            // Adding a line at the end.
            ("one\n", "one\ntwo\n"),
            ("one", "one\ntwo"),
            // Removing the last line.
            ("one\ntwo\n", "one\n"),
            ("one\ntwo", "one"),
            // No trailing newline on either side.
            ("a\nb", "a\nc"),
            ("a\nb", "a\nb\nc"),
            // An empty side.
            ("", "a\n"),
            ("a\n", ""),
            ("", ""),
            // CRLF on both sides.
            ("one\r\ntwo\r\n", "one\r\nTWO\r\nthree\r\n"),
        ] {
            let found = hunks(before, after);
            let all = (0..found.len()).collect::<Vec<_>>();
            assert_eq!(
                apply_hunks(after, &found, &all),
                before,
                "all hunks: {before:?} -> {after:?}"
            );
            assert_eq!(
                apply_hunks(after, &found, &[]),
                after,
                "no hunks: {before:?} -> {after:?}"
            );
        }
    }
}
