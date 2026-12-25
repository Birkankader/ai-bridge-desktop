# Review the changes in the Git panel

The Board (**Jira & PRs** in the session rail) reviews a Bitbucket pull request with the agent and gives it a score. The same review is now one click away for work that is not a pull request yet: **Review** in the Git panel.

## What it does

**Review** sends the changes that are not committed to the chat's model, with the same instructions and answer shape as a pull request's review on the Board:

- **What is read:** every change to a file Git tracks, against the last commit, staged or not. In a repository with no commit yet, what is staged. Files Git does not track yet are not in it; stage them to have them read.
- **What is left out:** a file whose name says it holds secrets (`.env`, `.npmrc`, key files) and a file on **Files closed to the file tools** (Settings › Permissions), as the agent's own `git_diff` leaves them out. The review says how many were left out, and their names are in its tooltip.
- **What comes back:** a score from 0 to 100 and its verdict (**Ready to commit** at 80 or more with no bug, **Not ready** below 50, **Worth a look first** in between; a bug keeps the score at 60 or less, and without a bug or a risk it is never below 80), the reviewer's summary, and its comments, bugs first, then risks, then small things, then unused code, which never lowers the score ([218](../218-review_scores_you_can_read/en.md)). A comment on a changed file names the file and line, and a click opens that file's diff: under the list of files while the panel stands at the side of the chat, beside the list when the panel is wide.

The model is the chat's own, or the active provider profile's in a window with no built-in chat. The summary and comments are written in Turkish, as the Board's are.

Nothing is saved, posted or changed: the review stays in the panel until you close it, review again or pick another repository. A large change can take a few minutes; the panel says that the model is reading.

## Where this lives

`REVIEW_GIT_CHANGES` in `desktop/crates/ai-bridge-core/src/handlers/git.rs`, which reads the diff through the safe git, puts it in the shape of Bitbucket's diff (`atlassian::bitbucket::diff_from_unified`) and judges the reply with `atlassian::reviews::judge`; the panel's part is `webview/src/pages/ChatPage/panels/GitReviewResult.tsx`. See [the Git panel](../107-git_panel_and_review/en.md).
