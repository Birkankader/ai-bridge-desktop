//! Read-only Git inspection for the native model. Every command goes through `SafeGit`, so a
//! repository's hooks, filters, external diff or transports never start.
use super::{paths, result_text, ToolContext};
use crate::vcs::safe_git::{Limits, SafeGit};
use serde_json::{json, Value};
use std::{path::PathBuf, time::Duration};

const GIT_LIMIT: Limits = Limits {
    timeout: Duration::from_secs(15),
    max_buffer: 2 * 1024 * 1024,
};

fn path_arg(args: &Value, roots: &[PathBuf]) -> Result<Option<String>, String> {
    let Some(value) = args.get("path") else {
        return Ok(None);
    };
    let raw = value.as_str().ok_or("path must be a string")?;
    if raw.is_empty()
        || raw.len() > 4096
        || raw.contains('\0')
        || std::path::Path::new(raw).is_absolute()
        || raw.starts_with('~')
    {
        return Err("path must be a relative path inside the workspace".into());
    }
    #[cfg(windows)]
    if raw.contains(':') {
        return Err("path must not contain an alternate data stream".into());
    }
    paths::resolve(roots, raw, true)?;
    Ok(Some(raw.replace('\\', "/")))
}

fn count_arg(args: &Value) -> Result<u64, String> {
    match args.get("count") {
        None => Ok(20),
        Some(value) => value
            .as_u64()
            .filter(|count| (1..=100).contains(count))
            .ok_or("count must be between 1 and 100".into()),
    }
}

pub(super) async fn read(
    context: &ToolContext,
    roots: &[PathBuf],
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let working_dir = roots
        .first()
        .ok_or("No workspace root is available")?
        .to_string_lossy()
        .into_owned();
    let git = SafeGit::new();
    let blanks = git
        .blanked_filters(&working_dir)
        .await
        .map_err(|_| "Git is unavailable or refused to read its configuration.".to_string())?;
    let path = path_arg(args, roots)?;
    let mut owned = Vec::<String>::new();
    match name {
        "git_status" => {
            owned.extend(
                [
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "--ignore-submodules=all",
                ]
                .into_iter()
                .map(str::to_owned),
            );
        }
        "git_diff" => {
            let staged = args
                .get("staged")
                .map(|value| value.as_bool().ok_or("staged must be boolean"))
                .transpose()?
                .unwrap_or(false);
            owned.extend(
                ["diff", "--no-ext-diff", "--no-color", "-U3"]
                    .into_iter()
                    .map(str::to_owned),
            );
            if staged {
                owned.push("--staged".into());
            }
            owned.push("--".into());
            if let Some(path) = &path {
                owned.push(path.clone());
            }
        }
        "git_log" => {
            let count = count_arg(args)?.to_string();
            owned.extend(
                [
                    "log",
                    "--no-color",
                    "--date=short",
                    "--format=%h %ad %s",
                    "-n",
                    &count,
                ]
                .into_iter()
                .map(str::to_owned),
            );
            owned.push("--".into());
            if let Some(path) = &path {
                owned.push(path.clone());
            }
        }
        _ => return Err(format!("Unknown read-only git tool: {name}")),
    }
    let argv = owned.iter().map(String::as_str).collect::<Vec<_>>();
    let result = git
        .exec(&working_dir, &blanks, &argv, GIT_LIMIT)
        .await
        .map_err(|error| format!("Git command failed: {error}"))?;
    let text = if result.stdout.trim().is_empty() {
        result.stderr
    } else {
        result.stdout
    };
    let mut value = result_text(context, &text)?;
    value["command"] = json!(owned.join(" "));
    Ok(value)
}
