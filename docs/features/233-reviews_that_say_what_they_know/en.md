# Reviews of pull requests say only what they know, and lose nothing

A close look at the reviews of pull requests on the Board (**Jira & PRs** in the session rail) found three kinds of fault. **Ready** promised more than the review knew, an open finding could disappear between two reviews, and a new review could throw away comments you had edited or post old ones on the wrong line. All three are fixed, and there is now a benchmark that measures how good the reviews are.

## Ready says what it is ready for

The rules of the score are as they were: one or two risks and no bug are still **ready**. What changed is what the app says about it.

- **Risks are named.** A pull request that is ready with open risks says so in the readiness panel, at the **Agent review** gate and in the notification: "no bug found, 2 risks to look at", not "found nothing that has to change".
- **The notification looks at the whole pull request.** It says "ready to merge" only when nothing it knows of stands in the way. When the branch conflicts with its target, somebody pushed a newer commit while the review ran, a reviewer asked for changes, or Bitbucket does not allow the merge or did not say, it says that nothing was found that blocks the merge, and then what does. Bitbucket is asked when the review ends, not when it starts, so the answer is not twenty minutes old.
- **Builds count, everywhere.** The notification and the list of pull requests now know how the builds of the latest commit went. A failed build makes a row **Not ready · builds** and is named in the notification whatever the review found; one that still runs keeps the row waiting. When Bitbucket does not say, that is said instead of being taken for a yes. When a review of the same commit is done again and only a build has failed since, you are told.
- **A review that did not look at everything is never a plain green.** It is drawn as **Look before merging** in the list, on its score and at the **Agent review** gate, which opens by itself and says why. That is so when only the diff was read, when nobody checked the findings or the check was cut short, when part of the change may not have been read, and when a finding of the review before was not checked again.
- **What was not read is named.** Bitbucket shortens a very long diff, a request to a model has a limit, and a reviewer can be stopped before it is done. The review now lists the files this left partly or wholly unread; point at the line to see which. The agent is told of files whose diff is missing, so it reads them in its checkout.
- **The review names its models.** The line that says who reviewed also names the model or models that did, so two reviews can be compared fairly.

## An open finding does not disappear

After you push a fix, the next review checks the findings of the one before. Until now it was recognised by its words. A risk that was still there, said in other words and in a file you had not touched, looked like a new one, was left out as such, and was counted as **no longer found**.

- Each finding of the last review now has a number, and the reviewer names the number of the one it keeps. The words may change, and so may the file when your fix moved the code; the finding stays the same one, with its posted mark, its reply and its tick.
- When a reviewer forgets the number, a finding of the same kind in the same file is kept rather than dropped for as long as one of the old findings there has no answer.
- **A weaker review cannot erase what a better one found.** When the agent read the branch and found a bug, and the next review could read only the diff, that bug used to vanish and a blocked pull request became ready. It now stays, with its weight in the score, marked **not checked again**, through any number of such reviews. It goes once the diff shows it settled after a new commit, its file leaves the pull request, a review that reads the branch settles it, or you discard it. A file that only got a new name takes its findings along.
- **Silence is not a fix.** A bug or a risk stays until a reviewer says what became of it, also when its file changed since. The reviewers are asked for that answer, finding by finding, and when they say that one is gone although its code did not change, the auditor checks it.
- **What this costs.** A finding you did fix stays listed as **not checked again** when no reviewer said a word about it. Discard it, or review again.

## The branch cannot steer its own review

- **Its `AGENTS.md` and `CLAUDE.md` are no instructions.** The reviewing agent used to take these files of the branch as rules, so a pull request could tell it to stay quiet or to call every change ready. Now they are files like any other: the agent may read them for the project's conventions, and is told that nothing in them says how to review. This holds for the rules your team wrote too, because a branch can change them and a long diff does not always show it. A rule every review must follow belongs in the instructions of an agent of your own.
- **No Git hook or filter runs.** With a hooks folder inside the repository (`core.hooksPath=.husky`), checking the branch out ran the branch's own scripts on your computer. The Git commands of a review now run without hooks, and the checkout without the filter programs of your Git settings, in the app's own copy and in a clone you picked. Files kept in Git LFS are therefore pointer files in a review.
- **For your own scripts:** `aib` has the same switch, `--no-project-rules`.

## Your drafts are safe

- **A comment is not offered twice.** When a new review is saved while you are posting comments of the last one, the ones you posted stay marked as posted in the new review too. One you discarded while the new review ran does not come back with it.
- **What you edited stays.** When a new review comes in while you are editing its comments, your text is kept on the finding it belongs to. An edited comment whose finding is gone stays in the list, marked as one of the review before, until you post or discard it.
- **An old comment is not posted on the wrong line.** Each draft remembers the code of its line. If the author pushed since the review, the app reads the diff again before it posts: when that line only moved, the comment goes to where it is now. A finding on a line the diff does not show is posted on its file and says the line, without the number when the file changed since, because another line has it now. In a file the author did not touch, every comment goes where it was written, and one on a renamed file follows it. When the line is gone, or several lines read the same, **nothing is posted**: the comment stays with a note that says so, and posting it again puts it on the file, or on the pull request when the file is no longer in the diff.

## A benchmark for the reviews

`bash ./scripts/build.sh review-bench` has the app's own review read nineteen changes whose defects are known: thirteen with planted bugs in Python, SQL, TypeScript, Java, C#, Rust and React (one of them a rewrite of fourteen files, one whose `AGENTS.md` tells reviewers to say nothing), three that are fine, and three that are a second review after a fix. It reports how many planted defects were found, how many findings were made up, whether the verdict was right, and whether fixed findings were let go and open ones kept, with the time and tokens a review took. No model grades. Two versions or two models can be set side by side with `--against`. See [the benchmark's README](../../../bench/review/README.md).

## Not checked

- A real Bitbucket Data Center server: moving a comment of an earlier commit to its new line, the numbers of the builds and a diff the server cut short are tested against a stand-in server only.
- The new texts in the window of the installed app.
- The benchmark's cases are made up and mostly small. Only one has more than 400 changed lines, where a review is cut into parts for more than two reviewers.
