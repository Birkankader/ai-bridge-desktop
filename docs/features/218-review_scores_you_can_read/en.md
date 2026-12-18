# Review scores you can read, and unused code that does not count

Two things people told us about the app's reviews of pull requests:

- The author of a pull request saw **85** and a colleague saw **55** for the same pull request, and nobody could say why.
- Code that nothing uses (a function, an import, a variable left behind) was raised as a **risk** or even a **bug**, and a few of them pulled the score down a long way. What a review is for is finding bugs; unused code is worth knowing about, but it is not one.

## Why two people see two scores

Every person's app makes its own review of a pull request, on their own computer. Nothing of it goes to Bitbucket and nothing is shared, so two people see two reviews, and they differ when:

- one of them read the **diff alone** (picked by hand, or because the agent could not read the branch and the app fell back to the diff), while the other read the whole branch in a checkout;
- they reviewed **different commits** of the branch;
- they used **different models** or different reviewers (a team of your own, for example).

A review of the diff alone was the usual cause of a much lower number: it cannot see the rest of the code, so it doubted what it could not check, and the reviewer was told to score below 40 when "the change cannot be judged safe".

Now:

- **The agent gate says whose score it is.** Its detail ends with one sentence: the score is the review made on this computer, of commit `abc1234`, shared with nobody, and someone who reviewed another commit, the diff alone or with another model may see a different one.
- **A review of the diff alone looks like one.** Its ring is drawn dashed and a little lighter wherever a score is shown (the pull request lists, the readiness panel, the pull request's header, the review tab); the header's caption under the ring says **from the diff alone**, and hovering a row's ring says the rest of the code was not read.
- **One click reads the branch instead.** The agent gate of a diff-only review says so in one line, with **Review reading the branch**, which reviews the pull request again in the app's own copy of the repository (or in your own clone, when you picked one).
- **The diff reviewer no longer marks down what it cannot see.** It is told that code it cannot read is never a reason for a lower score.

## The score follows the findings

The reviewer still writes the number, but it can no longer contradict what it found:

| What the review found | Score |
|---|---|
| A **bug** | never above 60 (as before) |
| No bug and no **risk** | never below 80, however many small things, so the verdict is **ready** |
| Unused code | takes nothing off |

The reviewer is asked to use these bands:

| Score | Meaning |
|---|---|
| 90 to 100 | Nothing that must change |
| 80 to 89 | Only small things remain |
| 40 to 79 | A risk should be fixed first |
| 0 to 39 | A bug would reach users |

A reviewer that wrote no number still gets one worked out from its comments: 100, less 30 for a bug, 10 for a risk and 2 for a small thing; unused code takes nothing off.

## Unused code is its own kind

A review has a fourth kind of finding beside **bug**, **risk** and **small thing**: **unused code**. It names code that nothing uses, which the change adds or leaves behind, and says it can be removed.

- The agent's reviewers search the checkout for its users before they call something unused, and the auditor drops the finding when anything uses it. A review of the diff alone says it only when the diff itself shows that nothing uses it.
- It is never counted as a bug or a risk and does not lower the score.
- On the review tab it has its own filter and a quiet, hollow mark; hovering the mark says it can be removed and does not lower the score. The agent gate counts it apart (**Unused code: 2**), only when there is some.
- It can be posted like any draft, and **Fix in a chat** takes it along like any other finding.
- When a team's reviews are merged without the auditor, unused code comes after the small things and is the first left out when there are too many.
- The Git panel's review of your uncommitted changes uses the same kinds and the same rules.

Reviews saved before this have no unused code in them and keep the score they were given.

## Not done

- The model of a review is not saved with it, so the sentence on the agent gate cannot yet name it.
- A review of the branch can still give a different number from a colleague's review of the branch: two reviews by a model are two readings. The findings they list are what to compare.
