//! The Git panel's history: the commits of the branch that is checked out, a page at a time, and one
//! commit's message with what it changed. Both are reads through the safe `git`; nothing here moves a
//! branch or a file.

use super::fields;
use super::git::{fail, git_words, installed, missing, DIFF, READ};
use crate::cli::command::CommandErrorKind;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::vcs::safe_git::{GitError, SafeGit, GIT};
use serde_json::{json, Value};

/// Commits a page.
const PAGE: usize = 60;
/// The fields of a commit, `\x1f` between them and `\x1e` after each commit.
const FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%aI%x1f%D%x1f%s%x1e";

/// The commits in `git log`'s output: a record that lacks a field is no commit.
fn commits(output: &str) -> Vec<Value> {
    output
        .split('\u{1e}')
        .filter_map(|record| {
            let fields: Vec<&str> = record
                .trim_start_matches(['\r', '\n'])
                .split('\u{1f}')
                .collect();
            let [sha, parents, author, date, refs, subject] = fields[..] else {
                return None;
            };
            Some(json!({
                "sha": sha,
                "parents": parents.split_whitespace().collect::<Vec<_>>(),
                "author": author,
                "date": date,
                "refs": refs.split(", ").filter(|name| !name.is_empty()).collect::<Vec<_>>(),
                "subject": subject,
            }))
        })
        .collect()
}

/// A page of the history after the first `skip` commits, and whether there are more. A branch with no
/// commit yet has none.
async fn page(git: &SafeGit, root: &str, skip: usize) -> Result<(Vec<Value>, bool), GitError> {
    let blanks = git.blanked_filters(root).await?;
    if git
        .exec(
            root,
            &blanks,
            &["rev-parse", "--verify", "--quiet", "HEAD"],
            READ,
        )
        .await
        .is_err()
    {
        return Ok((vec![], false));
    }
    let skip = format!("--skip={skip}");
    let count = format!("--max-count={}", PAGE + 1);
    let args = [
        "log",
        "--topo-order",
        "--decorate=short",
        "--no-color",
        "--no-show-signature",
        FORMAT,
        &skip,
        &count,
        "HEAD",
        "--",
    ];
    let mut found = commits(&git.exec(root, &blanks, &args, READ).await?.stdout);
    let more = found.len() > PAGE;
    found.truncate(PAGE);
    Ok((found, more))
}

/// A commit by its hash, and by nothing else: no name, range or option reaches git.
fn valid_sha(sha: &str) -> bool {
    (7..=64).contains(&sha.len()) && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One commit: its whole message and its diff against its first parent, which for a merge is what the
/// merge brought in. `Ok((message, diff, truncated))`.
async fn change(git: &SafeGit, root: &str, sha: &str) -> Result<(String, String, bool), GitError> {
    let blanks = git.blanked_filters(root).await?;
    let args = [
        "-c",
        "core.quotePath=false",
        "log",
        "-1",
        "-m",
        "--first-parent",
        "--no-show-signature",
        "--format=%B%x1e",
        "-p",
        "-M",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        sha,
        "--",
    ];
    let (output, truncated) = match git.exec(root, &blanks, &args, DIFF).await {
        Ok(done) => (done.stdout, false),
        Err(GitError::Failed(error)) if matches!(error.kind, CommandErrorKind::OutputTooLarge) => {
            (error.stdout, true)
        }
        Err(error) => return Err(error),
    };
    let (message, diff) = output.split_once('\u{1e}').unwrap_or((&output, ""));
    Ok((
        message.trim().to_owned(),
        diff.trim_start_matches(['\r', '\n']).to_owned(),
        truncated,
    ))
}

/// `GET_GIT_HISTORY`
pub(super) async fn get_history(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(root) = request.payload_non_empty_str("workingDir") else {
        fail(&ctx, &request, "workingDir is required.");
        return Ok(());
    };
    if !installed(GIT) {
        missing(&ctx, &request, GIT, "git_missing");
        return Ok(());
    }
    let skip = request
        .payload
        .as_ref()
        .and_then(|payload| payload.get("skip"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    match page(&SafeGit::new(), root, skip).await {
        Ok((commits, more)) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("commits", commits.into()),
                ("more", more.into()),
            ]),
        ),
        Err(error) => fail(&ctx, &request, git_words(&error)),
    }
    Ok(())
}

/// `GET_GIT_COMMIT`
pub(super) async fn get_commit(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(root), Some(sha)) = (
        request.payload_non_empty_str("workingDir"),
        request.payload_non_empty_str("sha"),
    ) else {
        fail(&ctx, &request, "workingDir and sha are required.");
        return Ok(());
    };
    if !valid_sha(sha) {
        fail(&ctx, &request, "Invalid commit");
        return Ok(());
    }
    if !installed(GIT) {
        missing(&ctx, &request, GIT, "git_missing");
        return Ok(());
    }
    match change(&SafeGit::new(), root, sha).await {
        Ok((message, diff, truncated)) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("message", message.into()),
                ("diff", diff.into()),
                ("truncated", truncated.into()),
            ]),
        ),
        Err(error) => fail(&ctx, &request, git_words(&error)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::git::{tests::repository, user_git};
    use super::*;

    async fn git(root: &str, args: &[&str]) {
        user_git(root, args.iter().map(|arg| (*arg).to_owned()).collect())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_history_is_the_branchs_commits_with_their_parents_and_names() {
        let folder = repository().await;
        let root = folder.path().to_str().unwrap();
        let safe = SafeGit::new();
        assert_eq!(page(&safe, root, 0).await.unwrap(), (vec![], false));

        git(
            root,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "first, with a | and \"quotes\"",
            ],
        )
        .await;
        git(root, &["tag", "v1"]).await;
        git(root, &["switch", "-q", "-c", "side"]).await;
        git(
            root,
            &["commit", "-q", "--allow-empty", "-m", "on the side"],
        )
        .await;
        git(root, &["switch", "-q", "main"]).await;
        git(root, &["commit", "-q", "--allow-empty", "-m", "on main"]).await;
        git(
            root,
            &["merge", "-q", "--no-ff", "-m", "bring it in", "side"],
        )
        .await;

        let (found, more) = page(&safe, root, 0).await.unwrap();
        assert!(!more);
        assert_eq!(found.len(), 4);
        assert_eq!(found[0]["subject"], "bring it in");
        assert_eq!(found[0]["parents"].as_array().unwrap().len(), 2);
        assert_eq!(found[0]["refs"], json!(["HEAD -> main"]));
        assert_eq!(found[3]["subject"], "first, with a | and \"quotes\"");
        assert_eq!(found[3]["refs"], json!(["tag: v1"]));
        assert_eq!(found[3]["parents"], json!([]));
        assert_eq!(found[3]["author"], "Test");
        assert_eq!(page(&safe, root, 3).await.unwrap().0.len(), 1);
    }

    #[tokio::test]
    async fn a_commit_shows_its_message_and_what_it_changed_a_merge_what_it_brought_in() {
        let folder = repository().await;
        let root = folder.path().to_str().unwrap();
        let safe = SafeGit::new();
        std::fs::write(folder.path().join("çay.txt"), "one\n").unwrap();
        git(root, &["add", "-A"]).await;
        git(root, &["commit", "-q", "-m", "first\n\nThe body."]).await;
        git(root, &["switch", "-q", "-c", "side"]).await;
        std::fs::write(folder.path().join("b.txt"), "two\n").unwrap();
        git(root, &["add", "-A"]).await;
        git(root, &["commit", "-q", "-m", "side"]).await;
        git(root, &["switch", "-q", "main"]).await;
        git(root, &["merge", "-q", "--no-ff", "-m", "merge", "side"]).await;

        let (found, _) = page(&safe, root, 0).await.unwrap();
        let sha = |i: usize| found[i]["sha"].as_str().unwrap().to_owned();
        let (message, diff, truncated) = change(&safe, root, &sha(2)).await.unwrap();
        assert_eq!(message, "first\n\nThe body.");
        assert!(diff.starts_with("diff --git a/çay.txt b/çay.txt"), "{diff}");
        assert!(diff.contains("+one") && !truncated);
        let (message, diff, _) = change(&safe, root, &sha(0)).await.unwrap();
        assert_eq!(message, "merge");
        assert!(diff.contains("+two") && !diff.contains("+one"), "{diff}");
    }

    #[test]
    fn only_a_hash_names_a_commit() {
        assert!(valid_sha("8bea9d8e"));
        for sha in ["HEAD", "main..side", "--output=x", "abc", "8bea9d8g", ""] {
            assert!(!valid_sha(sha), "{sha}");
        }
    }
}
