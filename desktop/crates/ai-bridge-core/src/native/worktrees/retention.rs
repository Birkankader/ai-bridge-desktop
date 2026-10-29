//! Explicit, previewable deletion of retained child worktree packages. Sources are never touched.
use super::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn package_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    uuid::Uuid::parse_str(id).map_err(|_| "Invalid worktree ID")?;
    Ok(root.join(id))
}
fn package_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut seen = 0usize;
    while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 200_000 {
                return total;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    total
}
impl Worktrees {
    /// Read-only inventory of retained packages; the source and Git registration are not inspected.
    pub fn retention(&self) -> Result<Value, String> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(json!({"packages":[],"totalBytes":0}));
            }
            Err(_) => return Err("Could not list retained task files.".into()),
        };
        let mut packages = Vec::new();
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if uuid::Uuid::parse_str(&id).is_err() {
                continue;
            }
            let path = entry.path();
            // A link or reparse point is never listed: it could point anywhere.
            if reject_link(&path).is_err() {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.is_dir() {
                continue;
            }
            let owner = read_limited(&path.join("owner.json"), MAX_MANIFEST_BYTES)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Owner>(&bytes).ok());
            let prepared = read_limited(&path.join("baseline.json"), MAX_MANIFEST_BYTES)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Baseline>(&bytes).ok());
            let expected = path.join("tree");
            let (state, error, source, task, child) = match owner {
                Some(owner)
                    if owner.schema_version == 1
                        && owner.worktree_id == id
                        && owner.task_id == id
                        && owner.intended_path == expected.to_string_lossy() =>
                {
                    (
                        if path.join("result.json").is_file() {
                            "ready"
                        } else {
                            "incomplete"
                        },
                        Value::Null,
                        owner.source_cwd,
                        owner.task_id,
                        owner.child_session_id,
                    )
                }
                Some(_) => (
                    "invalid",
                    json!("Worktree ownership does not match this folder"),
                    String::new(),
                    String::new(),
                    String::new(),
                ),
                None => (
                    "invalid",
                    json!("Worktree ownership record is missing or unreadable"),
                    String::new(),
                    String::new(),
                    String::new(),
                ),
            };
            let prepared_at = prepared
                .as_ref()
                .map(|baseline| baseline.captured_at.clone());
            packages.push(json!({
                "worktreeId": id,
                "sourceCwd": source,
                "taskId": task,
                "childSessionId": child,
                "preparedAt": prepared_at,
                "bytes": package_bytes(&path),
                "savedChanges": state == "ready",
                "state": state,
                "error": error,
            }));
        }
        packages.sort_by(|a, b| {
            b["preparedAt"]
                .as_str()
                .unwrap_or("")
                .cmp(a["preparedAt"].as_str().unwrap_or(""))
                .then_with(|| {
                    a["worktreeId"]
                        .as_str()
                        .unwrap_or("")
                        .cmp(b["worktreeId"].as_str().unwrap_or(""))
                })
        });
        let total = packages
            .iter()
            .map(|package| package["bytes"].as_u64().unwrap_or(0))
            .sum::<u64>();
        Ok(json!({"packages": packages, "totalBytes": total}))
    }
    /// The child session that owns this package, when the ownership record is readable.
    pub fn owner_child_session(&self, id: &str) -> Option<String> {
        let path = package_path(&self.root, id).ok()?;
        let owner: Owner = serde_json::from_slice(
            &read_limited(&path.join("owner.json"), MAX_MANIFEST_BYTES).ok()?,
        )
        .ok()?;
        (owner.schema_version == 1 && owner.worktree_id == id && owner.task_id == id)
            .then_some(owner.child_session_id)
    }
    /// Permanently remove one retained package after exact path validation.
    pub fn delete_package(&self, id: &str) -> Result<(), String> {
        let package = package_path(&self.root, id)?;
        validate_ancestors(&package)?;
        let metadata =
            fs::symlink_metadata(&package).map_err(|_| "Retained task folder is missing")?;
        if !metadata.is_dir() {
            return Err("Retained task path is not an ordinary directory".into());
        }
        let root = fs::canonicalize(&self.root).map_err(|_| "Retention root is unavailable")?;
        let parent = package
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .ok_or("Retained task folder has no readable parent")?;
        if parent != root {
            return Err("Retained task folder lies outside its storage".into());
        }
        fs::remove_dir_all(&package)
            .map_err(|_| "Could not delete the retained task folder.".to_string())
    }
}
