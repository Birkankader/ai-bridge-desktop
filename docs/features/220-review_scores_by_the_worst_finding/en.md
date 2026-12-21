# Review scores set by the worst finding, and copies an older Git can fetch

Reviews from two weeks of pull requests, saved on two computers, showed two things. First, the scores were far lower than the findings deserved. The app took a fixed amount off for every finding, so a careful review of a large change, which finds more, always reached the bottom: a change with no bug and nine risks, whose summary called it "correct throughout", scored 10 and was **blocked**. Second, on one of the computers the agent never once read a branch. Every review since agent reviews began fell back to the diff alone, with **could not read Username … terminal prompts disabled** or **Logon failed**. Both are fixed.

## The worst finding sets the band

The kind of the worst finding decides where the score lies. The number of findings moves the score only inside that band:

| Worst finding | Starts at | Each further finding takes off | Never below |
|---|---|---|---|
| A **bug** | 60 | 10 a bug, 2 a risk, 1 a small thing | 20 |
| A **risk**, no bug | 79 | 3 a risk, 1 a small thing | 60 |
| Neither | 100 | 2 a small thing | 80 |

**Unused code** still takes nothing off, and the verdicts keep their bounds. A review is **ready** at 80 or more with no bug, **blocked** below 50, and **changes** otherwise. Risks alone therefore never block. One bug asks for a change and does not block; several bugs, or a bug with many other findings, do.

| Findings | Before | Now |
|---|---|---|
| 9 risks | 10, blocked | 60, changes |
| 1 bug, 4 risks, 2 small things | 26, blocked | 50, changes |
| 3 risks, 1 small thing | 68, changes | 72, changes |
| 3 bugs | 10, blocked | 40, blocked |
| 5 bugs, 2 risks | 5, blocked | 20, blocked |

Across the 91 saved reviews, the reviews that would be blocked fell from 24 to 9. Eight of the 9 still blocked have two bugs or more; the ninth has one bug and nine other findings.

The same findings still give the same number. Discarding drafts works the number out again from what is left, and the Git panel's review of your uncommitted changes is scored the same way. Reviews saved before this keep their number until you discard one of their drafts or the pull request is reviewed again.

## Each kind says what it is

The reviewer is now told what a **small thing** is, not only what a bug and a risk are. A small thing changes no result the user gets:

- wording, or a missing or wrong translation;
- names, logging and comments;
- test housekeeping;
- a cost in speed or memory that cannot be tied to something the user notices.

A small thing is never raised to a risk or a bug. A finding the reviewer can only put with "probably", "likely" or "may" is at most a risk. When the agent checks its own findings against the branch, it lowers any finding whose kind is higher than these definitions give it, such as a missing translation called a bug.

## The copy is fetched with an older Git too

The app hands the token to Git in environment variables (`GIT_CONFIG_*`) so that it never appears on a command line or in a file. Git reads those variables only from version 2.31 on. With an older Git, the fetch reached Bitbucket without the token. Bitbucket refused it, and Git then asked the user's credential helper and the terminal, neither of which may answer. Every review fell back to the diff alone. Some waited half an hour for a credential window nobody saw, and fell back with **Command timed out.**

Now:

- The token still goes as the `Authorization` header, as before.
- When Bitbucket refuses the fetch, or Git did not send the header, the app's own credential helper answers Git. It gives the token's user, as Bitbucket names them, and the token as the password, which is how Bitbucket documents tokens for Git over HTTPS. The helper answers only for the server's address and reads both values from the environment, so the token is still never on a command line or in a file.
- No credential helper of yours runs for the review's fetch, and neither does any password window. Nothing opens, nothing waits, and your saved credentials are left alone.
- A refused fetch now says **Bitbucket did not let git in with the token:** followed by Git's own words, on the agent review gate and in `atlassian-reviews.json`.

## Not done

- A review that fell back to the diff alone still tries the agent again after 12 hours, as before. A review at a new commit reads the branch at once.
- When the server does not name the token's user, the helper has no name to give, and the fetch goes with the header alone, as before.
- The password answer has not yet been run against a real Bitbucket server with an older Git. The tests check, with the Git on the build machine, that the helper answers for the server's address and for no other.
- A review of the diff alone still cannot check what it cannot see. In one review, seven findings in data files that a version change replaced on purpose could not be confirmed from the diff; read such findings before acting on them.
