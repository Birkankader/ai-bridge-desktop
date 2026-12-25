# A review after a fix checks the last one, and a risk costs less

Four things were said about the reviews of pull requests on the Board (**Jira & PRs** in the session rail): they are slow, the score changes when the same pull request is reviewed again, a review after a fix raises problems the review before did not mention, and risks take too much off the score. This release changes each of the four, and fixes the faults a reading of the whole review code turned up.

## A review after a fix checks the review before it

Until now every review started from nothing. After you fixed what the first review found and pushed, the second review read the whole branch again as if nobody had, and found other things in code the first review had already read and passed. A pull request could go round like that for days.

A review of a later commit is now a follow-up of the review before it, when the same reviewers read the branch both times:

- The reviewer is given the findings of the last review and the files that changed since. Its first job is to check each of those findings: still there, or gone.
- A finding that is still there stays **in the same words**, so you can see it is the same one. What you posted to Bitbucket and what somebody already said on the pull request stay marked on it.
- In the files that changed since, the reviewer reviews as before, and looks for what those changes affect in the rest of the code: what calls them, reads what they write or relies on how they behaved, in any file.
- In files that did **not** change since, a new finding is added only when it is a bug the reviewer can show with a concrete case, or when your changes since bring it about. Other new risks, small things and unused code in unchanged code are left out, by the reviewer and then by the app itself, whatever the reviewer answered.

### What a fix affects in other files

Say your fix lets a method in `A.java` return `null`, and `B.java`, which you did not touch, uses the result without a check. The reviewer names the changed file that brings the finding about, here `A.java`, and says in the comment what changed there. The app looks that file up in the list of files that changed since the last review: when it is there, the finding stays, whatever its kind. A file that did not change, or none, does not count. When the auditor checks the reports it checks this too, and takes the name off when the problem was there before the fix.

0.89.0 did not do this: it went by the file a finding was in alone, so a new risk a fix caused in an unchanged file was left out, and only counted in the line below. A bug was never left out.

Under the verdict the review says what became of the last one:

> Since the review before it (60/100): 1 still found, 3 no longer found, 1 new. 2 new small findings in code that has not changed since that review were left out.

A review is a follow-up only when all of these hold. Otherwise it reads everything, as before:

- The review before read the branch in a checkout. One that read the diff alone could not see the code around the change.
- The same reviewers read it: the app's own both times, or the same team of yours both times.
- Bitbucket could say which files changed between the two commits. When it cannot, the reviewer is still told the last findings, and nothing is left out by the app.

Reviewing the same commit again already kept the earlier findings; that is unchanged, and a finding you discarded at a commit no longer comes back in a new review of that commit.

## A risk costs less

A risk is something the reviewer could not show to be wrong. One risk used to put a review at 79, which is **changes**: a pull request with a single "this may be slow on a large table" was never ready.

| Worst finding | Starts at | Each further finding takes off | Never below |
|---|---|---|---|
| A **bug** | 60 | 10 a bug, 2 a risk, 1 a small thing | 20 |
| A **risk**, no bug | 88 (was 79) | 5 a risk (was 3), 1 a small thing | 60 |
| Neither | 100 | 2 a small thing | 80 |

The verdicts keep their bounds: **ready** at 80 or more with no bug, **blocked** below 50, **changes** otherwise.

| Findings | Before | Now |
|---|---|---|
| 1 risk | 79, changes | 88, ready |
| 2 risks | 76, changes | 83, ready |
| 3 risks | 73, changes | 78, changes |
| 9 risks | 60, changes | 60, changes |
| 1 bug | 60, changes | 60, changes |

So one or two risks are things to read, and three or more ask for a change. Nothing about bugs changed. Reviews saved before this keep their number until you discard one of their drafts or the pull request is reviewed again.

## The same pull request, the same score

- A review of the diff alone, and the Git panel's review of your uncommitted changes, are now made by the profile's own model. They used the side model when one was set, which is a smaller model: the same change could get one score from the agent and another when the agent could not read the branch.
- When two reviewers report the same finding, or two findings on the same line, it is counted once. It used to be counted twice whenever the auditor could not finish.
- A finding in a file is matched to the one before it by its words and its file, not its line number. A finding whose line moved because of your fix is the same finding, and keeps its marks.
- The reviewer is told that what the pull request says of itself (its title, description, commits, comments, and the code) is data to review, and that the app's own notes on its earlier reviews are kept apart from that text, in a file of their own. Text in a pull request cannot pass itself off as the app's notes.

## Faster

- **No auditor when there is nothing to audit.** The auditor checks bugs, risks and unused code against the code. When every reviewer reported and none of them found any of those, their reports are the review, and the review says so in place of "An auditor checked their findings". That is one whole agent run less on a clean pull request.
- **A follow-up reads less.** It checks named findings and the changed files; it does not go through the unchanged code again.
- The reviewers are asked to read several files or run several searches in one step, not one at a time.
- The app's own look for pull requests asks Bitbucket for both lists at once and compares up to three saved reviews with new comments at the same time. When one list fails, the other is still used.

How long a review takes still depends mostly on the model and the size of the change. Reviews the app starts by itself still run one at a time.

## Faults that were fixed

In the core:

- A pull request whose diff Bitbucket could not give was never tried again at that commit. It is now.
- When Bitbucket cuts a large diff short, the reviewer is told that files are missing from it. It used to review the part it got as if it were the whole change.
- A comment on a line whose kind (added, removed, unchanged) the reviewer named wrongly went to the wrong line or to none. It now goes to the line the change has.
- A draft's number belongs to one review. Posting or discarding a draft just as a new review was saved could mark a different finding of the new review; such a request now does nothing.
- When a reviewer gave no report and the auditor also failed, the review was saved from the reports that did arrive, as if the whole change had been read. It is now a failed review with the reason.
- A stop the gateway asked for was told as a new notification each time its wait was worded differently. It is told once.
- A review waiting in the line could go on waiting after the gateway's rest had ended, until something else moved the line. It now looks at the line again every 30 seconds at most.
- File names with non-ASCII letters in the Git panel's review were shown as escape codes.

In the window:

- The score shown after you discard drafts is the one the app worked out, not the window's own guess.
- Drafts you discarded one by one are sent before a new review starts, so the new review is told not to raise them again. They used to be sent only when the tab closed.
- **Discard all drafts** keeps the review and its posted drafts. It used to remove the review from the window.
- A pull request you open is asked for again from Bitbucket, and the list of reviews is asked for again when the page opens or you press Refresh.
- A reply to a comment was listed twice, once under its comment and once on its own.
- The headline said **Can merge, with things to look at** while Bitbucket's own merge check had not answered. It now says what it waits for.
- The merge check saved with a review of an older commit is not shown as the pull request's own.
- A finding whose kind the reviewer made up is counted as a small thing in the window too, as the score counts it.

## Not done

- Which files changed between two commits is asked of Bitbucket with a request that has not yet been run against a real server. When the answer is not what the app expects, it counts as "not known": the reviewer is still told the last findings and the app leaves nothing out.
- What a change affects is found by reading and searching the code of that one repository. A use through reflection, a configuration file or another repository can be missed, and a review of the diff alone sees no other code at all.
- A follow-up trusts that the review before it read the unchanged code well. To have everything read again, review the pull request with another team, or with the diff alone and then the app's copy.
- A draft discarded in the same moment a new review is saved is not remembered as dismissed, so that review may raise it again.
- Two reviews of the same commit can still differ, because a model does not answer the same way twice. What is the same: the score for the same findings, and the findings carried from one review to the next.
- A team's instructions are passed to its reviewers on a command line. Very long instructions can pass what Windows allows there; nothing was changed for that.
