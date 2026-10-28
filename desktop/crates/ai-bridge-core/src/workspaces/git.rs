//! The branch and the number of changed files of a project (`GET_GIT_STATE`), for the project
//! headers of the review sheet.
//!
//! Three `git` commands in the project folder, all started by [`SafeGit`] (see there for what that
//! means):
//!
//! * `git rev-parse --abbrev-ref HEAD` - the branch, or `HEAD` on a detached head;
//! * `git config --show-scope --get-regexp <filter keys>` - which filter drivers the repository
//!   defines (to blank them below); it starts nothing;
//! * `git status --porcelain --ignore-submodules=all` - one line per changed (or untracked) path;
//!   the state is the number of lines. Every filter driver the listing showed is blanked for it,
//!   because a tracked file whose stat data changed is read through its `filter=` driver.
//!
//! A folder that is not a repository, a repository `git` cannot read (an unsafe owner, a global
//! `safe.directory` the builder does not read), a `git` that is not installed and a command that
//! runs out of time all answer the same: no branch and no changed files. The caller shows nothing
//! extra then, which is the honest reading of "unknown". A repository whose filter drivers cannot
//! be listed or blanked keeps its branch (`rev-parse` reads no file through a filter), and its
//! changed files are not counted.
//!
//! [`SafeGit`]: crate::vcs::safe_git::SafeGit

use crate::cli::command::CommandErrorKind;
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
use std::time::Duration;

/// How long each command may run. The branch and the filter listing run side by side, then the
/// status, so the longest a request waits is twice this.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(5);

/// The most `git status --porcelain` output read (a tree of several hundred thousand changes).
const MAX_STATUS_OUTPUT: usize = 32 * 1024 * 1024;

/// The most of the branch name read.
const MAX_BRANCH_OUTPUT: usize = 64 * 1024;

/// What `GET_GIT_STATE` answers: `branch` is `null` when there is none to give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitState {
    pub branch: Option<String>,
    pub changed_files: usize,
}

impl GitState {
    /// Not a repository, or nothing could be read.
    pub fn unknown() -> Self {
        Self {
            branch: None,
            changed_files: 0,
        }
    }
}

/// One line per path in `git status --porcelain`; a CRLF ending does not add one.
fn count_lines(text: &str) -> usize {
    text.lines().filter(|line| !line.is_empty()).count()
}

/// The git state of `working_dir`. Never fails: whatever cannot be had is the unknown state.
pub async fn git_state(working_dir: &str) -> GitState {
    git_state_with(&SafeGit::new(), working_dir).await
}

/// [`git_state`] with the git to run named (tests name one that is not installed).
async fn git_state_with(git: &SafeGit, working_dir: &str) -> GitState {
    let branch = git.exec(
        working_dir,
        &[],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        Limits {
            timeout: GIT_TIMEOUT,
            max_buffer: MAX_BRANCH_OUTPUT,
        },
    );
    let blanks = git.blanked_filters(working_dir);
    let (branch, blanks) = tokio::join!(branch, blanks);

    let branch = branch
        .ok()
        .map(|done| done.stdout.trim().to_owned())
        .filter(|name| !name.is_empty());
    // Without the blanks there is no safe status: the branch is all that is known.
    let changed_files = match blanks {
        Ok(blanks) => changed_files(git, working_dir, &blanks).await,
        Err(_) => 0,
    };
    GitState {
        branch,
        changed_files,
    }
}

/// The number of lines of `git status` run with the filter drivers `blanks` blanks.
async fn changed_files(git: &SafeGit, working_dir: &str, blanks: &[String]) -> usize {
    let status = git
        .exec(
            working_dir,
            blanks,
            &["status", "--porcelain", "--ignore-submodules=all"],
            Limits {
                timeout: GIT_TIMEOUT,
                max_buffer: MAX_STATUS_OUTPUT,
            },
        )
        .await;
    match status {
        Ok(done) => count_lines(&done.stdout),
        // More output than was read: the lines read are a lower bound, which beats saying clean.
        Err(GitError::Failed(error)) if matches!(error.kind, CommandErrorKind::OutputTooLarge) => {
            count_lines(&error.stdout)
        }
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vcs::safe_git::Support;

    #[test]
    fn counts_the_paths_git_lists() {
        assert_eq!(count_lines(""), 0);
        assert_eq!(count_lines(" M a.rs\n?? b.rs\n"), 2);
        assert_eq!(count_lines(" M a.rs\r\n?? b.rs\r\n"), 2);
        assert_eq!(count_lines("\n\n M a.rs"), 1);
    }

    // A `git` that is not installed, and a folder that is not there, are not errors: the caller
    // shows nothing extra (the answer is `{ branch: null, changedFiles: 0 }`).
    #[tokio::test]
    async fn a_git_that_is_not_installed_is_the_unknown_state() {
        let folder = tempfile::tempdir().unwrap();
        let support = Support::create_in(folder.path()).unwrap();
        let git = SafeGit::with_program("ai-bridge-no-such-git").with_support(support);
        let state = git_state_with(&git, folder.path().to_str().unwrap()).await;
        assert_eq!(state, GitState::unknown());
    }

    #[tokio::test]
    async fn a_folder_that_is_not_there_is_the_unknown_state() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        let state = git_state(missing.to_str().unwrap()).await;
        assert_eq!(state, GitState::unknown());
    }
}
