//! Read-only Git inspection for the native model. Every command goes through `SafeGit`, so a
//! repository's hooks, filters, external diff or transports never start.
use super::{paths, result_text, ToolContext};
use crate::cli::command::CommandErrorKind;
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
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

fn local_git_path(path: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(local) = text.strip_prefix(r"\\?\") {
            if !local.starts_with("UNC\\") {
                return std::path::PathBuf::from(local);
            }
        }
    }
    path
}

async fn git_path(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    args: &[&str],
) -> Result<std::path::PathBuf, String> {
    let result = git
        .exec(working_dir, blanks, args, GIT_LIMIT)
        .await
        .map_err(|_| "The Git repository metadata is not readable.".to_string())?;
    std::fs::canonicalize(result.stdout.trim())
        .map(local_git_path)
        .map_err(|_| "The Git repository metadata is not readable.".to_string())
}

pub(super) async fn read(
    context: &ToolContext,
    roots: &[PathBuf],
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    if context.isolated_worktree {
        return Err("Git tools are unavailable in delegated child runs.".into());
    }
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
    let top = git
        .exec(
            &working_dir,
            &blanks,
            &["rev-parse", "--show-toplevel"],
            GIT_LIMIT,
        )
        .await
        .map_err(|_| "This workspace is not a Git repository.".to_string())?;
    let top = std::fs::canonicalize(top.stdout.trim())
        .map_err(|_| "The Git repository root is not readable.".to_string())?;
    #[cfg(windows)]
    let top = local_git_path(top);
    if !roots.contains(&top) {
        return Err("Git commands are limited to the exact workspace root; this folder is part of a repository above it.".into());
    }
    let expected = roots[0].join(".git");
    let absolute = git_path(
        &git,
        &working_dir,
        &blanks,
        &["rev-parse", "--absolute-git-dir"],
    )
    .await?;
    let common = git_path(
        &git,
        &working_dir,
        &blanks,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?;
    let normal = absolute == expected && common == expected;
    if !normal {
        let backref = std::fs::read_to_string(absolute.join("gitdir")).ok();
        let points_to_root = backref
            .as_deref()
            .map(str::trim)
            .and_then(|path| std::fs::canonicalize(path).ok())
            .map(|path| {
                #[cfg(windows)]
                {
                    local_git_path(path)
                }
                #[cfg(not(windows))]
                {
                    path
                }
            })
            .is_some_and(|path| path == expected);
        if !points_to_root {
            return Err(
                "The workspace .git metadata points at another repository; Git tools are refused."
                    .into(),
            );
        }
    }
    let path = path_arg(args, roots)?;
    let mut owned = vec!["--literal-pathspecs".to_owned()];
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
                [
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--ignore-submodules=all",
                    "--no-color",
                    "--relative",
                    "-U3",
                ]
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
                    "--no-show-signature",
                    "--relative",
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
    let command = owned.join(" ");
    let (text, truncated, exit_error, stderr) =
        match git.exec(&working_dir, &blanks, &argv, GIT_LIMIT).await {
            Ok(result) => (result.stdout, false, false, result.stderr),
            Err(GitError::Failed(error)) => {
                if !matches!(&error.kind, CommandErrorKind::OutputTooLarge) {
                    let mut detail = error.stderr.trim().to_owned();
                    if detail.is_empty() {
                        detail = error.stdout.trim().to_owned();
                    }
                    let detail = detail.chars().take(4096).collect::<String>();
                    return Err(if detail.is_empty() {
                        format!("Git command failed ({}).", error.kind)
                    } else {
                        format!("Git command failed ({}): {detail}", error.kind)
                    });
                }
                let text = if error.stdout.trim().is_empty() {
                    error.stderr.clone()
                } else {
                    error.stdout
                };
                (text, true, false, error.stderr)
            }
            Err(error) => return Err(format!("Git command failed: {error}")),
        };
    let mut value = result_text(context, &text)?;
    value["command"] = json!(command);
    value["truncated"] = json!(value["truncated"] == true || truncated);
    value["exitError"] = json!(exit_error);
    if !stderr.trim().is_empty() {
        value["stderr"] = json!(stderr);
    }
    Ok(value)
}
