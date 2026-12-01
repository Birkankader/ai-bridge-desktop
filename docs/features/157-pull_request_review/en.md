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
- **Approve** and **Needs work**, at the top of the page, hold your verdict as a reviewer. The
  one that is yours looks pressed. Press it again to take the verdict back. Each verdict is sent
  only when you click it. The app learns who you are from the pull request's own answer. If the
  server does not say, neither button looks pressed and the **⋯** menu offers **Clear my
  verdict**.
- The reviewers are one stack of avatars beside the branches with **x/y approved**. Point at the
  stack to see each reviewer's verdict.
- The **⋯** menu has **Export comments** (as a PDF), **Open in Bitbucket** and, when needed,
  **Clear my verdict**.

Comments and descriptions are shown as the plain text Bitbucket keeps, never as HTML.

## A review by the agent

On the **Review drafts** tab the readiness panel shrinks to one line: its headline and a small
mark for each gate. Its arrow opens the whole panel. The review comes first, shown only once: the
score ring, the verdict, who reviewed, when, how long it took, and a short mark saying what was
read (**Read the branch**, **3 reviewers** or **Diff only**). Point at the mark for the full
story. A long summary shows two lines until you press **Show all**.

1. **Review again** (or **Review with the agent**) starts a review. Its arrow, **Review in**,
   picks where the review runs. A place other than the app's own copy is named under the
   verdict.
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
2. A review in a checkout can take several minutes. If the provider is busy (HTTP 429), down, or
   sends back a reply that cannot be used, the review does not fail. It waits and asks again by
   itself, and the step line says so and when it will ask. See
   [Pull request readiness](../165-pull_request_readiness_and_automatic_review/en.md).
3. The result is a list of **findings**, the review's draft comments, **grouped by file**.
   Comments on the pull request as a whole come first. After them comes the file with the worst
   finding. Within a file, the worst finding comes first, then by line.
   - A finding is on a file when the reviewer named it, even with a path written loosely (with
     `a/` or `b/`, `./`, backslashes, another letter case, the line after a colon or `#L`, the
     review checkout's folder before it, or only the end of the path, when just one changed file
     fits). A file the diff does not have, such as code the change calls, still gets its own
     group, marked **Not in the diff** in place of **Open in Changes**. Its findings are posted on
     the pull request, with the file and line at the start of their text. Each finding shows its
   kind (**Bug**, **Risk**, **Small thing**, or the reviewer's own word), its line and its text.
   - The filters above the list (**All**, **Bug**, **Risk**, **Small thing**) show one kind at a
     time, with how many of each there are.
   - A bug shows its line and three lines on each side from the diff. For the other kinds,
     **Show code** opens them. **Open in Changes**, or a click on the line, opens the Changes tab
     at that line, marked.
   - The text is for reading. **Edit**, or a double click, turns it into a box. **Ctrl+Enter**
     keeps the new text and **Esc** cancels. An edited finding is marked **edited**.
   - **Discard** takes a finding off the list, with **Undo** on its line while you stay on the
     tab. When you leave the tab, it is gone from the saved review too. **Discard all drafts**,
     in the review's **⋯** menu, drops the whole review.
   - Keys on a finding: **j** and **k** (or the arrows) move, **x** chooses, **e** edits, **c**
     shows or hides the code, **Delete** discards.
   - The bar at the foot of the tab stays in view. It has a checkbox that chooses all of them,
     how many are chosen, **Fix in a chat** and **Post to Bitbucket (n)**. Fix in a chat opens
     with the chosen findings ticked, or every finding when none is chosen. Post sends the chosen
     findings one at a time. A finding Bitbucket refuses keeps its error and stays a draft.
   - A posted finding moves to **Posted to Bitbucket** at the end, closed at first, and cannot be
     posted twice.

Nothing is chosen for you, and nothing can be posted until you choose. A review never approves,
never asks for work and never comments by itself.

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
  send it cannot take a verdict from the app, and the app says so. The same header on the pull
  request's own answer tells the page which verdict is yours, with no extra request.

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
