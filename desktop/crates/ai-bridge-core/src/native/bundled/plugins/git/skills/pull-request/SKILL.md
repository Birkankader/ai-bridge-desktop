---
name: pull-request
description: Use when the user asks to open or describe a pull request or merge request. Reads every commit of the branch against its base and writes a title and description a reviewer can act on. Pushes or opens it only when told to.
argument-hint: "[base branch]"
---

# Pull request

The description is for a reviewer who has not seen this conversation. It says what changed, why, and how to check it.

## 1. Read the whole branch

- Find the base: the argument, else the branch this one started from, else the repository's default branch.
- `git log <base>..HEAD` and `git diff <base>...HEAD` for everything the pull request will contain. Describe all of it, not only the last commit.
- `git status`: uncommitted work is not in the pull request. Say so, and ask whether it should be.
- Look for a template (`.github/pull_request_template.md`, `docs/`, the host's own) and for how recent pull requests in this repository are titled.

## 2. Write it

**Title.** What the change does, in the repository's style, under about 70 characters. Put the issue key first when the project does that (`ABC-123: ...`).

**Description**, following the template when there is one, else:

- **What and why.** Two to five sentences: the problem, and what this change does about it.
- **Changes.** The few points a reviewer should know, grouped by area. Not a list of files.
- **How to test.** The exact steps or commands, and what the result should be. Say what you ran and what the outcome was.
- **Risk.** Anything that could break, anything that needs a migration, a setting or a deploy order, and what is deliberately not included.
- Links to the issue and to related pull requests.

Write only what the diff supports. Do not claim tests passed unless they ran.

## 3. Hand it over

Show the title and the description to the user first. Push the branch or open the pull request only when the user asked for that in so many words: with the host's own tool (`gh pr create`, `glab mr create`) or, in AI Bridge, the pull request button under Changes › Git or the Jira & PRs page. Never force-push, and never push to the base branch.
