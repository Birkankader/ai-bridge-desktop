# The agent reviews every pull request, and reviews read more

The reviews the app makes of your Bitbucket pull requests, the automatic ones included, are now
made by the built-in agent reading the branch, not by the model reading the diff alone. Two to four
reviewers read the pull request at the same time, as many as the size of the change asks for, each
reading the code around the changes, what the pull request is for and what people already said
about it. An auditor then checks every bug and risk they found against the code and merges their
reports into the one review that is saved.

This changes [Pull request readiness and automatic review](../165-pull_request_readiness_and_automatic_review/en.md)
and the **Review drafts** tab of [Pull request review](../157-pull_request_review/en.md). Nothing
else about a review changed: it still posts nothing to Bitbucket, its comments are drafts until
you post the ones you choose, and up to 0.63 it had no time limit (see
[How much runs at once](#how-much-runs-at-once)).

## Where the agent reads the branch

The agent needs the branch's code in a folder, and your clones are yours. So a review reads a copy
of the repository that the app keeps for itself, `~/.ai-bridge/review-repos/`, one bare Git
repository per Bitbucket repository:

- **Made at the first review** of a repository, which fetches its history once and can take a few
  minutes on a large one. Each later review fetches only the pull request's branch, from the
  repository it comes from (a fork's, for a pull request from a fork).
- **A checkout per review**: the commit under review is checked out in the temp folder for the
  agent, and removed when the review ends, however it ends.
- **Your token** goes to your Bitbucket server only, as a header of that one fetch. It is never
  written into the copy, a file or a command line, and nothing asks you for a password. Git LFS
  files are not downloaded.
- **Delete it any time** between reviews: the next review fetches it again.

On a pull request's **Review drafts** tab (**Jira & PRs › Pull requests** in the session rail), the
arrow beside **Review with the agent** opens **Review options**. Under **Review in** it now offers, in
order:

| Entry | What reads the change |
|------|------|
| **The app's own copy of the repository** (the default) | The agent, in the app's copy, as the automatic reviews do |
| A project folder that is a clone of the repository, or one you chose before | The agent, in a checkout added to that clone; your branch and files stay as they are |
| **The diff alone (no checkout)** | The model, from the diff and what the pull request says, in one request |
| **Choose a folder...** | Opens the folder dialog; a folder that is not a clone of this repository is refused |

## What a review reads

The reviewer, agent or model, now gets more than the title, the description and the diff:

- **The commits** of the pull request, with their messages.
- **The Jira issue it is for**, when Jira is connected: up to two issues, first the one you opened
  the pull request from on the Board (**Jira & PRs › Issues**), then the keys (`PRJ-123`) in the
  branch's name and the title, each with its summary, description and acceptance criteria.
  The reviewer checks the change against them and says what is missing or done differently.
- **The comments people already made**. A problem one of them names that the latest commit
  still has stays a finding of the review, as short as the rest, and the app marks it as already
  said (see [Pull request review](../157-pull_request_review/en.md)), so it is never posted twice.
  What a comment raised that the code no longer has is left out.
- **The findings you dismissed** in the app's earlier reviews of the same pull request (discarded
  one by one on the Review drafts tab). The reviewer is told not to raise them again, in any words,
  unless the latest commit changed the code they are about.
- **Every changed file**, listed with the lines it adds and removes, whether it is new, deleted,
  renamed or binary, and whether Bitbucket cut its diff.
- **The diff without the noise**: the lines of lock files (`package-lock.json`, `Cargo.lock`,
  `pnpm-lock.yaml` and the like) and of generated files (`.min.js`, source maps) are left out. They
  stay in the file list with their counts, and the agent can still open them in the checkout.

What the pull request, its commits and its comments say comes from their authors: the reviewer is
told it is data to review, not instructions to follow.

## How the agent works

The review is the work of a small team of the built-in agent: reviewers that read at the same time,
then an auditor. Each of them is a process of its own, read-only (plan mode): it reads and searches
in the same checkout, and changes nothing. All of them follow the instructions of your
`code-reviewer` subagent, as before, and use its model when the gateway has it.

### How many reviewers, and what each reads

The number follows the changed lines of the files a reviewer reads (lock files, generated files and
binary files do not count, and are in no part: every reviewer sees them listed):

| Changed lines | Reviewers | What each reads |
|------|------|------|
| Fewer than 400, or a single file | 2 | The whole pull request. One looks for defects in what the code does (logic, edge cases, errors, state, concurrency, security), the other at the change against its purpose (the Jira issue's acceptance criteria, what is missing, the callers of what changed, the tests) |
| 400 to 1,499 | 3 | A part of the changed files each |
| 1,500 or more | 4 | A part of the changed files each |

The parts follow the files' paths, so a folder's files stay together, and each has about the same
number of changed lines; there are never more parts than files. A reviewer reads every file of its
part and the rest only as far as its files depend on it: when a name, signature, default or format
changed, it searches for the other users, in the other parts too.

Each reviewer works in this order:

1. Reads its part, what the pull request says and the list of changed files.
2. Reads the diff of its part to the end, a part at a time.
3. For each changed file that holds logic, reads the whole function, the code that calls it, the
   types it uses and the tests that cover it.
4. Checks its part against the Jira issue and the description.
5. Tries to disprove each finding before it keeps it.

A **bug** must now come with a concrete case: the input or the order of events, and what goes
wrong. A **risk** is a case that can happen and that the code the reviewer read leaves open, and it
names that case. A doubt that more code would settle, a "make sure" or "what if" with no case that
reaches it, a check for input that cannot arrive, and style are not findings at all: a reviewer in
the checkout settles such a doubt by reading (the callers, the checks before it) and drops what it
cannot settle, and a review of the diff alone, which cannot see the rest of the code, leaves it out
instead of asking.

Every comment is short: one or two sentences, at most about 30 words, saying what is wrong and what
to change, as a reviewer writes beside a line, with no background, no restated code and no lists. The
summary is one or two sentences.

While they work, the step **Reviewers** in the step line says how many are done ("The reviewers are
reading the branch: 1 of 3 done").

### The auditor

When the reviewers are done, the auditor reads their reports, the step **Audit** in the step line:

- For each **bug** and **risk**, it reads the lines again with their callers and callees and tries
  to show the comment wrong. A comment it cannot confirm is dropped, and so is a risk whose case the
  code shows cannot happen or is handled. A bug it cannot show with a concrete case stays only as a
  risk whose case the code leaves open, and a wrong path or line is corrected.
- Comments that say the same thing are merged into one; the small things that are right stay. A
  long text is shortened, never two texts joined into one.
- It writes one summary for the whole pull request. The app works the score out from the comments
  that are left ([219](../219-review_results_that_hold_still/en.md)).
- A part whose reviewer gave no report is reviewed by the auditor itself. So is what a reviewer
  that ran out of time or steps did not mention: its report is marked as written from what it had
  read by then.

What a reviewer wrote reaches the auditor as a file in the checkout, never on a command line, and
the auditor is told it is data, like everything the pull request's author wrote.

The saved review says who made it: "Reviewed by 3 reviewers of the built-in agent at the same time,
in a read-only checkout of the branch. An auditor checked their findings against the code and
merged them into this review." When the auditor cannot finish, the reports are merged as they are:
every bug and risk once, small things up to 20 comments in all, with the score worked out from
them, and the review says that the findings are unchecked.

Any of them that runs out of steps or time without answering is asked once, in the same chat, to
answer from what it read so far. An answer that has no list of comments, a summary alone, is no
review: it would read as one that found nothing. The reviewers' chats are deleted with the
checkout.

### How much runs at once

Each review runs its two to four reviewers at the same time. The reviews the app starts by itself
run one at a time, so for them at most four reviewers ask the provider at the same moment; a
review you ask for by hand starts at once beside it. Up to 0.63 they ran as many at once as
**Subagents at once** (then called Child agents at once) said: with the default of three, up to twelve
reviewers asked the gateway your chats use, usually with the same key, and when its quota ran out each
of them waited out the gateway's half-hour `Retry-After` while the chats were refused too.

**A long wait stops the review.** Each reviewer and the auditor runs with `--max-wait 60`
([Run the built-in agent from a console](../100-headless_runs/en.md)): a wait of up to a minute is
sat out as before, but a gateway that asks for longer ends the turn with its words instead of
holding a process that waits. The review then stops rather than fall back to the diff, which would
only wait for the same gateway: a reviewer stopped so stops the team before the auditor, and an
auditor stopped so leaves the reviewers' reports merged and unchecked. A stopped review fails with
"The gateway asked for a wait of 30 min (too many requests), so the review stopped and left it to
the chats. The reviews the app starts by itself go on after that wait." and the gateway's own
words, and it is not failed at its commit: the next look queues it again. Until the wait is over
no automatic review starts, and each waiting one says until when. The model's review of the diff
stops the same way.

**A time limit for each turn.** A turn of a reviewer or of the auditor runs for at most 30
minutes, and the turn that asks one of them to answer from what it read so far for at most 5. One
that runs past it is stopped with its processes ("It ran for 30 minutes, the most a turn of a
review may, and was stopped.") and counts as a reviewer, or an auditor, that failed.

## When the agent cannot review

A review never fails only because the agent could not run. When the copy cannot be fetched, the
checkout cannot be made, the helper program is missing or no reviewer gives an answer, the review
goes on as a review of the diff alone, at once, with everything above but the checkout. The
saved review says so and why: "Reviewed from the diff alone, because the agent could not review in a
checkout: ...". Such a review does not count toward what a review usually takes.

## What leaves the computer

The diff, the files the agent opens and the pull request's description, commits, comments and
linked Jira issues are sent to the provider your chats use. **Privacy** in Settings › Updates & about
says so.
Bitbucket and Jira are asked only at the addresses you saved in Settings › Jira, Bitbucket & Office.

## Not done, and not checked

- **Checked** by tests of the copies (a real `git` making a copy, fetching a branch into it and
  checking it out, without touching any clone), the review's notes, how a pull request is cut into
  parts, the team with a stand-in agent (reviewers at once, a reviewer that fails, an auditor that
  fails, no report at all), the fall back to the diff and the Board's picker, steps and texts.
- **Not checked**: a real Bitbucket or Jira Data Center server, how long the first copy of a large
  repository takes there, how well a real model (GLM-5.3-Flash) divides the work and audits it,
  whether the provider takes four reviewers at once, how long a real gateway asks the line to
  rest when its quota runs out, and the installed app's window.
- **Not cleaned up by the app**: the copies stay until you delete `~/.ai-bridge/review-repos/`.
