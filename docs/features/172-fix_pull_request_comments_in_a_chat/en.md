# Fix a pull request's comments in a chat

A pull request's page on the Board (**Jira & PRs** in the session rail) can now hand the comments you
choose to a new AI Bridge chat that fixes them: the comments people wrote on Bitbucket, their replies,
and the drafts of the app's own review. The chat opens in a clone of the repository, on the pull
request's own branch, and starts at once with those comments as its first message.

This builds on [Pull request review](../157-pull_request_review/en.md) and
[Export a pull request's comments as a PDF](../171-export_pull_request_comments_as_pdf/en.md),
whose list of comments it shares.

## How to fix comments

1. Open **Jira & PRs › Pull requests** and click a pull request (one you opened, or any open one).
2. Click **Fix in a chat**. It is where the feedback is, while the pull request is open:
   - beside the page's tabs while **Changes** or **Activity** is open, with how many comments, drafts
     and failed builds it ticks at first, as **Fix in a chat (4)**. It stays in view as you scroll, and
     is off when there are no comments, no review drafts and no failed builds;
   - in the **Agent review** detail of the readiness panel, while the app's review of the latest
     commit asks for changes (that detail opens by itself then);
   - on the **Review drafts** tab, in the bar at the foot, beside **Post to Bitbucket**: the other way
     out for a draft, a chat that changes the code instead of a comment on Bitbucket. It takes the
     drafts you ticked, or all of them when none is ticked.

   All of them open the same dialog, and so does the one in the **Builds** detail when a build failed
   ([182](../182-build_status_in_pull_request_readiness/en.md)). Up to 0.50.0 the button sat at the top
   of the page, among the window's own controls, where it was easy to miss.
3. **Clone of the repository**: the project folders whose git remote is this repository are offered
   first, then folders you chose for this pull request before; **Choose a folder...** opens the
   system's folder dialog and takes a folder only when it is a clone of this repository.
4. **Put the folder on the pull request's branch** is ticked at first (see below).
5. Tick the comments to fix. At first every comment and reply of a thread that is still open is
   ticked, and every draft not yet posted; a thread Bitbucket says is resolved shows **Resolved**
   and is not ticked, and a posted draft is not ticked (it is a Bitbucket comment now), nor is a
   draft somebody already said on the pull request (their comment is the one to fix).
   **Select all** and **Select none** work as in the export.
6. Write a note for the chat if you like (which comments to leave alone, tests to run).
7. Click **Start chat**. A new chat opens in that folder and sends its first message at once.

## What putting the folder on the branch does

With the box ticked, the app runs your own git in the folder, with your config and credentials, as
you would in a terminal:

- `git fetch <remote> +refs/heads/<branch>:refs/remotes/<remote>/<branch>`, the branch from the
  clone's Bitbucket remote;
- `git switch <branch>` when the folder has the branch, or `git switch --track -c <branch>
  <remote>/<branch>` when it does not; changes you did not commit come along, as `git switch` does;
- `git merge --ff-only` to Bitbucket's copy when the branch is only behind it.

Nothing is discarded, merged with your own commits, rebased or pushed. When the branch here and on
Bitbucket went apart, it is left as it is and the chat's message says by how many commits, and asks
the agent to tell you before it changes anything. A switch git refuses (a change of yours that the
switch would overwrite, say) keeps the dialog open with git's words, and no chat is started; untick
the box to start the chat without moving the folder, and the message then asks the agent to check
the branch first.

A pull request from a fork has its branch in another repository; the app refuses to switch a clone
of this one to it and says so.

## What the chat is told

The first message is written in the app's language and names the pull request (project and
repository, number, title, branches), the branch the folder is on, and the link. It asks the agent
to read the code each comment points at, decide whether the comment is right, change the code when
it is and say why not when it is not, follow the latest decision in the replies, commit, push and
write on Bitbucket nothing unless you ask, and say at the end what it did for each comment.

Then each chosen comment, numbered: its file and line (or "On the pull request"), its author, for a
draft that it is from the app's review and its severity, its text as a quote, and the chosen replies
under it. A reply chosen without its comment is an item of its own, said to be a reply. Your note
comes last.

The message is an ordinary first message: it goes to whichever agent runs a new chat in that
folder, and you can follow, steer or stop the chat like any other.

## Where it is

- Webview: `FixCommentsDialog.tsx`, `commentFix.ts` (what is ticked first, the message),
  `cloneOptions.ts` (the clones among the project folders, shared with the review's folder picker),
  `commentExport.ts` (the entries, now with `resolved` and `thread`), the **Fix in a chat** buttons in
  `PullRequestView.tsx` (beside the tabs, `data-fix-open`), `ReviewDraftsTab.tsx` (the bar at the
  foot, `data-fix-drafts`) and `MergeReadiness.tsx` (the Agent review detail, `data-fix-review`; the
  Builds detail, `data-fix-builds`); words in `board.json` under `fix` and `gateDetail`.
- Core: `SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH` → `atlassian_work::switch_to_pull_request_branch`
  (the folder must be a clone of the pull request's repository; the branch is read from Bitbucket)
  and `switch_to_branch` (the git above). Nothing is written under `~/.ai-bridge`.
