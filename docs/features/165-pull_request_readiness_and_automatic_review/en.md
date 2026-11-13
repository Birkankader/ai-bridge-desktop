# Pull request readiness, automatic review and the Board's new look

The Board now tells you, before you read a line of a pull request, whether it looks ready to merge.
It reviews your open pull requests by itself as it lists them, gives each a score from 0 to 100,
and opens a pull request with a panel that puts Bitbucket's own answer and the agent's opinion side
by side. The issues board, the pull request lists and their dialogs were redrawn with it.

This builds on [Pull request review](../157-pull_request_review/en.md) and on
[Span](../161-span_a_new_look/en.md), whose rules for light and motion it keeps.

## The review that starts by itself

Open **Board › Pull requests**. Every open pull request in the two lists (waiting for your review,
opened by you) that has no review at its current commit is put in a line, and the app reviews
them two at a time.

- **What is read.** The pull request's title, description and diff, by the model, in one request.
  No folder of yours is touched: no fetch, no checkout. (The deeper review, where the built-in
  agent reads the whole branch in a checkout of its own, is still the button on the **Review
  drafts** tab.)
- **What is written.** Nothing on Bitbucket. No comment, no approval, no "needs work". The result
  is a review saved on this computer: a summary, a score, and drafts of comments that you may edit,
  post or discard.
- **How often.** Once per pull request and commit. A pull request that gets a new commit is
  reviewed again the next time the list is loaded; one that did not change is not. At most 20 are
  queued per load.
- **Where it goes.** The diff is sent to the provider your chats use, like the files a chat reads.
  The Privacy text in Settings says so.
- **The switch.** **Review by itself**, in the lane above the lists. Off means a pull request is
  reviewed only when you ask. It is on until you turn it off, and the choice is kept
  (`autoReview` in `~/.ai-bridge/atlassian.json`).

### Who reviews: your `code-reviewer` agent

A review follows the instructions of the agent named `code-reviewer` (the one the app ships, or
your own file of that name in `~/.ai-bridge/agents/`). Edit that agent on **Agents & skills ›
Agents** to change what a review looks for; give it a `model:` line to have reviews run on another
model of your provider. Its mark and name are what the Board shows as the reviewer. With that agent
turned off, the review still runs, with the app's plain review instructions, and the Board names
"the model".

While the agent reads a pull request its mark is circled by a travelling arc of light, the same
"working" signal as the composer's edge, and its row says so. A pull request that waits for its
turn shows a still ring.

## The score

The reviewer answers with a number from 0 to 100: how ready the change is to merge as it stands.

| Score | Meaning the reviewer is asked to use |
|---|---|
| 90 to 100 | Nothing that must change |
| 70 to 89 | Only small things remain |
| 40 to 69 | Something should be fixed first |
| 0 to 39 | A defect would reach users, or the change cannot be judged safe |

Two rules of the app keep the number honest:

- A review that names a **bug** is never scored above 60, whatever number the reviewer wrote.
- A reviewer that wrote no number gets one worked out from its comments: 100, less 30 for a bug,
  10 for a risk and 2 for a small thing.

The verdict follows from the score: **ready** from 80 up with no bug, **blocked** below 50,
**changes suggested** in between. The score is an opinion of a model that read a diff. It is shown
as the agent's, never as Bitbucket's, and it never merges or blocks anything by itself.

A score from an older commit is drawn in grey and counts for nothing until the pull request is
reviewed again.

## The readiness panel

Click a pull request. Its page opens with one panel:

- A **headline**: *Ready to merge*, *Can merge, with things to look at*, *Not ready to merge*,
  *Being reviewed*, or *Readiness is not known yet*, and one sentence with the reason.
- The **score** as a ring, and **who reviewed** and when.
- The **crossing**: four gates in a row, from the branch to its target.

| Gate | Who says it | What it shows |
|---|---|---|
| Conflicts | Bitbucket | Whether the branch conflicts with its target |
| Merge checks | Bitbucket | The repository's merge checks that are not passed yet, in Bitbucket's own words (for example "Requires 2 approvals") |
| Reviewers | Bitbucket | How many approved, and whether anyone asked for changes |
| Agent review | The app | The score and what it means |

A line of light runs along the gates and stops at the first one that is not open, so you see at a
glance how far the pull request gets. The four sources are never added up into one number:
Bitbucket's answer is Bitbucket's and the agent's is the agent's.

*Ready to merge* means Bitbucket allows the merge and the agent found nothing to change. Reviewers
who have not answered do not hold it back: when your repository requires approvals, Bitbucket says
so as a merge check, and that gate turns red.

Bitbucket's part comes from its documented merge check, `GET .../pull-requests/{id}/merge`, asked
when the pull request is opened. A row in the list has no fresh one: it shows the answer Bitbucket
gave when the review ended.

The app does not merge. Merge in Bitbucket (**Open in Bitbucket**).

## Reviews are kept

Reviews live in `~/.ai-bridge/atlassian-reviews.json` and survive a restart: the score, the
summary, the drafts, which drafts you posted. A draft you discard leaves the saved review. The
newest 300 reviews are kept. Deleting the file loses the reviews and nothing else; the pull
requests are reviewed again when they are next listed.

## The lane above the lists

It shows the reviewer, what it is doing now ("code-reviewer is reading. In progress: 1, in line:
3"), how many of the listed pull requests look **ready to merge**, are **to look at** or are **not
ready**, the **Review by itself** switch and a refresh button.

## The new look

- **Pull request rows** are cards with the score ring at the start, a tag that says where the pull
  request stands, the branches as two pills, the author, how long ago it changed, the comment count
  and the reviewers as initials whose ring is green for an approval and amber for "needs work". A
  bar of the row's tone (green, amber, red) runs down its start edge.
- **The pull request page** has a larger title, the readiness panel, tabs as a raised key, verdict
  buttons with icons, a diff where each file is a card with how many lines it adds and removes and
  a name that stays in view while its lines scroll, and review drafts with a bar of their severity.
- **The issues board** has columns that share the window's width, a dot of the status category
  beside each column's name, a place to let go that lights up while a card is dragged over it, and
  cards with a tile for the issue type (bug, story, task, epic, sub-task, told apart by the type's
  name in English and Turkish), an arrow for the priority, the branch and pull request of started
  work, and the assignee as initials.
- **The issue page** shows the status as a chip, people with their initials, and transitions as
  pills.
- **People** are drawn as initials on a tile of their own colour. The app never asks Jira or
  Bitbucket for a picture, which would need your token.

Colour is never the only signal: every tone has an icon and words beside it, and every tile has
the name. Motion is off under "reduce motion" and the travelling arc stops in low-resource mode.

## Not done, and not checked

- **Merging from the app.** The panel says whether a pull request can be merged; the merge itself
  stays in Bitbucket.
- **Build status.** Bitbucket's build results are shown only as far as a merge check reports them.
- **Checked** in a browser against made-up Jira and Bitbucket data (dark, light, a narrow window),
  and by tests of the review store, the score, the gates and the pages. **Not checked**: a real
  Bitbucket or Jira Data Center server, the score a real model gives (GLM-5.3-Flash may ignore the
  number, in which case it is worked out from the comments), the installed app's window,
  right-to-left, Linux and macOS.
