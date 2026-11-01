---
name: develop-with-subagents
description: Use when the user asks you to build or change something in their project and the work is more than a small edit. The development, its tests and its validation each run in a separate subagent of the harness you are on, and each one shows as a child chat under this conversation.
---

# Develop with subagents

You coordinate. Three subagents do the work, one after another, each with a fresh context: one develops, one tests, one validates. Separate contexts are the point: a tester who did not write the code tests what was asked for, and a validator who did not see the reasoning judges only the result.

Do the work yourself instead, and say so in one line, when the request is a question, a plan or a change of a few lines.

## The steps

1. **Understand.** Read enough of the project to write precise briefs. If a decision belongs to the user, ask now, before any subagent starts.
2. **Development subagent.** Brief it with the goal, the files or area, the constraints and what done looks like. It changes production code and reports what it changed and why.
3. **Test subagent.** Brief it with the requirement and the list of changes, not with the developer's claims. It writes tests for the new behaviour, failure paths included, runs them and reports the exact output. It does not change production code: a defect is a finding it reports.
4. **Validation subagent.** Brief it with the user's request word for word and how to see the changes. It checks every requirement against the code, runs the project's build, lint and tests, and answers pass or fail per requirement with the evidence. It edits nothing.
5. **When something fails,** start a development subagent with the exact finding, then repeat the test and validation steps. After three rounds, stop and tell the user what is still failing.
6. **When a subagent stops before it finished,** because it ran out of budget or its run broke, read its report and look at what it left, then start the next one to go on from there, with what is already done and what remains. Do not start over and do not stop to ask, unless its report says it needs the user. A subagent the user stopped stays stopped.
7. **Report to the user:** what changed, what the tests cover, the validator's verdict with its evidence, and what could not be checked. Never report a pass the validator did not produce.

Run them in that order and wait for each result: the next brief needs it. Write each brief so it stands alone, because a subagent sees only what you give it. A subagent asks for the same approvals as you do; this skill grants nothing.

## How to start a subagent here

Use the tool of the harness you are running on.

- **AI Bridge built-in harness:** `delegate_task`, with `read_only: false` for all three, because each of them runs commands. Real work needs more than the defaults, so pass `max_requests` and `max_tool_calls` to fit it, and leave `timeout_seconds` out: a child has no time limit unless you set one. Call `wait_for_tasks` for the result. A child that stopped early (`budget_exhausted`, `failed`, `interrupted`) keeps its saved changes: `delegate_task` with `continue_from` set to its task id starts a child with those changes already in its folder. Apply only the last child of such a chain, because its result includes the earlier ones. A child works in its own retained worktree, copied from the project's files as they are when it starts, so call `apply_task_result` on the development child, and on the test child, before you start the next one; the user approves those changes. The validator's changes, if any, are never applied.
- **Claude Code:** the `Agent` tool (`Task` on older versions), one call per step and not in the background. These subagents work in the same folder, so a change is there for the next one, including what one left when it stopped early.
- **OpenCode:** the `task` tool with the `general` agent. It also works in the same folder.
- **Any other harness:** its own subagent or task tool. If it has none, tell the user so, then do the three steps yourself one after another, and say plainly in your report that they did not run separately.
