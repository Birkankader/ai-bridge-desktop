//! Git inspection and the four bounded Git writes for the native model. Every command goes
//! through `SafeGit`, so a repository's hooks, filters, external diff, config-named programs or
//! transports never start. Only built-in subcommands are invoked, so an `alias.*` entry cannot
//! shadow one. There is no push, reset, rebase, force, config write or `--no-verify`.
use super::{paths, result_text, string, ToolContext};
use crate::cli::command::CommandErrorKind;
use crate::native::read_deny::ReadDeny;
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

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

/// The shell-compatible form of a canonical path: the same spelling the sandbox previews use
/// ([`crate::native::sandbox::plain_canonical`]), so a Git path and a command's workspace root
/// never disagree about `\\?\` or the UNC form.
fn local_git_path(path: std::path::PathBuf) -> std::path::PathBuf {
    crate::native::sandbox::plain_canonical(path)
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

/// The repository the first workspace root is in, with the settings every command needs.
struct Repository {
    /// The repository's work tree root.
    top: PathBuf,
    /// The filter blanks, and the line ends of the user's own git: a diff compares, `git add` stores
    /// and a switch writes files as that one would.
    blanks: Vec<String>,
    /// The workspace is a folder inside a larger repository (a package of a monorepo): the top is
    /// above every root, so the repository holds files outside the workspace. Every command is then
    /// kept to the workspace: reads list only its paths, a commit refuses files staged outside it,
    /// and a branch switch, which rewrites the whole work tree, is refused.
    scoped: bool,
}

/// The workspace's path inside the repository, `packages/app`, for what a scoped read says.
fn prefix_in(top: &Path, root: &Path) -> String {
    root.strip_prefix(top)
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Whether `path` is `root` or inside it. Windows compares names without case, as its file system
/// does, so a path Git spells with another case than the folder on disk is still inside.
fn within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
        lower(path).starts_with(lower(root))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

/// The repository the workspace is: its own root, or a repository above it whose commands are then
/// kept to the workspace. A work tree elsewhere, or metadata that points at another repository, is
/// refused.
async fn repository(
    git: &SafeGit,
    working_dir: &str,
    roots: &[PathBuf],
) -> Result<Repository, String> {
    let blanks = git
        .for_work_tree(working_dir)
        .await
        .map_err(|_| "Git is unavailable or refused to read its configuration.".to_string())?;
    let top = git
        .exec(
            working_dir,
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
    let scoped = !roots.contains(&top);
    // A repository's work tree holds the folder Git was asked from; one that does not (a
    // `core.worktree` set somewhere else) is not this workspace's repository.
    if scoped && !roots[0].starts_with(&top) {
        return Err(
            "The Git work tree of this workspace is in another folder; Git tools are refused."
                .into(),
        );
    }
    let expected = top.join(".git");
    let absolute = git_path(
        git,
        working_dir,
        &blanks,
        &["rev-parse", "--absolute-git-dir"],
    )
    .await?;
    let common = git_path(
        git,
        working_dir,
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
            .map(local_git_path)
            .is_some_and(|path| path == expected);
        if !points_to_root {
            return Err(
                "The workspace .git metadata points at another repository; Git tools are refused."
                    .into(),
            );
        }
    }
    Ok(Repository {
        top,
        blanks,
        scoped,
    })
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
    let Repository {
        top: repository_top,
        blanks,
        scoped,
    } = repository(&git, &working_dir, roots).await?;
    let path = path_arg(args, roots)?;
    if let Some(path) = &path {
        if let Ok(resolved) = paths::resolve(roots, path, false) {
            paths::record_touched(context, roots, &resolved);
        }
    }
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
            // In a larger repository, only the workspace's own paths.
            if scoped {
                owned.extend(["--".to_owned(), ".".to_owned()]);
            }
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
            } else if scoped {
                // In a larger repository, only the commits that change the workspace.
                owned.push(".".into());
            }
        }
        _ => return Err(format!("Unknown read-only git tool: {name}")),
    }
    let argv = owned.iter().map(String::as_str).collect::<Vec<_>>();
    let command = owned.join(" ");
    // Status names its paths from the folder it runs in unless the repository's own config says
    // otherwise; in a larger repository they are the workspace's own, as `git_diff`'s are.
    let mut config = blanks.clone();
    if scoped && name == "git_status" {
        config.push("status.relativePaths=true".into());
    }
    let (mut text, truncated, exit_error, stderr) =
        match git.exec(&working_dir, &config, &argv, GIT_LIMIT).await {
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
    let mut withheld = Vec::new();
    if name == "git_diff" {
        // `--relative`: the sides are paths from the first root.
        let deny = ReadDeny::load(context.data_dir.as_deref());
        let top = Path::new(&working_dir);
        (text, withheld) = withhold_secret_diffs(&text, |side| deny.denies(roots, &top.join(side)));
    }
    let mut value = result_text(context, &text)?;
    if !withheld.is_empty() {
        value["withheld"] = json!(withheld);
    }
    if scoped {
        let prefix = prefix_in(&repository_top, Path::new(&working_dir));
        let scope = format!("This workspace is the folder `{prefix}` of a larger repository.");
        value["note"] = json!(match name {
            "git_status" =>
                format!("{scope} Only its paths are listed, named from this workspace."),
            "git_diff" =>
                format!("{scope} Only its changes are shown, with paths from this workspace."),
            _ if path.is_none() => format!("{scope} Only commits that change it are listed."),
            _ => scope,
        });
    }
    value["command"] = json!(command);
    value["truncated"] = json!(value["truncated"] == true || truncated);
    value["exitError"] = json!(exit_error);
    if !stderr.trim().is_empty() {
        value["stderr"] = json!(stderr);
    }
    Ok(value)
}

/// The lines `read_file` asks for before it returns them must not reach the model through a diff: a
/// tracked `.env.production` or `.npmrc` that changed is shown by name only, and its changes are left
/// out. The same names as `read_file` (`paths::is_secret_file`), on either side of a rename, and the
/// files the user keeps from the agent (`denied`, asked of a side without its `a/` or `b/`).
fn withhold_secret_diffs(diff: &str, denied: impl Fn(&Path) -> bool) -> (String, Vec<String>) {
    let mut out = String::with_capacity(diff.len());
    let mut withheld = Vec::new();
    let mut skipping = false;
    for line in diff.split_inclusive('\n') {
        if let Some(header) = line.strip_prefix("diff --git ") {
            let header = header.trim_end();
            // `a/<old> b/<new>`, each quoted when it holds unusual characters.
            let split = header.rfind(" b/").or_else(|| header.rfind(" \"b/"));
            let sides = match split {
                Some(at) => [&header[..at], &header[at + 1..]],
                None => [header, header],
            };
            // The whole side, not only its name: AI Bridge's own credential files are known by
            // their folder too.
            let secret = sides
                .iter()
                .any(|side| paths::is_secret_file(Path::new(side.trim_matches('"'))));
            let kept = sides.iter().any(|side| {
                let side = side.trim_matches('"');
                let side = side
                    .strip_prefix("a/")
                    .or_else(|| side.strip_prefix("b/"))
                    .unwrap_or(side);
                denied(Path::new(side))
            });
            skipping = secret || kept;
            out.push_str(line);
            if skipping {
                let shown = sides[1].trim_matches('"');
                let shown = shown.strip_prefix("b/").unwrap_or(shown);
                withheld.push(shown.to_owned());
                out.push_str(if kept {
                    "# AI Bridge: the changes of this file are not shown, because the user keeps it from the agent (Settings › Permissions › Files closed to the file tools).\n"
                } else {
                    "# AI Bridge: the changes of this file are not shown, because its name says it holds secrets. read_file shows it after the user approves, unless it is one of AI Bridge's own credential files.\n"
                });
            }
            continue;
        }
        if !skipping {
            out.push_str(line);
        }
    }
    (out, withheld)
}

/// The author a commit will carry. It is part of the exact approval tuple.
#[derive(Clone, Debug)]
pub(super) struct Identity {
    pub(super) name: String,
    pub(super) email: String,
}

impl Identity {
    fn summary(&self) -> Value {
        json!({"name":self.name,"email":self.email})
    }
}

/// One prepared Git write. Consumed once; the approval is for exactly these arguments.
pub(super) struct PreparedGit {
    tool: String,
    cwd: String,
    top: PathBuf,
    /// The workspace is a folder inside the larger repository at `top`.
    scoped: bool,
    /// Repository-relative paths `git_add` stages.
    paths: Vec<String>,
    /// The commit message exactly as it will be passed.
    message: Option<String>,
    branch: Option<String>,
    previous_branch: Option<String>,
    /// Staged paths the commit will include, at preparation time.
    staged: Vec<String>,
    /// The resolved author for a commit, read from the repository or the user's global config.
    author: Option<Identity>,
}

impl PreparedGit {
    pub(super) fn summary(&self) -> Value {
        let mut summary = json!({
            "tool": self.tool,
            "cwd": self.cwd,
            "paths": self.paths,
            "message": self.message,
            "branch": self.branch,
            "previousBranch": self.previous_branch,
            "staged": self.staged,
            "author": self.author.as_ref().map(Identity::summary),
            // Every Git command uses SafeGit's private empty hooks folder; no hook runs, and
            // commits are explicitly unsigned.
            "hooksDisabled": true,
            "signed": false,
        });
        // The card names the larger repository the workspace is a folder of; its paths are named
        // from that repository's root.
        if self.scoped {
            summary["repository"] = json!(self.top.to_string_lossy());
        }
        summary
    }
}

/// The exact approval identity of one Git write: a different path list, message, branch, staged
/// set or author is a new decision, and a grant never covers another one.
pub(crate) fn grant_key(preview: &Value) -> String {
    json!([
        preview["tool"],
        preview["cwd"],
        preview["paths"],
        preview["message"],
        preview["branch"],
        preview["previousBranch"],
        // A commit's exact staged set and author are part of what the user approved.
        preview["staged"],
        preview["author"]
    ])
    .to_string()
}

fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('-')
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.ends_with('.')
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\".contains(c))
}

fn branch_arg(args: &Value) -> Result<String, String> {
    let name = string(args, "branch")?;
    if !valid_branch(name) {
        return Err("branch is not a valid branch name".into());
    }
    Ok(name.to_owned())
}

async fn git_output(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    args: &[&str],
) -> Result<String, String> {
    let result = git
        .exec(working_dir, blanks, args, GIT_LIMIT)
        .await
        .map_err(|_| "Git is unavailable in this workspace.".to_string())?;
    Ok(result.stdout)
}

async fn current_branch(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
) -> Result<String, String> {
    let branch = git_output(
        git,
        working_dir,
        blanks,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
    )
    .await?
    .trim()
    .to_owned();
    Ok(if branch.is_empty() {
        "HEAD (detached)".into()
    } else {
        branch
    })
}

async fn branch_exists(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    branch: &str,
) -> Result<bool, String> {
    let reference = format!("refs/heads/{branch}");
    Ok(git
        .exec(
            working_dir,
            blanks,
            &["rev-parse", "--verify", "--quiet", &reference],
            GIT_LIMIT,
        )
        .await
        .is_ok())
}

async fn changed_paths(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
) -> Result<Vec<String>, String> {
    let text = git_output(
        git,
        working_dir,
        blanks,
        &["status", "--porcelain=v1", "-z", "--ignore-submodules=all"],
    )
    .await?;
    Ok(status_paths(&text))
}

/// The paths of `git status --porcelain=v1 -z`. Each record is `XY <path>`; a rename or a copy is
/// followed by its original path, a record of its own with no status in front.
fn status_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut records = text.split('\0').filter(|entry| !entry.is_empty());
    while let Some(entry) = records.next() {
        let (Some(status), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        paths.push(path.to_owned());
        if status.contains(['R', 'C']) {
            paths.extend(records.next().map(str::to_owned));
        }
    }
    paths
}

async fn staged_paths(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
) -> Result<Vec<String>, String> {
    let text = git_output(
        git,
        working_dir,
        blanks,
        // `--no-renames`: a staged rename lists the path it leaves too, which the commit changes.
        &[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--no-ext-diff",
            "--no-renames",
        ],
    )
    .await?;
    Ok(text
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(|path| path.replace('\\', "/"))
        .collect())
}

/// Bounds for the attribute scan of a branch switch.
const MAX_ATTRIBUTE_FILES: usize = 256;
const MAX_ATTRIBUTE_BYTES: usize = 1024 * 1024;
const MAX_ATTRIBUTE_TOTAL: usize = 4 * 1024 * 1024;

/// The user files git itself would read, in order: `~/.gitconfig`, then the XDG config file.
/// Nothing else from global configuration is ever honoured.
fn global_config_files(home: &Path) -> Vec<PathBuf> {
    let mut files = vec![home.join(".gitconfig")];
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    files.push(xdg.join("git").join("config"));
    files
}

/// One `user.name`/`user.email` value, or `None` when it is absent or unusable. Newlines and NULs
/// are refused: they cannot be a person's name or address and cannot be passed as one argv value.
async fn config_value(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    prefix: &[String],
    key: &str,
) -> Option<String> {
    let mut args = prefix.to_vec();
    args.push("--get".into());
    args.push(key.into());
    let argv = args.iter().map(String::as_str).collect::<Vec<_>>();
    let value = git
        .exec(working_dir, blanks, &argv, GIT_LIMIT)
        .await
        .ok()?
        .stdout
        .trim()
        .to_owned();
    (!value.is_empty()
        && !value.contains(['\n', '\r', '\0'])
        && !value.chars().any(char::is_control))
    .then_some(value)
}

/// Identity from the user's own config files, read as data. The test passes disposable paths.
async fn identity_from_files(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    files: &[PathBuf],
) -> (Option<String>, Option<String>) {
    let (mut name, mut email) = (None, None);
    for file in files {
        if !file.is_file() {
            continue;
        }
        let prefix = vec![
            "config".to_owned(),
            "--file".to_owned(),
            file.to_string_lossy().into_owned(),
            "--includes".to_owned(),
        ];
        if name.is_none() {
            name = config_value(git, working_dir, blanks, &prefix, "user.name").await;
        }
        if email.is_none() {
            email = config_value(git, working_dir, blanks, &prefix, "user.email").await;
        }
        if name.is_some() && email.is_some() {
            break;
        }
    }
    (name, email)
}

/// The author a commit will carry: the repository's own config first, then the user's files for a
/// missing key. A missing pair refuses before an approval is shown.
async fn resolve_identity(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    repository: (Option<String>, Option<String>),
    files: &[PathBuf],
) -> Result<Identity, String> {
    let (mut name, mut email) = repository;
    if name.is_none() || email.is_none() {
        let (from_files_name, from_files_email) =
            identity_from_files(git, working_dir, blanks, files).await;
        name = name.or(from_files_name);
        email = email.or(from_files_email);
    }
    match (name, email) {
        (Some(name), Some(email)) => Ok(Identity { name, email }),
        (None, _) => Err(
            "Git needs an author name for this commit. Set user.name in this repository or in ~/.gitconfig, then try again."
                .into(),
        ),
        (_, None) => Err(
            "Git needs an author email for this commit. Set user.email in this repository or in ~/.gitconfig, then try again."
                .into(),
        ),
    }
}

/// The first listed path whose working-tree attributes set a filter, with that path.
async fn filtered_add_path(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    paths: &[String],
) -> Result<Option<String>, String> {
    let mut args = vec![
        "check-attr".to_owned(),
        "-z".to_owned(),
        "filter".to_owned(),
        "--".to_owned(),
    ];
    args.extend(paths.iter().cloned());
    let argv = args.iter().map(String::as_str).collect::<Vec<_>>();
    let output = git
        .exec(working_dir, blanks, &argv, GIT_LIMIT)
        .await
        .map_err(|_| "Git could not check the filter attributes of these paths.".to_string())?
        .stdout;
    for triple in output.split('\0').collect::<Vec<_>>().chunks_exact(3) {
        if triple[1] == "filter" && !matches!(triple[2], "unspecified" | "unset") {
            return Ok(Some(triple[0].to_owned()));
        }
    }
    Ok(None)
}

/// Whether one attributes file names a filter driver.
fn attributes_use_filter(text: &str) -> bool {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        // The first word is the pattern; the attributes follow it.
        .flat_map(|line| line.split_whitespace().skip(1))
        .any(|token| token.starts_with("filter="))
}

/// A `filter=` attribute in any `.gitattributes` of `rev`, or in the repository's own
/// `info/attributes`, named by its path. Bounded; an exceeded bound refuses rather than guesses.
async fn switch_filter(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    rev: &str,
) -> Result<Option<String>, String> {
    let listing = match git
        .exec(
            working_dir,
            blanks,
            &["ls-tree", "-r", "-z", "--name-only", rev],
            GIT_LIMIT,
        )
        .await
    {
        Ok(result) => result.stdout,
        Err(GitError::Failed(error)) if !matches!(error.kind, CommandErrorKind::OutputTooLarge) => {
            return Err(format!("Git could not list the tree of {rev}."));
        }
        Err(_) => {
            return Err(format!(
                "The tree of {rev} is too large to check for Git filters; switch from a terminal."
            ))
        }
    };
    let mut files = 0usize;
    let mut total = 0usize;
    for path in listing.split('\0').filter(|path| !path.is_empty()) {
        if !Path::new(path)
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(".gitattributes"))
        {
            continue;
        }
        files += 1;
        if files > MAX_ATTRIBUTE_FILES {
            return Err(format!(
                "There are more than {MAX_ATTRIBUTE_FILES} .gitattributes files in {rev}; switch from a terminal."
            ));
        }
        let spec = format!("{rev}:{path}");
        let blob = match git
            .exec(working_dir, blanks, &["cat-file", "blob", &spec], GIT_LIMIT)
            .await
        {
            Ok(result) => result.stdout,
            Err(_) => {
                return Err(format!(
                    "Git could not read {path} from {rev}; switch from a terminal."
                ))
            }
        };
        total = total.saturating_add(blob.len());
        if blob.len() > MAX_ATTRIBUTE_BYTES || total > MAX_ATTRIBUTE_TOTAL {
            return Err(format!(
                "The attributes of {rev} are too large to check for Git filters; switch from a terminal."
            ));
        }
        if attributes_use_filter(&blob) {
            return Ok(Some(path.to_owned()));
        }
    }
    // The repository's own uncommitted attributes file applies to a checkout too.
    if let Ok(result) = git
        .exec(
            working_dir,
            blanks,
            &["rev-parse", "--git-path", "info/attributes"],
            GIT_LIMIT,
        )
        .await
    {
        let raw = result.stdout.trim();
        if !raw.is_empty() {
            let path = PathBuf::from(raw);
            let path = if path.is_absolute() {
                path
            } else {
                Path::new(working_dir).join(path)
            };
            if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                if !metadata.is_file() {
                    return Ok(None);
                }
                if metadata.len() > MAX_ATTRIBUTE_BYTES as u64 {
                    return Err(
                        "The repository's info/attributes file is too large to check for Git filters; switch from a terminal."
                            .into(),
                    );
                }
                let text = std::fs::read(&path)
                    .ok()
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
                if text.is_some_and(|text| attributes_use_filter(&text)) {
                    return Ok(Some(".git/info/attributes".into()));
                }
            }
        }
    }
    Ok(None)
}

/// Refuse a switch that would check out a tree whose attributes name a filter, or whose own
/// info/attributes does. Filters are blanked for every command, so the checkout would leave raw
/// pointer text in the working tree.
async fn switch_filter_refusal(
    git: &SafeGit,
    working_dir: &str,
    blanks: &[String],
    branch: &str,
) -> Result<(), String> {
    for rev in [branch, "HEAD"] {
        if let Some(path) = switch_filter(git, working_dir, blanks, rev).await? {
            return Err(format!(
                "`{path}` in {rev} sets a Git filter. AI Bridge does not run filters, so switching would leave the wrong file contents. Switch from a terminal."
            ));
        }
    }
    Ok(())
}

/// A switch checks out the whole work tree: in a workspace that is a folder of a larger repository
/// it would change files outside the workspace, so it is the user's to do.
fn switch_scope_refusal(top: &Path) -> String {
    format!(
        "Switching branches changes the whole repository at {}, not only this workspace. Switch from a terminal, or open the repository's root folder as the project.",
        top.display()
    )
}

/// Prepare one Git write without touching the repository. Reads (`rev-parse`, `status`, `diff
/// --cached`) run only to describe the exact action and to refuse an impossible one up front.
pub(super) async fn prepare(
    context: &ToolContext,
    roots: &[PathBuf],
    name: &str,
    args: &Value,
) -> Result<PreparedGit, String> {
    if context.isolated_worktree {
        return Err("Git tools are unavailable in delegated child runs.".into());
    }
    let working_dir = roots
        .first()
        .ok_or("No workspace root is available")?
        .to_string_lossy()
        .into_owned();
    let git = SafeGit::new();
    let Repository {
        top,
        blanks,
        scoped,
    } = repository(&git, &working_dir, roots).await?;
    // The paths a write takes or lists are named from the repository's root, so the commands that
    // take or list them run there (the same folder as the workspace unless it is `scoped`).
    let repo_dir = top.to_string_lossy().into_owned();
    let mut prepared = PreparedGit {
        tool: name.into(),
        cwd: working_dir.clone(),
        top: top.clone(),
        scoped,
        paths: vec![],
        message: None,
        branch: None,
        previous_branch: None,
        staged: vec![],
        author: None,
    };
    match name {
        "git_add" => {
            let values = args
                .get("paths")
                .and_then(Value::as_array)
                .filter(|paths| (1..=64).contains(&paths.len()))
                .ok_or("paths must contain 1–64 entries")?;
            let mut seen = std::collections::BTreeSet::new();
            for value in values {
                let raw = value.as_str().ok_or("each path must be a string")?.trim();
                if raw.is_empty() {
                    return Err("each path must be non-empty".into());
                }
                paths::validate_input(raw)?;
                let resolved = paths::resolve(roots, raw, false)?;
                paths::reject_git_metadata(&resolved.to_string_lossy())?;
                let relative = resolved
                    .strip_prefix(&top)
                    .map_err(|_| "path must be inside the repository root")?;
                let relative = relative.to_string_lossy().replace('\\', "/");
                if relative.is_empty() {
                    return Err("path must name a file inside the repository".into());
                }
                seen.insert(relative);
            }
            prepared.paths = seen.into_iter().collect();
            for path in &prepared.paths {
                paths::record_touched(context, roots, &top.join(path));
            }
            if let Some(file) = filtered_add_path(&git, &repo_dir, &blanks, &prepared.paths).await?
            {
                return Err(format!(
                    "`{file}` uses a Git filter. AI Bridge does not run filters, so staging it would store the wrong bytes. Stage this file from a terminal."
                ));
            }
        }
        "git_commit" => {
            let message = string(args, "message")?;
            if message.trim().is_empty() || message.len() > 8192 || message.contains('\0') {
                return Err("message must contain 1–8192 characters".into());
            }
            prepared.message = Some(message.to_owned());
            prepared.staged = staged_paths(&git, &repo_dir, &blanks).await?;
            if prepared.staged.is_empty() {
                return Err("Nothing is staged. Stage paths with git_add first.".into());
            }
            // A commit made here changes only the workspace's files. In a larger repository the
            // index may hold files staged elsewhere; committing them is the user's own act.
            let outside = prepared
                .staged
                .iter()
                .filter(|path| !roots.iter().any(|root| within(&top.join(path), root)))
                .take(5)
                .cloned()
                .collect::<Vec<_>>();
            if !outside.is_empty() {
                return Err(format!(
                    "Files outside this workspace are staged in the repository at {}: {}. A commit made here may include only this workspace's files; unstage those or commit from a terminal.",
                    top.display(),
                    outside.join(", ")
                ));
            }
            prepared.branch = Some(current_branch(&git, &working_dir, &blanks).await?);
            let repository = (
                config_value(
                    &git,
                    &working_dir,
                    &blanks,
                    &["config".to_owned()],
                    "user.name",
                )
                .await,
                config_value(
                    &git,
                    &working_dir,
                    &blanks,
                    &["config".to_owned()],
                    "user.email",
                )
                .await,
            );
            let files = context
                .toolchain_home
                .as_deref()
                // The host-selected home is also where the user's global Git files live; a test
                // passes a disposable one, so the real home is never read.
                .map_or_else(Vec::new, global_config_files);
            prepared.author =
                Some(resolve_identity(&git, &working_dir, &blanks, repository, &files).await?);
        }
        "git_create_branch" => {
            let branch = branch_arg(args)?;
            if branch_exists(&git, &working_dir, &blanks, &branch).await? {
                return Err(format!("Branch `{branch}` already exists."));
            }
            prepared.previous_branch = Some(current_branch(&git, &working_dir, &blanks).await?);
            prepared.branch = Some(branch);
        }
        "git_switch" => {
            let branch = branch_arg(args)?;
            if scoped {
                return Err(switch_scope_refusal(&top));
            }
            if !branch_exists(&git, &working_dir, &blanks, &branch).await? {
                return Err(format!("Branch `{branch}` does not exist."));
            }
            let changed = changed_paths(&git, &repo_dir, &blanks).await?;
            if !changed.is_empty() {
                return Err(format!(
                    "Uncommitted changes are in the way: {}. Commit them first.",
                    changed
                        .iter()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            prepared.previous_branch = Some(current_branch(&git, &working_dir, &blanks).await?);
            switch_filter_refusal(&git, &working_dir, &blanks, &branch).await?;
            prepared.branch = Some(branch);
        }
        _ => return Err(format!("Unknown Git write tool: {name}")),
    }
    Ok(prepared)
}

/// The settings a commit runs with: the repository's filter blanks (so no clean/smudge driver
/// starts), the resolved author, and background housekeeping switched off. Hooks are disabled by
/// SafeGit itself, which points `core.hooksPath` at a private empty folder for every command.
pub(super) fn commit_config(blanks: &[String], author: &Identity) -> Vec<String> {
    let mut config = blanks.to_vec();
    config.push(format!("user.name={}", author.name));
    config.push(format!("user.email={}", author.email));
    // No signing program starts for a commit made here; the approval says it is unsigned.
    config.push("gc.auto=0".to_owned());
    config.push("maintenance.auto=false".to_owned());
    config
}

pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    mut prepared: PreparedGit,
) -> Result<Value, String> {
    context.check_cancelled()?;
    if context.isolated_worktree {
        return Err("Git tools are unavailable in delegated child runs.".into());
    }
    let git = SafeGit::new();
    // Re-derive the repository and filter scope immediately before the write.
    let Repository {
        top,
        blanks,
        scoped,
    } = repository(&git, &prepared.cwd, roots).await?;
    if top != prepared.top || scoped != prepared.scoped {
        return Err("The repository root changed during review".into());
    }
    // As in `prepare`: paths are named from the repository's root.
    let repo_dir = top.to_string_lossy().into_owned();
    let tool = prepared.tool.clone();
    let owned: Vec<String> = match tool.as_str() {
        "git_add" => {
            for path in &prepared.paths {
                // Repository-relative: still inside a root, asked as a path from the first root
                // where it is in it (a network share's root takes no absolute path).
                let absolute = top.join(path);
                let input = absolute.strip_prefix(&roots[0]).map_or_else(
                    |_| absolute.to_string_lossy().into_owned(),
                    |relative| relative.to_string_lossy().into_owned(),
                );
                paths::resolve(roots, &input, false)?;
            }
            if let Some(file) = filtered_add_path(&git, &repo_dir, &blanks, &prepared.paths).await?
            {
                return Err(format!(
                    "`{file}` now uses a Git filter; nothing was staged."
                ));
            }
            let mut args = vec![
                "--literal-pathspecs".to_owned(),
                "add".to_owned(),
                "--".to_owned(),
            ];
            args.extend(prepared.paths.iter().cloned());
            args
        }
        "git_commit" => {
            // Hooks are disabled by SafeGit's own empty hooks folder; `--no-verify` is never
            // passed. Signing is explicitly off, and no background maintenance starts.
            let author = prepared.author.as_ref().ok_or("Missing commit author")?;
            let config = commit_config(&blanks, author);
            let message = prepared.message.take().ok_or("Missing commit message")?;
            // The approval named this exact staged list; an index that changed since is a new
            // decision, not something to commit silently.
            if staged_paths(&git, &repo_dir, &blanks).await? != prepared.staged {
                return Err("The staged files changed during review; prepare a new commit".into());
            }
            let result = git
                .exec(
                    &repo_dir,
                    &config,
                    &["commit", "--no-gpg-sign", "-m", &message],
                    GIT_LIMIT,
                )
                .await;
            return finish(result, "git_commit");
        }
        "git_create_branch" => {
            let branch = prepared.branch.take().ok_or("Missing branch")?;
            if branch_exists(&git, &prepared.cwd, &blanks, &branch).await? {
                return Err(format!("Branch `{branch}` already exists."));
            }
            vec!["branch".to_owned(), branch]
        }
        "git_switch" => {
            let branch = prepared.branch.take().ok_or("Missing branch")?;
            if scoped {
                return Err(switch_scope_refusal(&top));
            }
            if !branch_exists(&git, &prepared.cwd, &blanks, &branch).await? {
                return Err(format!("Branch `{branch}` does not exist."));
            }
            if !changed_paths(&git, &repo_dir, &blanks).await?.is_empty() {
                return Err("Uncommitted changes are in the way; nothing was switched".into());
            }
            switch_filter_refusal(&git, &prepared.cwd, &blanks, &branch).await?;
            vec!["switch".to_owned(), "--no-guess".to_owned(), branch]
        }
        _ => return Err("Unknown Git write tool".into()),
    };
    let argv = owned.iter().map(String::as_str).collect::<Vec<_>>();
    let result = git.exec(&repo_dir, &blanks, &argv, GIT_LIMIT).await;
    finish(result, &prepared.tool)
}

fn finish(
    result: Result<crate::cli::command::CommandResult, GitError>,
    tool: &str,
) -> Result<Value, String> {
    match result {
        Ok(done) => Ok(json!({
            "status": "ok",
            "tool": tool,
            "output": done.stdout.chars().take(4096).collect::<String>(),
            "stderr": done.stderr.chars().take(4096).collect::<String>(),
        })),
        Err(GitError::Failed(error)) => {
            let detail = if error.stderr.trim().is_empty() {
                error.stdout.trim().to_owned()
            } else {
                error.stderr.trim().to_owned()
            };
            let detail = detail.chars().take(4096).collect::<String>();
            Err(if detail.is_empty() {
                format!("Git command failed ({}).", error.kind)
            } else {
                format!("Git command failed ({}): {detail}", error.kind)
            })
        }
        Err(error) => Err(format!("Git command failed: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global_file(dir: &Path, name: &str, email: &str) -> PathBuf {
        let path = dir.join(".gitconfig");
        std::fs::write(
            &path,
            format!("[user]\n\tname = {name}\n\temail = {email}\n"),
        )
        .unwrap();
        path
    }

    /// The lookup takes the file paths, so this test never reads the real home.
    #[tokio::test]
    async fn an_author_comes_from_the_repository_first_then_the_users_files() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let global = global_file(home.path(), "Global Author", "global@example.invalid");
        let git = SafeGit::new();
        let cwd = repo.path().to_string_lossy().into_owned();
        let author = resolve_identity(
            &git,
            &cwd,
            &[],
            (
                Some("Repo Author".into()),
                Some("repo@example.invalid".into()),
            ),
            std::slice::from_ref(&global),
        )
        .await
        .unwrap();
        assert_eq!(author.name, "Repo Author");
        assert_eq!(author.email, "repo@example.invalid");

        let from_global =
            resolve_identity(&git, &cwd, &[], (None, None), std::slice::from_ref(&global))
                .await
                .unwrap();
        assert_eq!(from_global.name, "Global Author");
        assert_eq!(from_global.email, "global@example.invalid");

        let missing = resolve_identity(&git, &cwd, &[], (None, None), &[]).await;
        assert!(missing.is_err());
        assert!(missing.unwrap_err().contains("user.name"));
    }

    /// D1: the original path of a rename has no status in front of it. Read as one, a name such as
    /// `öğrenci.txt` was cut inside a letter and the turn ended in a panic.
    #[test]
    fn a_diff_of_a_file_the_user_keeps_from_the_agent_is_withheld() {
        let diff = "diff --git a/private/notes.md b/private/notes.md\n--- a/private/notes.md\n+++ b/private/notes.md\n@@ -1 +1 @@\n-old\n+secret plan\ndiff --git a/src/a.rs b/src/a.rs\n+open change\n";
        let (text, withheld) = withhold_secret_diffs(diff, |side| side.starts_with("private"));
        assert!(!text.contains("secret plan"), "{text}");
        assert!(text.contains("+open change"));
        assert!(text.contains("Files closed to the file tools"));
        assert_eq!(withheld, vec!["private/notes.md".to_owned()]);
        let (text, withheld) = withhold_secret_diffs(diff, |_| false);
        assert!(text.contains("secret plan") && withheld.is_empty());
    }

    #[test]
    fn a_renamed_files_original_path_is_read_whole() {
        assert_eq!(
            status_paths(
                "R  yeni.txt\0öğrenci.txt\0 M ab.txt\0C  kopya.txt\0asıl.txt\0?? çiçek.md\0"
            ),
            [
                "yeni.txt",
                "öğrenci.txt",
                "ab.txt",
                "kopya.txt",
                "asıl.txt",
                "çiçek.md"
            ]
        );
    }

    #[tokio::test]
    async fn a_staged_rename_of_a_non_ascii_name_is_listed_by_status() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
                .args(args)
                .current_dir(repo.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(repo.path().join("öğrenci.txt"), "ad\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "first"]);
        git(&["mv", "öğrenci.txt", "yeni.txt"]);
        let cwd = repo.path().to_string_lossy().into_owned();
        let mut paths = changed_paths(&SafeGit::new(), &cwd, &[]).await.unwrap();
        paths.sort();
        assert_eq!(paths, ["yeni.txt", "öğrenci.txt"]);
    }

    #[test]
    fn attributes_with_a_filter_are_recognised_and_unset_ones_are_not() {
        assert!(attributes_use_filter("*.bin filter=lfs\n"));
        assert!(!attributes_use_filter("# *.bin filter=lfs\n"));
        assert!(!attributes_use_filter("*.bin -filter\n"));
        assert!(!attributes_use_filter("*.bin diff\n"));
        assert!(!attributes_use_filter("filter=lfs\n"));
        assert!(attributes_use_filter("\"*.bin\" filter=lfs diff\n"));
    }
}
