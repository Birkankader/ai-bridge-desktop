# Pull request readiness, automatic review and the Board's new look

The Board (**Jira & PRs** in the session rail) now tells you, before you read a line of a pull
request, whether it looks ready to merge. The app reviews your open pull requests by itself, with the
Board open or not, gives each a score from 0 to 100, and opens a pull request with a panel that puts
Bitbucket's own answer and the agent's opinion side by side. The issues board, the pull request lists
and their dialogs were redrawn with it.

This builds on [Pull request review](../157-pull_request_review/en.md) and on
[Span](../161-span_a_new_look/en.md), whose rules for light and motion it keeps.

## The review that starts by itself

You do not need to open anything. A little after the app starts, and then every 5 minutes, it
looks at your open pull requests on Bitbucket itself, the two lists of **Jira & PRs › Pull requests**
(waiting for your review, opened by you; the first 50 of each). Turning **Review by itself**
on, or saving the Bitbucket address or token, makes it look at once. Opening the Board also hands
its lists over, as before. Every open pull request in the two lists that has no review at its
current commit is put in a line, and the app reviews
them one at a time, in the order they were queued: the next waits its turn and starts by itself
when the one before it finishes. Up to 0.63 it reviewed as many at once as **Subagents at once** in
Settings (then called Child agents at once; 3 unless you changed it); a review is a team of the agent
on the gateway your chats use, and several at once used up its quota for the chats too. A review you
ask for by hand starts at once, whatever the line.

- **What is read.** The branch, by the built-in agent, in a copy of the repository the app keeps
  for itself, with the pull request's description, commits, comments and Jira issue. No folder of
  yours is touched. When the agent cannot review, the model reads the diff alone instead and the
  review says why. Until [The agent reviews every pull request](../205-agent_reviews_every_pull_request/en.md)
  an automatic review read the title, description and diff alone, by the model, in one request.
- **What is written.** Nothing on Bitbucket. No comment, no approval, no "needs work". The result
  is a review saved on this computer: a summary, a score, and drafts of comments that you may edit,
  post or discard.
- **How often.** Once per pull request and commit. A pull request that gets a new commit is
  reviewed again at the app's next look (or when the Board loads its list); one that did not
  change is not. At most 20 are queued per look.
- **When it is done.** Every review that ends, automatic or asked for, is an OS notification:
  "Pull request reviewed" with the pull request, its title, the score and the verdict, or "Pull
  request review did not finish" with the reason. A failure is told once: the same pull request
  failing the same way again stays quiet until a review of it saves. The texts follow the app's
  language (Turkish unless you chose English).
- **Where it goes.** The diff, the files the agent opens and what the pull request says are sent
  to the provider your chats use, like the files a chat reads. **Privacy** in Settings › Updates &
  about says so.
- **The switch.** **Review by itself**, in the lane above the lists. It is also in the Bitbucket box
  of **Settings › Jira, Bitbucket & Office**, as **Review pull requests by itself**. Off means a pull
  request is reviewed only when you ask, and the app asks nothing of Bitbucket by itself. It is on
  until you turn it off, and the choice is kept (`autoReview` in `~/.ai-bridge/atlassian.json`).

### What a review is doing

A review takes a while, mostly the model's reading, and the Board says where it is the whole time.

- **A step line** on the pull request's row, in the readiness panel and on the Review drafts tab:
  the steps in order (pull request, diff, model, checking, merge check; a review in a checkout also
  fetches the branch, makes the checkout, runs the agent's reviewers and then its auditor), the finished ones ticked, the current one in words
  with a clock: "The model is reading 12 files (+340 −120)", then "The model is writing its
  reply" with how many characters have arrived (its thinking counts too).
- **Whether the model is still sending**: while a review waits for the model, a line says when the
  provider last sent anything ("Last data from the model: 0:02 ago"), a keep-alive without text
  included, or that nothing came yet. After 30 seconds without a word it turns amber, and the
  pull request's row says "silent 5:58". This is said in words and a clock, not by motion: with
  reduced motion (Windows' "Show animations" off, a remote desktop) the step line stands still,
  and a still line alone never tells a stuck review from a slow one.
- **Time limits**: a review of the diff runs as long as the model keeps answering, however long
  it thinks. In a checkout each turn of a reviewer or of the auditor runs for at most 30 minutes
  (up to 0.63 it had no limit either). Up to 0.41.0 the model's review was given up after 10
  minutes ("The provider did not answer in time.") and the agent's after 20, throwing the work
  away. What still ends one is the connection itself: one that sends nothing at all, not even a
  keep-alive, for 15 minutes is dropped, and the review fails with that reason.
- **It waits out a busy provider**: a review no longer fails with "Provider returned HTTP 429". A
  review asks the provider the way a built-in chat does
  ([A built-in chat runs until you stop it](../082-a_turn_runs_until_you_stop_it/en.md)). If the
  provider is busy (429), down, or can't be reached, the review waits and asks again, with no
  limit, for as long as the outage lasts. A reply that is broken or carries no review is asked
  for again a few times. A refusal, such as a wrong key, ends the review at once. While it
  waits, the step line says so in amber, gives the provider's own words in its tooltip, and
  counts down to the next try: "The provider is getting too many requests (429). The review
  waits and asks again by itself. Asks again in 0:08, try 3". The row says "waits 0:08". This
  holds for the model's review, for the review of the diff alone, and for the one the app falls
  back to when the agent can't review in a checkout.
- **Except a long wait**: a provider that asks for more than a minute (a 429 whose `Retry-After`
  is, say, half an hour: its quota is used up for a while) is not waited for. The review stops and
  leaves the gateway to your chats, fails with "The gateway asked for a wait of 30 min (too many
  requests), so the review stopped and left it to the chats." and is queued again at the next
  look. Until the wait is over no automatic review starts, and the lane says until when: "The
  model's gateway asked for a long wait, so it is left to the chats: the next review starts after
  14:35. In line: 2".
- **What to expect**: once three reviews are saved, the line says what a review like this usually
  takes. When one runs much longer, it only keeps the clock.
- **In line**: a pull request that waits says its place ("2nd in line") and that it starts by
  itself.
- **Finished**: "Reviewed 2 minutes ago, in 38 sec". **Failed**: the failure in its own words, and
  that Review again on the Review drafts tab starts it over.
- **The lane** above the lists shows the reviewers at work as a crew: one unit per pull request
  being read, with its number, its step and its clock (a click opens it), then how many wait,
  that the automatic reviews go one at a time, and while the line rests, until when.

The merge check is asked while the model works, not after it, and the pull request and its diff are
asked together. A merge check that fails never stops a review: the agent reads a pull request that
cannot be merged yet just the same, which is the point when it waits for approvals.

### Who reviews: your `code-reviewer` subagent

A review follows the instructions of the subagent named `code-reviewer` (the one the app ships, or
your own file of that name in `~/.ai-bridge/agents/`). Edit it on **Subagents & skills › Subagents**
to change what a review looks for; give it a `model:` line to have reviews run on another model of
your provider. Its mark and name are what the Board shows as the reviewer. With it turned off, the
review still runs, with the app's plain review instructions, and the Board names "the model".

While the agent reads a pull request its mark is circled by a travelling arc of light, the same
"working" signal as the composer's edge, and its row says so. A pull request that waits for its
turn shows a still ring.

## The score

The score is a number from 0 to 100: how ready the change is to merge as it stands. The reviewer
does not write it. It only says what it found and how serious each finding is, and the app works
the number out from that, so the same findings always give the same number
([219](../219-review_results_that_hold_still/en.md)):

- It starts at 100 and takes off 30 for a **bug**, 10 for a **risk** and 2 for a **small thing**.
  **Unused code** takes nothing off ([218](../218-review_scores_you_can_read/en.md)). It never
  goes below 5.
- A review with neither a bug nor a risk is never below 80.
- A review with a risk is at most 79, so it is never "ready".
- A review with a bug is at most 60.

These amounts were changed later. Today's are in
[A review after a fix](../221-review_after_a_fix/en.md#a-risk-costs-less).

The verdict follows from the score: **ready** from 80 up with no bug, **blocked** below 50,
**changes suggested** in between. When you discard drafts, the number, the verdict and the counts
are worked out again from the drafts that are left; a draft you posted still counts. The score is
an opinion of a model that read a diff. It is shown as the agent's, never as Bitbucket's, and it
never merges or blocks anything by itself.

A score from an older commit is drawn in grey and counts for nothing until the pull request is
reviewed again.

## The readiness panel

Click a pull request. Its page opens with one panel:

- A **headline**: *Ready to merge*, *Can merge, with things to look at*, *Not ready to merge*,
  *Being reviewed*, *Waiting for approvals*, or *Readiness is not known yet*, and one sentence with
  the reason. While the agent reads, the headline says so, whatever Bitbucket still waits for.
- The **score** as a ring, and **who reviewed** and when.
- The **crossing**: five gates in a row, from the branch to its target.

| Gate | Who says it | What it shows |
|---|---|---|
| Conflicts | Bitbucket | Whether the branch conflicts with its target |
| Merge checks | Bitbucket | The repository's merge checks that are not passed yet, in Bitbucket's own words (for example "Requires 2 approvals") |
| Builds | The build servers, through Bitbucket | Which builds of the branch's latest commit passed, failed or still run ([182](../182-build_status_in_pull_request_readiness/en.md)) |
| Reviewers | Bitbucket | How many approved, and whether anyone asked for changes |
| Agent review | The app | The score and what it means |

A line of light runs along the gates and stops at the first one that is not open, so you see at a
glance how far the pull request gets. Reviewers who have not answered, and a merge check that only
waits for their approvals, let the light through: that is the normal state of a pull request
waiting for review, not a fault in it.

**Every gate opens.** Click a gate (each has a **Details** mark) and its detail appears under the
row: for **Merge checks** each check that is not passed as its own block, with Bitbucket's short
and long message as they came, and **Open in Bitbucket**; for **Conflicts** what it means and the
same link; for **Reviewers** each reviewer with their verdict; for **Agent review** the score, the
counts by severity, the summary, when and how long, and a button to the Review drafts tab. The
first gate that blocks or cautions is already open when the page appears, so the reason is on
screen without a click.

On the **Review drafts** tab the panel is one line: the headline, the reason, and each gate as a
small mark with its tone and words. The arrow at its end opens the whole panel, and closes it
again. The agent's gate doesn't open by itself there, because the review is right below it
([Pull request review](../157-pull_request_review/en.md)). The sources are never added up into one number:
Bitbucket's answer is Bitbucket's and the agent's is the agent's.

*Ready to merge* means Bitbucket allows the merge and the agent found nothing to change. Reviewers
who have not answered do not hold it back: when your repository requires approvals, Bitbucket says
so as a merge check. When approvals are all the failing checks ask for ("Requires approvals",
"You still need 2 approvals…"), the Merge checks gate waits with a clock instead of a red cross,
the headline reads *Waiting for approvals*, and the check's own words are a click away. Bitbucket
gives a check no id, only words, so the app recognises approvals by those words (in the languages
Bitbucket ships); a check it does not recognise, and approvals together with any other failing
check, still block.

Bitbucket's part comes from its documented merge check, `GET .../pull-requests/{id}/merge`, asked
when the pull request is opened. A row in the list has no fresh one: it shows the answer Bitbucket
gave when the review ended.

The app never merges by itself. You merge with the **Merge** button ([below](#merge-from-the-page))
or in Bitbucket.

## Reviews are kept

Reviews live in `~/.ai-bridge/atlassian-reviews.json` and survive a restart: the score, the
summary, the drafts, which drafts you posted. A draft you discard leaves the saved review. The
newest 300 reviews are kept. Deleting the file loses the reviews and nothing else; the pull
requests are reviewed again when they are next listed.

## The lane above the lists

It is headed **Automatic review** and shows the reviewer's mark, what happens now ("Agents at work: 1.
In line: 3."), how many of the listed pull requests look **ready to merge**, are **to look at** or are
**not ready**, the **Review by itself** switch and a refresh button.

## Merge from the page

An open pull request has a **Merge** button at the top of its page, after **Approve** and **Needs
work**. It asks once (which branch goes into which, and that the app cannot undo it), then merges on
Bitbucket with the repository's default merge strategy, as the version the page shows
(`MERGE_BITBUCKET_PULL_REQUEST`). Bitbucket's own merge checks decide: the button is off while
Bitbucket says the branch conflicts or a check vetoes the merge (its words are the button's
tooltip), and a pull request that changed since the page loaded, or a check that fails at that
moment, comes back as Bitbucket's error under the tabs. After the merge the page and the lists
load again, so the state chip says *merged*. Merging from a paired device works the same way.

## The new look

- **Pull request rows** are cards with the score ring at the start, a tag that says where the pull
  request stands, the branches as two pills, the author, how long ago it changed, the comment count
  and the reviewers as initials whose ring is green for an approval and amber for "needs work". A
  bar of the row's tone (green, amber, red) runs down its start edge.
- **The pull request page** has a larger title, the reviewers as one stack of avatars, your
  verdict as two joined buttons at the top (the pressed one is yours), the readiness panel, tabs
  as a raised key, and a diff where each file is a card. A file card shows how many lines it adds
  and removes and keeps its name in view while its lines scroll. Lines have a gutter of line
  numbers, and an added or removed line has a bar and a sign at its start. The review's findings
  are grouped by file, with a bar of their kind, and a bar at the foot holds the choice and both
  ways out.
- **The issues board** is one well with a lane per column: lane headers that stay in view with a
  ring that says the status category (empty, half, full), an empty lane drawn as a slot, the same
  slot lit where a dragged card would land, and skeletons in the shape of cards while the issues
  load. A card has a tile for the issue type (bug, story, task, epic, sub-task, told apart by the
  type's name in English and Turkish), the key, the summary, an arrow for the priority, the
  assignee as initials, and a strip along its foot with the branch and pull request of started
  work.
- **The frame**: the tabs are one control with a key that slides to the chosen one, and the JQL
  field is the board's question with the count of results inside it.
- **Dialogs** (an issue, start a chat, open a pull request) share a head, a scrolling body and a
  foot with the main action at its end.
- **The issue page** shows the status as a chip, people with their initials, and transitions as
  pills.
- **People** are drawn as initials on a tile of their own colour. The app never asks Jira or
  Bitbucket for a picture, which would need your token.

Colour is never the only signal: every tone has an icon and words beside it, and every tile has
the name. Motion is off under "reduce motion" and the travelling arc stops in low-resource mode.

## Not done, and not checked

- **Merging by itself.** The panel says whether a pull request can be merged; pressing **Merge** stays
  with you.
- **Build status** was not shown at first. The **Builds** gate came later
  ([182](../182-build_status_in_pull_request_readiness/en.md)).
- **Not measured**: how long a review takes on a real gateway, and how long such a gateway asks
  the line to rest when its quota runs out.
- **Checked** in a browser against made-up Jira and Bitbucket data (dark, light, a narrow window),
  and by tests of the review store, the score, the gates and the pages. **Not checked**: a real
  Bitbucket or Jira Data Center server, the score a real model gives (GLM-5.3-Flash may ignore the
  number, in which case it is worked out from the comments), the installed app's window,
  right-to-left, Linux and macOS.
