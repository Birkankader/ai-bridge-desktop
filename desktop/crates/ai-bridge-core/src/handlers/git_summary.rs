//! What the summary beside a chat says of its project (`GET_GIT_SUMMARY`): the branch, how much is
//! not committed yet, and how far the branch is from the one it left.
//!
//! It is read by itself, without a click, so it goes through the safe git as the Git view's own
//! reads do (`git.rs`), and it changes nothing: no fetch, so what a remote branch is compared with
//! is that branch as it was fetched last.
//!
//! Git does not record which branch another one was made from, so the base is found: of the main
//! branches a repository usually has (the one the remote calls its default, `main`, `master`,
//! `develop`, `dev`), on a remote or here, the one the current branch has the fewest commits of its
//! own beyond. A branch made from `develop` is so compared with `develop`, not with `main`.

use super::fields;
use super::git::{self, Status};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

const READ: Limits = Limits {
    timeout: Duration::from_secs(30),
    max_buffer: 8 * 1024 * 1024,
};
/// Names a main branch goes by, the likeliest first.
const MAIN_NAMES: [&str; 4] = ["main", "master", "develop", "dev"];
/// Git does not count the lines of a file it does not track, so the app reads them: at most this
/// many files and bytes, and past it the count is said to be a part (`partly`).
const MAX_NEW_FILES: usize = 400;
const MAX_NEW_FILE: u64 = 2 * 1024 * 1024;
const MAX_NEW_BYTES: u64 = 32 * 1024 * 1024;
/// How many branches are offered to compare with, the ones worked on last first.
const MAX_BRANCHES: usize = 200;

/// The branch a branch is compared with, and how far apart the two are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Base {
    /// As git writes it short: `origin/main`, `develop`.
    pub(super) name: String,
    /// The commits the current branch has and the base does not, and the other way round.
    pub(super) ahead: u64,
    pub(super) behind: u64,
}

/// A branch of the repository: its short name, its full one and its commit.
struct Branch {
    name: String,
    full: String,
    commit: String,
    /// The branch a remote's `HEAD` stands for.
    stands_for: Option<String>,
}

async fn branches(git: &SafeGit, root: &str, only: &[String]) -> Result<Vec<Branch>, GitError> {
    let mut args = vec![
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%09%(refname:short)%09%(objectname)%09%(symref)",
    ];
    args.extend(only.iter().map(String::as_str));
    let done = git.exec(root, &[], &args, READ).await?;
    Ok(done
        .stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some(Branch {
                full: fields.next()?.to_owned(),
                name: fields.next()?.to_owned(),
                commit: fields.next()?.to_owned(),
                stands_for: fields
                    .next()
                    .filter(|target| !target.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect())
}

/// How many commits `HEAD` has beyond `commit`, and how many `commit` has beyond `HEAD`.
async fn apart(git: &SafeGit, root: &str, commit: &str) -> Option<(u64, u64)> {
    let range = format!("{commit}...HEAD");
    let done = git
        .exec(
            root,
            &[],
            &["rev-list", "--count", "--left-right", &range],
            READ,
        )
        .await
        .ok()?;
    let mut counts = done.stdout.split_whitespace().map(str::parse::<u64>);
    let behind = counts.next()?.ok()?;
    let ahead = counts.next()?.ok()?;
    Some((ahead, behind))
}

/// The branch `current` most likely left (see the module comment). `None` when the repository has
/// no main branch besides the current one.
pub(super) async fn find_base(git: &SafeGit, root: &str, current: Option<&str>) -> Option<Base> {
    let mut patterns = vec!["refs/remotes/*/HEAD".to_owned()];
    for name in MAIN_NAMES {
        patterns.push(format!("refs/remotes/*/{name}"));
        patterns.push(format!("refs/heads/{name}"));
    }
    let found = branches(git, root, &patterns).await.ok()?;
    let own = current.map(|name| format!("refs/heads/{name}"));
    let default = found.iter().find_map(|branch| branch.stands_for.clone());
    // Told apart by where they stand in this order when two are as near: the remote's default
    // branch, then a remote's, then one here, each by how likely its name is.
    let mut candidates: Vec<((bool, bool, usize), &Branch)> = found
        .iter()
        .filter(|branch| branch.stands_for.is_none() && Some(&branch.full) != own.as_ref())
        .map(|branch| {
            let last = branch.full.rsplit('/').next().unwrap_or_default();
            let place = MAIN_NAMES.iter().position(|name| *name == last);
            let order = (
                Some(&branch.full) != default.as_ref(),
                branch.full.starts_with("refs/heads/"),
                place.unwrap_or(MAIN_NAMES.len()),
            );
            (order, branch)
        })
        .collect();
    // The default branch may have another name than the four.
    let mut named = Vec::new();
    if let Some(default) = default.filter(|full| !candidates.iter().any(|(_, b)| b.full == *full)) {
        named = branches(git, root, &[default]).await.unwrap_or_default();
    }
    candidates.extend(named.iter().map(|branch| ((false, false, 0), branch)));
    candidates.sort_by_key(|(order, _)| *order);
    // Two branches at one commit are as far away; the first of them says it.
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|(_, branch)| seen.insert(branch.commit.as_str()));

    let distances = futures_util::future::join_all(
        candidates
            .iter()
            .map(|(_, branch)| apart(git, root, &branch.commit)),
    )
    .await;
    candidates
        .iter()
        .zip(distances)
        .filter_map(|((_, branch), distance)| distance.map(|distance| (branch, distance)))
        // The first of the nearest, so the order above decides between equals.
        .min_by_key(|(_, (ahead, _))| *ahead)
        .map(|(branch, (ahead, behind))| Base {
            name: branch.name.clone(),
            ahead,
            behind,
        })
}

/// Added and removed lines, and whether some of the new files were not read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Lines {
    added: u64,
    removed: u64,
    partly: bool,
}

/// The sum of a `git diff --numstat`; a binary file has `-` in both places and no lines.
fn sum_of(numstat: &str) -> Lines {
    let mut lines = Lines::default();
    for row in numstat.lines() {
        let mut counts = row.split('\t').map(|count| count.parse::<u64>().ok());
        lines.added += counts.next().flatten().unwrap_or(0);
        lines.removed += counts.next().flatten().unwrap_or(0);
    }
    lines
}

/// The lines of files git does not count: the ones it does not track.
fn lines_of_new(root: &Path, paths: Vec<PathBuf>) -> (u64, bool) {
    let mut added = 0;
    let mut left = MAX_NEW_BYTES;
    let mut partly = paths.len() > MAX_NEW_FILES;
    for path in paths.iter().take(MAX_NEW_FILES) {
        let path = root.join(path);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if meta.len() > MAX_NEW_FILE || meta.len() > left {
            partly = true;
            continue;
        }
        left -= meta.len();
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&path)
            .and_then(|file| file.take(MAX_NEW_FILE).read_to_end(&mut bytes));
        // A NUL near the start is how git tells a binary file too.
        if read.is_err() || bytes.iter().take(8_000).any(|byte| *byte == 0) {
            continue;
        }
        added += bytes.iter().filter(|byte| **byte == b'\n').count() as u64;
        added += u64::from(bytes.last().is_some_and(|byte| *byte != b'\n'));
    }
    (added, partly)
}

/// How many lines the working tree has more and fewer than the last commit.
async fn count_lines(
    git: &SafeGit,
    root: &str,
    status: &Status,
    born: bool,
) -> Result<Lines, GitError> {
    if status.files.is_empty() {
        return Ok(Lines::default());
    }
    let mut lines = Lines::default();
    if born {
        let settings = git.for_work_tree(root).await?;
        let args = [
            "diff",
            "--numstat",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "HEAD",
        ];
        lines = sum_of(&git.exec(root, &settings, &args, READ).await?.stdout);
    }
    // Without a commit there is nothing to compare with, and every file is new.
    let new: Vec<PathBuf> = status
        .files
        .iter()
        .filter(|file| !born || file.kind == "untracked")
        .map(|file| PathBuf::from(&file.path))
        .collect();
    let top = PathBuf::from(root);
    let (added, partly) = tokio::task::spawn_blocking(move || lines_of_new(&top, new))
        .await
        .unwrap_or((0, true));
    lines.added += added;
    lines.partly = partly;
    Ok(lines)
}

/// The commit `HEAD` is at; `None` in a repository without one.
pub(super) async fn head_commit(git: &SafeGit, root: &str) -> Option<String> {
    let args = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
    let done = git.exec(root, &[], &args, READ).await.ok()?;
    let commit = done.stdout.trim();
    (!commit.is_empty()).then(|| commit.to_owned())
}

async fn summary(git: &SafeGit, root: &str) -> Result<Value, GitError> {
    let (status, head, remotes) = tokio::join!(
        git::read_status(git, root),
        head_commit(git, root),
        git.exec(root, &[], &["remote"], READ)
    );
    let status = status?;
    let current = status.branch.as_deref();
    let (lines, base) = tokio::join!(count_lines(git, root, &status, head.is_some()), async {
        match head {
            Some(_) => find_base(git, root, current).await,
            None => None,
        }
    });
    let lines = lines?;
    let unmerged = status
        .files
        .iter()
        .filter(|file| file.kind == "unmerged")
        .count();
    Ok(json!({
        "status": "ok",
        "repository": true,
        "root": root,
        "branch": status.branch,
        "detached": status.detached,
        "head": head,
        "upstream": status.upstream,
        "ahead": status.ahead,
        "behind": status.behind,
        "remote": remotes.is_ok_and(|done| !done.stdout.trim().is_empty()),
        "files": status.files.len(),
        "unmerged": unmerged,
        "added": lines.added,
        "removed": lines.removed,
        "partly": lines.partly,
        "base": base.map(|base| json!({
            "name": base.name,
            "ahead": base.ahead,
            "behind": base.behind,
        })),
    }))
}

/// `GET_GIT_SUMMARY { workingDir }`. A folder that is no repository is an answer, not an error.
pub(super) async fn get_summary(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(root) = git::repository_root(&ctx, &request).await else {
        return Ok(());
    };
    match summary(&SafeGit::new(), &root).await {
        Ok(Value::Object(answer)) => ctx.ack(&request, answer),
        Ok(_) => {}
        Err(error) => git::fail(&ctx, &request, git::git_words(&error)),
    }
    Ok(())
}

/// `GET_GIT_BRANCHES { workingDir }`: the branches here and on the remotes, the ones worked on last
/// first, and the one the current branch most likely left.
pub(super) async fn get_branches(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(root) = git::repository_root(&ctx, &request).await else {
        return Ok(());
    };
    let git = SafeGit::new();
    let every = ["refs/heads".to_owned(), "refs/remotes".to_owned()];
    let (found, current) = tokio::join!(branches(&git, &root, &every), git::current_branch(&root));
    match found {
        Ok(found) => {
            let base = find_base(&git, &root, current.as_deref()).await;
            let names: Vec<Value> = found
                .into_iter()
                .filter(|branch| branch.stands_for.is_none())
                .take(MAX_BRANCHES)
                .map(|branch| json!(branch.name))
                .collect();
            ctx.ack(
                &request,
                fields([
                    ("status", "ok".into()),
                    ("repository", true.into()),
                    ("current", current.map_or(Value::Null, Value::from)),
                    ("base", base.map_or(Value::Null, |base| json!(base.name))),
                    ("branches", names.into()),
                ]),
            );
        }
        Err(error) => git::fail(&ctx, &request, git::git_words(&error)),
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::cli::command::{Command, CommandOptions};

    /// The user's own git in `folder`, whatever this machine's config says of line ends and signing.
    pub(crate) async fn run(folder: &Path, args: &[&str]) {
        let mut all: Vec<String> = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ]
        .map(str::to_owned)
        .to_vec();
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        Command::new("git", all)
            .with_options(CommandOptions {
                cwd: Some(folder.to_owned()),
                ..CommandOptions::default()
            })
            .exec()
            .await
            .unwrap_or_else(|error| panic!("git {args:?}: {error}"));
    }

    pub(crate) async fn commit(folder: &Path, name: &str, text: &str) {
        std::fs::write(folder.join(name), text).unwrap();
        run(folder, &["add", name]).await;
        run(folder, &["commit", "-q", "-m", name]).await;
    }

    async fn summary_of(folder: &Path) -> Value {
        summary(&SafeGit::new(), folder.to_str().unwrap())
            .await
            .unwrap()
    }

    #[test]
    fn a_binary_file_has_no_lines() {
        assert_eq!(
            sum_of("3\t1\tsrc/a.rs\n-\t-\tlogo.png\n10\t0\tb.txt\n"),
            Lines {
                added: 13,
                removed: 1,
                partly: false
            }
        );
    }

    #[tokio::test]
    async fn new_files_count_and_the_branch_is_compared_with_the_one_it_left() {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        run(at, &["init", "-q", "-b", "main"]).await;
        commit(at, "a.txt", "one\ntwo\n").await;
        run(at, &["switch", "-q", "-c", "develop"]).await;
        commit(at, "b.txt", "b\n").await;
        run(at, &["switch", "-q", "-c", "feature/x"]).await;
        commit(at, "c.txt", "c\n").await;
        std::fs::write(at.join("a.txt"), "one\n2\n").unwrap();
        std::fs::write(at.join("new.txt"), "1\n2\n3").unwrap();
        std::fs::write(at.join("picture.bin"), [0u8, 10, 10, 10]).unwrap();

        let told = summary_of(at).await;
        assert_eq!(told["branch"], "feature/x");
        assert_eq!(told["files"], 3);
        // One line of a.txt changed; three lines of the new file, whose last one has no line end.
        assert_eq!(
            (told["added"].as_u64(), told["removed"].as_u64()),
            (Some(4), Some(1))
        );
        assert_eq!(told["partly"], false);
        // Two commits beyond main, one beyond develop.
        assert_eq!(
            told["base"],
            json!({"name": "develop", "ahead": 1, "behind": 0})
        );
        assert_eq!(told["remote"], false);
    }

    #[tokio::test]
    async fn the_main_branch_is_compared_with_its_remote_one() {
        let folder = tempfile::tempdir().unwrap();
        let (far, near) = (folder.path().join("far"), folder.path().join("near"));
        std::fs::create_dir(&far).unwrap();
        run(&far, &["init", "-q", "-b", "trunk"]).await;
        commit(&far, "a.txt", "one\n").await;
        run(folder.path(), &["clone", "-q", "far", "near"]).await;
        commit(&near, "b.txt", "b\n").await;

        let told = summary_of(&near).await;
        // Named by the remote's HEAD: the branch has none of the usual names.
        assert_eq!(
            told["base"],
            json!({"name": "origin/trunk", "ahead": 1, "behind": 0})
        );
        assert_eq!(
            (told["ahead"].as_u64(), told["files"].as_u64()),
            (Some(1), Some(0))
        );
        assert_eq!(told["remote"], true);
    }

    #[tokio::test]
    async fn a_repository_without_a_commit_has_only_new_files() {
        let folder = tempfile::tempdir().unwrap();
        run(folder.path(), &["init", "-q", "-b", "main"]).await;
        std::fs::write(folder.path().join("a.txt"), "one\ntwo\n").unwrap();
        run(folder.path(), &["add", "a.txt"]).await;
        std::fs::write(folder.path().join("b.txt"), "one\n").unwrap();

        let told = summary_of(folder.path()).await;
        assert_eq!(
            (told["files"].as_u64(), told["added"].as_u64()),
            (Some(2), Some(3))
        );
        assert!(told["head"].is_null() && told["base"].is_null());
    }

    #[test]
    fn what_is_too_large_to_count_is_said() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("small.txt"), "1\n").unwrap();
        std::fs::File::create(folder.path().join("large.txt"))
            .unwrap()
            .set_len(MAX_NEW_FILE + 1)
            .unwrap();
        assert_eq!(
            lines_of_new(
                folder.path(),
                vec!["small.txt".into(), "large.txt".into(), "gone.txt".into()]
            ),
            (1, true)
        );
    }
}
