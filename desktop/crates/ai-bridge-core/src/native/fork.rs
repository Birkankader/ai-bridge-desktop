//! Non-destructive native conversation branches. The source journal is never modified.
use super::{goal, store::Store, NativeRuntime};
use crate::time;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::Write,
    path::{Component, Path, PathBuf},
};
pub const OUTPUT_FILES: usize = 10_000;
pub const OUTPUT_FILE_BYTES: u64 = 32 * 1024 * 1024;
pub const OUTPUT_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
fn invalid() -> String {
    "Native journal metadata is invalid; it was preserved and cannot be resumed.".into()
}
fn digest(bytes: &[u8]) -> String {
    super::mcp::digest(bytes)
}
/// Rewrite app-owned saved-output references and collect the files they name.
fn relocate(
    value: &mut Value,
    from: &str,
    to: &str,
    files: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    match value {
        Value::String(text) => {
            let Some(rest) = text.strip_prefix(from) else {
                return Ok(());
            };
            // `.../outputs` is a different name, not a child of `.../output`.
            let Some(rest) = rest.strip_prefix(['/', '\\']).map(str::to_owned) else {
                return Ok(());
            };
            if rest.is_empty()
                || Path::new(&rest)
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
            {
                return Err("A saved tool output path is not a plain file name.".into());
            }
            *text = format!("{to}{rest}");
            files.push((Path::new(from).join(&rest), rest.replace('\\', "/")));
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                relocate(item, from, to, files)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                relocate(item, from, to, files)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
fn copy_outputs(references: &[(PathBuf, String)], output: &Path) -> Result<(), String> {
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for (source, relative) in references {
        if !seen.insert(relative.clone()) {
            continue;
        }
        if seen.len() > OUTPUT_FILES {
            return Err("The branch references too many saved tool outputs.".into());
        }
        let metadata = std::fs::symlink_metadata(source)
            .map_err(|_| format!("A saved tool output the branch needs is missing: {relative}"))?;
        if !metadata.file_type().is_file() {
            return Err(format!(
                "A saved tool output is not a regular file: {relative}"
            ));
        }
        if metadata.len() > OUTPUT_FILE_BYTES {
            return Err(format!(
                "A saved tool output is too large to copy: {relative}"
            ));
        }
        let bytes = std::fs::read(source)
            .map_err(|_| format!("A saved tool output could not be read: {relative}"))?;
        total = total.saturating_add(bytes.len() as u64);
        if total > OUTPUT_TOTAL_BYTES {
            return Err("The branch's saved tool outputs exceed the copy limit.".into());
        }
        let destination = output.join(relative);
        if !destination.starts_with(output) {
            return Err("A saved tool output points outside the session output directory.".into());
        }
        write_file(&destination, &bytes)
            .map_err(|_| format!("A saved tool output could not be copied: {relative}"))?;
    }
    Ok(())
}
/// The computer use screenshots of a branch, newest first, up to the same total as attachments. A
/// long chat can have far more, and one that is left behind costs nothing the model still reads: the
/// provider view sends only the newest few, and the transcript shows a missing one by its name.
fn copy_screenshots(branch: &[Value], source: &Path, destination: &Path) {
    let mut total = 0u64;
    let mut seen = HashSet::new();
    for record in branch.iter().rev() {
        let images = record["event"]["content"]["images"].as_array();
        for image in images.into_iter().flatten().rev() {
            let Some(bytes) = super::compaction::context::image_bytes(source, image) else {
                continue;
            };
            let Some(relative) = image["path"].as_str().filter(|path| seen.insert(*path)) else {
                continue;
            };
            total = total.saturating_add(bytes.len() as u64);
            if total > 40 * 1024 * 1024 {
                return;
            }
            let _ = write_file(&destination.join(relative), &bytes);
        }
    }
}
fn copy_images(references: &[String], source: &Path, destination: &Path) -> Result<(), String> {
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for relative in references {
        if !seen.insert(relative.clone()) {
            continue;
        }
        let path = Path::new(relative);
        if path.is_absolute()
            || path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err("A branch image attachment path is not a plain relative path.".into());
        }
        let from = source.join(path);
        let metadata = std::fs::symlink_metadata(&from)
            .map_err(|_| format!("An image attachment the branch needs is missing: {relative}"))?;
        if !metadata.file_type().is_file() {
            return Err(format!(
                "An image attachment is not a regular file: {relative}"
            ));
        }
        if metadata.len() > 10 * 1024 * 1024 {
            return Err(format!(
                "An image attachment is too large to copy: {relative}"
            ));
        }
        let bytes = std::fs::read(&from)
            .map_err(|_| format!("An image attachment could not be read: {relative}"))?;
        total = total.saturating_add(bytes.len() as u64);
        if total > 40 * 1024 * 1024 {
            return Err("The branch's image attachments exceed the copy limit.".into());
        }
        write_file(&destination.join(path), &bytes)
            .map_err(|_| format!("An image attachment could not be copied: {relative}"))?;
    }
    Ok(())
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Create a branch of `session` cut just before the user send `message_id`.
pub fn create(store: &Store, cwd: &str, session: &str, message_id: &str) -> Result<String, String> {
    if message_id.is_empty() || message_id.len() > 128 {
        return Err("messageId is invalid".into());
    }
    let source = store.directory(cwd, session)?;
    if !store.exists(cwd, session) {
        return Err("Native conversation not found".into());
    }
    let records = store.read(cwd, session)?;
    let index = records
        .iter()
        .position(|r| r["event"]["type"] == "turn_started" && r["event"]["messageId"] == message_id)
        .ok_or("This message is not a recorded user turn in this conversation")?;
    if index == 0 {
        return Err(
            "This message opens the conversation, so there is nothing to branch from".into(),
        );
    }
    let raw = std::fs::read(source.join("journal.jsonl"))
        .map_err(|_| "Native conversation could not be read.".to_string())?;
    // The lines of the records, by the store's own rule: a line it could not read (one bad sector, a
    // crash) is left out as it is from the conversation, so it no longer refuses the branch.
    let complete = raw.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
    let lines: Vec<&str> = raw[..complete]
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .filter(|line| serde_json::from_slice::<Value>(line).is_ok())
        .filter_map(|line| std::str::from_utf8(line).ok())
        .collect();
    if lines.len() != records.len() {
        return Err("Native conversation changed while it was being branched; try again.".into());
    }
    let new_id = uuid::Uuid::new_v4().to_string();
    let delegated = records[..index].iter().any(|r| {
        r["event"]["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("delegation_"))
    });
    // A kept summary's recorded source hash covers the serialized tool results, so rewriting a
    // saved-output path inside one would invalidate it.
    let summarized = !delegated
        && records[..index].iter().any(|r| {
            r["event"]["type"]
                .as_str()
                .is_some_and(|t| t.starts_with("compaction_"))
        });
    let parent = source.parent().ok_or("Invalid native session parent")?;
    let branch_dir = parent.join(&new_id);
    super::remove_leftovers(parent, super::LEFTOVER_AGE, |name| {
        name.starts_with('.') && name.ends_with(".fork")
    });
    let temporary = Temporary(parent.join(format!(".{new_id}.fork")));
    std::fs::create_dir(&temporary.0).map_err(|_| "Could not create the native branch.")?;
    let destination_output = temporary.0.join("output");
    let from = source
        .join("output")
        .to_str()
        .ok_or("Native session output path is not UTF-8")?
        .to_owned();
    let to = format!(
        "{}{}",
        branch_dir
            .join("output")
            .to_str()
            .ok_or("Native branch output path is not UTF-8")?,
        std::path::MAIN_SEPARATOR
    );
    let mut references = vec![];
    let mut images = vec![];
    let mut branch = Vec::with_capacity(index);
    for record in &records[..index] {
        let kind = record["event"]["type"].as_str().unwrap_or("");
        if kind.starts_with("delegation_") || (delegated && kind.starts_with("compaction_")) {
            continue;
        }
        if kind == "turn_started" {
            if let Some(attachments) = record["event"]["attachments"].as_array() {
                for attachment in attachments {
                    if let Some(path) = attachment["path"].as_str() {
                        images.push(path.to_owned());
                    }
                }
            }
        }
        let mut record = record.clone();
        record["sessionId"] = json!(new_id.clone());
        if !summarized {
            relocate(&mut record["event"], &from, &to, &mut references)?;
        }
        branch.push(record);
    }
    if let Some(event) = goal::branched_event(&branch) {
        let seq = branch.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0) + 1;
        branch.push(json!({"schemaVersion":1,"runtimeId":"native","sessionId":new_id,"runId":event["goalId"],"seq":seq,"timestamp":time::iso_now(),"event":event}));
    }
    super::compaction::context::validate(&branch, Some(&new_id))?;
    copy_outputs(&references, &destination_output)?;
    copy_images(&images, &source, &temporary.0)?;
    copy_screenshots(&branch, &source, &temporary.0);
    if let Ok(title) = std::fs::read(source.join("title.txt")) {
        write_file(&temporary.0.join("title.txt"), &title)
            .map_err(|_| "Could not copy the native conversation title.")?;
    }
    let journal = branch
        .iter()
        .map(|r| r.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    write_file(
        &temporary.0.join("journal.jsonl"),
        format!("{journal}\n").as_bytes(),
    )
    .map_err(|_| "Could not write the native branch journal.")?;
    let created_at = time::iso_now();
    let mut prefix = lines[..index].join("\n");
    prefix.push('\n');
    let cut = &records[..index];
    let metadata = json!({
        "schemaVersion": 1,
        "sessionId": new_id,
        "cwd": std::fs::canonicalize(cwd).map_err(|_| invalid())?.to_string_lossy(),
        "createdAt": created_at,
        "fork": {
            "schemaVersion": 1,
            "sourceSessionId": session,
            "sourceCutSeq": cut.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0),
            "sourceRecordCount": index,
            "sourcePrefixSha256": digest(prefix.as_bytes()),
            "createdAt": created_at,
        }
    });
    write_file(
        &temporary.0.join("metadata.json"),
        metadata.to_string().as_bytes(),
    )
    .map_err(|_| "Could not write the native branch metadata.")?;
    super::plan_file::copy_for_fork(&source, &temporary.0, &prefix);
    super::canvas::copy_for_fork(&source, &temporary.0);
    std::fs::rename(&temporary.0, &branch_dir)
        .map_err(|_| "Could not publish the native branch.")?;
    std::mem::forget(temporary);
    Ok(new_id)
}
impl NativeRuntime {
    /// Branch a root native session at a recorded send; the source journal is untouched.
    pub fn fork_session(
        &self,
        cwd: &str,
        session: &str,
        message_id: &str,
        roots: &[PathBuf],
    ) -> Result<String, String> {
        self.store.ensure_root(cwd, session)?;
        let _operation = self.checkpoints.reserve_run(session, roots)?;
        create(&self.store, cwd, session, message_id)
    }
}
#[cfg(test)]
mod tests;
