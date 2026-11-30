# Pull request review

The fifth part of the Jira and Bitbucket board: the **Pull requests** tab. It lists your open
pull requests on your Bitbucket Data Center, shows a pull request's changes and discussion, lets
you comment, approve or ask for work, and has the built-in agent review a pull request for you.
The agent's comments are **drafts in the app**: nothing reaches Bitbucket until you post the ones
you choose.

## Where

**Board › Pull requests** (the board is in the session rail and in Ctrl+K). Two lists:

- **Waiting for my review**: open pull requests where you are a reviewer.
- **Opened by me**: your own open pull requests.

Each row shows the repository and number, the title, the branches, the author, when it last
changed, how many reviewers approved or asked for work, and the comment count.

## A pull request

Click a row.

- **Changes**: the diff as Bitbucket gives it, a block per file (click a file's name to fold it),
  every line with its number before and after the change. Hover a line and click the bubble to
  comment **on that line**; the comment is posted when you click Post.
- **Activity**: the description and the comments so far, each with the file and line it is on,
  and a box for a comment on the pull request as a whole.
- **Approve**, **Needs work**, **Clear my verdict**: your verdict as a reviewer. Each is sent only
  by its own click.
- **Open in Bitbucket** opens the pull request's page in your browser.

Comments and descriptions are shown as the plain text Bitbucket keeps, never as HTML.

## A review by the agent

On the **Review drafts** tab:

1. **Review in**: pick where the review runs.
   - **The app's own copy of the repository**, the first entry and the default: the agent reads
     the branch in a copy the app keeps for itself, as the automatic reviews do
     ([The agent reviews every pull request](../205-agent_reviews_every_pull_request/en.md)).
   - **A project folder** that is a clone of the pull request's repository (the app finds these
     from their git remotes). The built-in agent then reads the pull request's branch **in a
     checkout of its own**: the app fetches the branch with your git, makes a temporary worktree
     at the pull request's commit, and runs the agent there in read-only (plan) mode, as a separate
     process. It reads the diff and the files around each change. Your folder, its branch and its
     changes are not touched, and the checkout is removed when the review ends.
   - **Choose a folder...**: the system's folder dialog, for a clone that is not
     in your project list. The folder is taken only when its Git remote is the pull request's
     repository; otherwise the tab says so and the choice stays where it was. A folder chosen this
     way is offered again on every pull request of that repository (kept in this window's storage,
     the last five per repository), and the app checks it again when the review starts.
   - **The diff alone (no checkout)**: the model reads the diff and what the pull request says,
     with no checkout. It says so above the drafts.
2. **Review with the agent**. A review in a checkout can take several minutes.
3. The result is a short summary and a list of **drafts**. Each has the place it is about
   (`path:line`, a file, or the pull request), a severity (`bug`, `risk`, `nit`) and its text.
   - Edit a draft's text freely.
   - **Discard** drops one. **Discard all drafts** drops the review.
   - Tick the drafts you want and click **Post chosen**. They are posted one at a time; a draft
     Bitbucket refuses keeps its error and stays a draft.
   - A posted draft is marked **Posted** and cannot be posted twice.

Nothing is ticked for you. A review never approves, never asks for work and never comments by
itself.

The review and its drafts are saved on this computer (`~/.ai-bridge/atlassian-reviews.json`), so
they are still there after the app restarts. A draft you posted stays marked as posted, and a draft
you discarded does not come back. What you typed into a draft and have not posted lives in the
window until you post it. The app also reviews the listed pull requests by itself and shows whether
each looks ready to merge: see
[Pull request readiness](../165-pull_request_readiness_and_automatic_review/en.md).

Every draft's place is checked against the diff before you see it, so a posted draft lands where
Bitbucket accepts it: a line the diff does not show becomes a comment on the file, and a file the
diff does not have becomes a comment on the pull request with the path in its text.

## How it talks to Bitbucket

Documented REST API only (`/rest/api/1.0`):

- the lists: `GET /dashboard/pull-requests?role=REVIEWER|AUTHOR&state=OPEN`
- one pull request, its diff and activity: `GET .../pull-requests/{id}`, `/diff`, `/activities`
- whether it can be merged: `GET .../pull-requests/{id}/merge`
- a comment: `POST .../pull-requests/{id}/comments` (with an `anchor` for a line)
- a verdict: `PUT .../pull-requests/{id}/participants/{userSlug}` with `APPROVED`, `NEEDS_WORK` or
  `UNAPPROVED`. Your user is found from the `X-AUSERNAME` answer header; a server that does not
  send it cannot take a verdict from the app, and the app says so.

The review in a checkout uses your own `git fetch` and `git worktree`, and the app's helper
program (`ai-bridge-agent-tools run`, the same built-in agent the `aib` command runs) in plan mode.

## Messages

`GET_BITBUCKET_PULL_REQUESTS`, `GET_BITBUCKET_PULL_REQUEST`,
`CREATE_BITBUCKET_PULL_REQUEST_COMMENT`, `SET_BITBUCKET_PULL_REQUEST_STATUS`,
`REVIEW_BITBUCKET_PULL_REQUEST`; core in `atlassian/bitbucket.rs` and `handlers/atlassian_work.rs`,
page in `webview/src/pages/BoardPage/`.

## Not yet

- Replying to a comment, tasks, merging and declining.
- Comments shown inside the diff next to their line (they are on the Activity tab).
- A diff Bitbucket cuts for size is reviewed only as far as it came.
- Checked only against a local fake server. The review in a checkout was not run end to end
  against a real server.
