//! The file panel: one directory at a time and one read-only file.
//!
//! `list` honours `.gitignore`, `.ignore` and git's own excludes through the same
//! `ignore` walker the native file tools use, at a depth of one level so a folder
//! is opened when the user asks for it. `read` is bounded: a file above the limit
//! is named as too large instead of being truncated silently, and it never writes.
//!
//! Paths stay inside the project: the walker's root is the project directory, the
//! requested relative path passes the same traversal/device/stream checks as the
//! native tools, and symbolic links and reparse points are refused.

use crate::native::tools::paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// One directory entry in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
}

/// The largest file the viewer opens.
pub const MAX_VIEW_BYTES: u64 = 512 * 1024;
/// Entries returned per directory; the panel says when it stopped early.
pub const MAX_ENTRIES: usize = 2000;

pub(super) fn canonical_working_dir(working_dir: &str) -> Result<PathBuf, String> {
    // The same canonicalisation as the native file tools: on Windows the verbatim
    // `\\?\` prefix is stripped, so an absolute path the UI sends compares equal to
    // the root instead of reading as "outside the workspace".
    let mut roots = paths::canonical_roots(&[PathBuf::from(working_dir)])?;
    roots.pop().ok_or_else(|| "Invalid folder".to_owned())
}

/// One project-relative path, resolved inside `root` without following links. An absolute path
/// may spell the project as `working_dir` does, which need not be its canonical form (a Windows
/// short name such as `RUNNER~1`).
fn resolve_inside(working_dir: &str, root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.trim().is_empty() {
        return Ok(root.to_path_buf());
    }
    let relative = Path::new(relative)
        .strip_prefix(working_dir)
        .ok()
        .and_then(Path::to_str)
        .unwrap_or(relative);
    if relative.is_empty() {
        return Ok(root.to_path_buf());
    }
    paths::resolve(&[root.to_path_buf()], relative, false)
}

pub(super) fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// `LIST_PROJECT_DIRECTORY`: the immediate children of one directory.
pub fn list(working_dir: &str, relative: &str) -> Result<Value, String> {
    let root = canonical_working_dir(working_dir)?;
    let directory = resolve_inside(working_dir, &root, relative)?;
    if !directory.is_dir() {
        return Err("Not a directory".into());
    }
    let mut builder = ignore::WalkBuilder::new(&directory);
    builder
        .hidden(false)
        .follow_links(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .require_git(false)
        .threads(1)
        .max_depth(Some(1));
    builder.filter_entry(|entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
            && paths::reject_link(entry.path()).is_ok()
    });
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in builder.build() {
        let Ok(entry) = item else {
            continue;
        };
        if entry.depth() == 0 {
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        let path = entry.path();
        if paths::reject_link(path).is_err() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        entries.push(DirEntry {
            name,
            path: relative_path(&root, path),
            is_directory: path.is_dir(),
        });
    }
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(json!({
        "status": "ok",
        "path": relative_path(&root, &directory),
        "entries": entries
            .iter()
            .map(|entry| json!({"name": entry.name, "path": entry.path, "isDirectory": entry.is_directory}))
            .collect::<Vec<_>>(),
        "truncated": truncated,
    }))
}

/// `READ_PROJECT_FILE`: the whole text, or a named refusal.
pub fn read(working_dir: &str, relative: &str) -> Result<Value, String> {
    let root = canonical_working_dir(working_dir)?;
    let path = resolve_inside(working_dir, &root, relative)?;
    let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if metadata.is_dir() {
        return Err("This path is a directory".into());
    }
    if metadata.len() > MAX_VIEW_BYTES {
        return Ok(json!({
            "status": "ok",
            "path": relative_path(&root, &path),
            "tooLarge": true,
            "limit": MAX_VIEW_BYTES,
            "bytes": metadata.len(),
        }));
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let (text, binary) = match crate::native::tools::files::decode(&bytes) {
        Ok((text, _encoding)) => (text, false),
        Err(_) => (String::new(), true),
    };
    Ok(json!({
        "status": "ok",
        "path": relative_path(&root, &path),
        "bytes": metadata.len(),
        "tooLarge": false,
        "binary": binary,
        "content": text,
    }))
}

#[cfg(test)]
mod tests;
