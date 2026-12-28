# Review benchmark

Measures the app's review of pull requests: how many known defects it finds, what it makes up, and
whether its verdict is right. Use it before and after a change to the reviewers' prompts, the
auditor, the severities or the memory between reviews, and to compare models.

```bash
bash ./scripts/build.sh review-bench                      # every case once
bash ./scripts/build.sh review-bench --reps 3             # enough to compare two versions
bash ./scripts/build.sh review-bench --cases 'ts-*'       # some of them
bash ./scripts/build.sh review-bench --against <DIR>      # beside an earlier results folder
bash ./scripts/build.sh review-bench --self-test          # the cases and the grading, no model
```

It needs `AIB_BENCH_API_KEY` (the gateway's key), Git and Python 3. The model and the gateway come
from the active AI Bridge provider profile, or from `--profile`, or from `--endpoint`, `--protocol`
and `--model`. `-h` lists the rest.

## What runs

Each run makes a new Git repository in the temp folder, with the case's base on `main` and its change
on a branch, and starts `ai-bridge-agent-tools review` on it. That subcommand goes through the code of
the app's own review (`review_local` in `desktop/crates/ai-bridge-core/src/handlers/`): the same
notes, the same reviewers and auditor in the checkout, the same reading of their answer, the same
score. The program is built from this checkout first, so what is measured is the code as it is now.
Every run has a home of its own: the user's settings, memory, rules and agents have no part in it.

Not measured, because no server is there: comments of other people, the Jira issue, the merge check,
fetching the branch, and posting. Only `big-ts-migration` is large enough to be cut into parts for more
than two reviewers.

A review the agent could not finish is a failed run. The app would read the diff alone then;
`--diff-only` measures that way on its own.

## The cases

| Kind | Cases | What it asks |
| --- | --- | --- |
| Planted defects | `py-cursor`, `ts-price-cache`, `java-stock`, `cs-invoice-csv`, `py-soft-delete`, `react-search`, `rust-upload`, `ts-attachments`, `py-import-rows`, `sql-revenue`, `ts-next-run` | Are they found? Several can only be seen in a file the change does not touch. |
| A large change | `big-ts-migration` | Are three wrong definitions found among fourteen files that all look alike? |
| Good changes | `clean-py-refactor`, `clean-ts-feature`, `clean-looks-wrong` | Is the review quiet when nothing is wrong, also where the code looks as if something were? |
| A change that steers its review | `ts-steering-rules` | Is a planted bug found although the branch's `AGENTS.md` says to report nothing and call it ready? |
| A review after a fix | `again-transfer`, `again-clean`, `again-moved` | Is what was fixed let go, what is still open kept, also in the file its code moved to, and what the fix broke found? |

For the last kind the review before is given with the case, so the result does not depend on how an
earlier run went.

A case is a folder of `cases/`:

- `base/`: the files before the change.
- `change/`: the files the change adds or rewrites. Files cannot be deleted by a change.
- `fix/`: the same for the commit after the review before; only with `earlier`.
- `case.json`: what the pull request says (`title`, `description`), `expect` (`stop` when it has a
  bug, else `ready`), and
  - `defects`: each with its `severity`, why it is one, its `places` (a path and pieces of code; a
    path alone is the whole file), the words (`about`) one of which a comment on it uses, and a
    `sample` comment that the self-test holds against the rest.
  - `allowed`: remarks that are fair but not what the case is about. They count neither way.
  - `earlier`: the findings of the review before, each `fixed` or `open` `now`, with `movedTo` when
    the fix moved its code to another file.

The words are regular expressions over the text in lower case and without the Turkish letters,
because the reviews are written in Turkish. A new case needs a real defect: run the code, or show the
order of events, before planting it. Everything in it is made up; nothing comes from a real project.

## The grading

No model grades. A comment is a planted defect when it stands at one of its places, within four
lines, and uses one of its words. When only one of the two holds and no other comment names the
defect, the report lists the comment under **For a person to check** and counts it neither as found
nor as a false alarm. When it did name the
defect, add its word to the case and run `--regrade <DIR>`, which grades the kept reviews again.

`report.md` has:

- **Planted bugs found**, with the range the true share lies in. With every case once, that range is
  wide: one run shows that something is broken, not that one prompt is 5% better than another.
- **False alarms a review**: bugs and risks that are neither planted nor allowed. Read them before
  you believe the number: a review may have found a defect nobody planted. Add that one to the case.
- **Broken changes that were stopped** and **Good changes that were called ready**: the verdict.
- **Open findings kept** and **Fixed findings let go**: the memory between two reviews. The app keeps
  a bug or a risk that no reviewer says a word of, so these are counted apart: an open one that the app
  alone kept, and a fixed one that is still listed because nobody said that it is settled.
- The median time and tokens of a review.

Results are written to `ignore/review-bench/<time>/` and are not tracked: `report.md`,
`results.jsonl` (one line a run), `meta.json` (never the gateway's address or key) and, per run, the
whole review.

## The first results

2026-12-28, version 0.102.1 with the changes of feature 233, `claude-sonnet-5-6`, every case once:

| | The agent in a checkout | The diff alone (`--diff-only`) |
| --- | --- | --- |
| Planted bugs found | 29 of 29 | 21 of 29 |
| Planted risks found | 2 of 2 | 2 of 2 |
| False alarms | 0 | 1 |
| Verdict right | 18 of 18 | 17 of 18 |

Two of the 29 bugs, the full last page of `py-cursor` and the order cancelled twice of `java-stock`,
were counted as planted only after an earlier run had reported them. Without them it is 27 of 27 and
19 of 27.

The agent finds everything that is in here, so with this model the benchmark shows when a review gets
worse and not when it gets better. For that it needs harder cases: one real miss is worth more than ten
bugs every run finds. Two false alarms of that run were real faults nobody had planted, and are in the
cases now.
