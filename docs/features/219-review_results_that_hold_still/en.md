# Review results that hold still, and reviews that read the branch again

People who asked the app to review the same pull request twice, at the same commit, got two different scores and sometimes two different verdicts. And on some computers nearly every review said **from the diff alone**: the agent could not read the branch once, and the app never tried again. Both are fixed.

## The score is worked out from the findings

The reviewer no longer writes a number. The app works it out from the findings the review keeps, the same way every time:

| Each finding | Takes off |
|---|---|
| A **bug** | 30 |
| A **risk** | 10 |
| A **small thing** | 2 |
| **Unused code** | nothing |

It starts at 100 and never goes below 5, and three rules hold whatever the sum says:

| What the review found | Score | Verdict |
|---|---|---|
| No bug and no risk | 80 or more, however many small things | **ready** |
| A risk and no bug | 79 at most | **changes**, or **blocked** below 50 |
| A bug | 60 at most | **changes**, or **blocked** below 50 |

So the same findings always give the same number: one risk is 79, three risks are 70, one bug is 60, two bugs are 40 and blocked. A review that finds nothing that must change is ready, and one that asks for a fix is not, which a number written by the model did not always keep to.

Since [220](../220-review_scores_by_the_worst_finding/en.md) the worst finding sets the band and the others move the number only inside it, because taking a fixed amount off for every finding took careful reviews of large changes to the bottom.

The reviewer is told this, and that it should give each finding the kind it has, never a higher one to stress it.

When you discard drafts, the number, the verdict and the counts are worked out again from the drafts that are left, so a finding you threw away no longer lowers the score. A draft you posted still counts. **Clear** throws away only the drafts you did not post.

An answer that has no list of comments, such as a summary alone ("I could not read it all"), is not taken as a review: it would read as one that found nothing and score 100. A list with no comments in it is a review that found nothing.

The Git panel's review of your uncommitted changes is scored the same way. Reviews saved before this keep the number they were given until you discard a draft of theirs; the next review of the pull request is scored the new way.

## A review again is told what the last one found

When a pull request is reviewed again at the same commit (you asked again, or the app reads the branch after a review of the diff alone), its reviewers and the auditor are given the findings of the last review of that commit, with their kind and place. They check each one against the code: one the code confirms is kept with the same kind and the same words, one the code shows wrong is left out, and then they look for what that review missed. The one exception came [in a later release](../233-reviews_that_say_what_they_know/en.md): a bug or a risk that nobody says a word about stays, marked as not checked again.

So a second review no longer says the same things in other words, or the same thing as a risk where the first said a small thing, unless the code says so. Findings you discarded are not among them: the review is still told those are not worth raising again, and a finding in the same words as one you dismissed is never also listed as one to keep. A new commit starts afresh.

- **What you posted stays posted.** A finding the new review keeps in the same words at the same place keeps the mark of the last one: posted (with Bitbucket's comment), or already said by someone on the pull request. It is not offered again as a new draft.
- **A place is said once.** A finding on a file the diff does not have starts its text with its place, so it can be posted on the pull request. The review is given the finding without it, and a finding that comes back with its place said is not given it twice.
- **A review of the diff alone** keeps only a finding the diff itself still shows. One that depends on code it cannot see stays too, marked as not checked again, [since a later release](../233-reviews_that_say_what_they_know/en.md).

## A review of the diff alone is tried again

When the agent was to read the branch and could not (the copy could not be fetched, the checkout failed, every reviewer ran out of time), the app reviewed the diff alone and said why. Until now that review counted as done for its commit, so the app's own reviews never came back to it, and a computer where the agent failed once kept diff-only reviews.

Now the app's own reviews try the branch again 12 hours after such a review, at the same commit. Each try that falls back again waits twice as long before the next: 12 hours, then 24, 48 and at most 4 days. A new commit starts the count again. A review of the diff alone that you picked, and a review by a team of yours, are not done again by themselves.

A review that ends with the same commit, read the same way, with the same score and verdict as the one before it shows no notification: a cause that stays does not tell you the same thing every few hours.

## A reviewer that runs out of time still answers

Each reviewer has 30 minutes to read. One that was still reading at 30 minutes was killed, and what it had found was lost; when every reviewer was lost, the review fell back to the diff alone.

Now the reviewer's turn is stopped at its limit the way Stop stops a chat, its chat is kept, and the reviewer is asked in that same chat to give its review now from what it has read. Only a reviewer that does not stop within two more minutes is ended. Its report reaches the auditor marked as written from what it had read by then, so the auditor checks what it does not mention instead of taking its part for read. The console command has the option for it: `aib -p … --max-time <seconds>` ([Headless runs](../100-headless_runs/en.md)).

## Not done

- Two reviews at two different commits are still two readings, and a colleague's review on their computer is still their own ([Review scores you can read](../218-review_scores_you_can_read/en.md)).
- The waits before a diff-only review is tried again are not a setting. **Review reading the branch** on the agent gate does it at once.
