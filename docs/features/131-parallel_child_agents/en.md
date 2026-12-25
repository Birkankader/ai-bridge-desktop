# Subagents in parallel

When the built-in agent hands work to subagents (`delegate_task`; this page also calls one a child),
several of them now work at the same time, each in its own copy of the project. While they work they
leave short notes in the [**Subtasks** panel](../130-task_board/en.md), and each one ends with a
report in four parts. When they are done, the lead agent can bring their results together in one
more copy of the project and bring that into the project on one approval card.

## How many work at once

**Subagents at once** (Settings › Agents & models, on the **AI Bridge** tab under **Advanced**): 1 to
8, 3 at first. It counts the children of one run of one chat. The others wait in the queue in the
order they were accepted and start as places free up; the panel shows them as **Queued**.

The setting is global (`nativeChildConcurrency` in `~/.ai-bridge/settings.js`) and never read from a
project, so it is not among the settings of **This project**.

Children no longer count against **Chats working at once** (Settings › Chat & notifications, and in
**Running chats & resources**), which still limits the turns of all chats. A chat whose children run
therefore does not keep another chat from starting, and a limit of one task no longer means one
child at a time.

### Why 3

Each child sends its own requests to the model gateway. A gateway that limits requests answers some
of them with 429 (too many requests). The app then waits as the answer says (a `Retry-After` header,
or "retry after N seconds" in the text), otherwise 1, 2, then 4 seconds with a little randomness, at
most 60 seconds, and sends a request at most four times. More children at once mostly means more of
that waiting on a gateway with a low limit.

3 is a cautious choice. It has **not been measured against a live gateway yet**. If children fail
with 429, lower the setting; if your gateway allows more, raise it.

## What waits for what

Each child that may change files works in its own worktree under `~/.ai-bridge/native-worktrees`,
outside the project. What it does there waits only for what could collide with it:

- **An edit** in its worktree never waits for a sibling. Before this change an edit waited for a
  sibling's long command: 19.9 seconds behind a 20-second command.
- **A command**, a background process or an MCP call waits for the child's own other actions, not
  for a sibling's commands or edits.
- **A Git write**, preparing a new child's worktree and saving a child's result wait for the
  siblings' commands and for each other, because they touch the repository's Git data.
- **The lead agent's own actions** on the project (an edit, a command, bringing a result in with
  `apply_task_result`) wait for every child's command and Git write, and two of them never overlap.
  A child's edits in its worktree do not hold them up.

A read-only child, which works in the chat's own folders, and a task saved by an older release hold
their folders alone, as before.

A worktree needs Git: a child that may change files can start only in a project that is a Git
repository with at least one commit. Otherwise the task fails at once and says so in words, **The
project is not a Git repository** or **The Git repository has no commit to start a worktree from**,
rather than with Git's exit code. Make the project a repository with a first commit, or give the
task `read_only`.

The project may also be a folder inside a larger repository, such as one project of several in a
repository that holds them all. Since 0.86.2 such a child gets a worktree of the whole repository
and works in the same folder of it: only that folder is copied from your disk, with its unsaved
changes, and the rest of the repository is there as its last commit has it, so a build that reads a
neighbouring folder still works. Its file tools reach only that folder, its changes are kept
relative to it and come back into your project folder, and a change a command makes outside it is
not kept. Another project beside it with a `.git` of its own does not stop the task. Before 0.86.2
such a task failed with **Delegation source must be the Git checkout top level**.

## Notes while working

A child has one tool of its own, `report_progress`: what it is doing now and why, one short sentence
each (at most 300 and 600 characters). The latest note replaces the earlier one on the child's card
and shows in the child's chat as **Noted: …**. It changes nothing and grants nothing. The lead agent
has no such tool.

## The report

A child's last answer is a report under four headings, in this order:

1. **What changed**: each file it changed, what it changed and why, or that it changed nothing.
2. **Why this approach**: why this way and not the others it considered.
3. **How it was verified**: every command it ran to check the work and its result, as it came out,
   or that it could not check it.
4. **Risks and open questions**: what could still be wrong, what it did not do and what needs a
   decision.

A heading counts in any style: a Markdown heading, bold, or the name on a line of its own, in any
case, with or without a colon. When a section is missing, the app sends the answer back with the
missing sections named. It does so at most twice, and only while the child has requests left; after
that the answer is taken as it is, so a child that cannot follow the shape still ends. The request
shows in the child's chat as a message from the app.

The lead agent reads the reports as data. Notes and reports are shown as the child wrote them, and
the app grants nothing because of what they say.

## Bringing several results in at once

Each child's changes wait in its own worktree until the lead agent brings them in. For one child that
is `apply_task_result` and one card per task. For several, the lead agent first calls
`merge_task_results` with their task ids (1 to 16):

1. A **merge worktree** is made, a fresh copy of the project the tasks copied, under
   `~/.ai-bridge/native-worktrees`, like a child's. The project itself does not change.
2. The tasks' changes go in one after the other, in the order given. For each file the app compares
   three versions: the file as the task started from it, as the task left it, and as it is in the merge
   worktree now. A change no other task touched goes in as it is. When two tasks changed different
   lines of one text file, both go in (`git merge-file`, the official command). When they changed the
   same lines, the file gets conflict markers, the way Git writes them:

   ```
   <<<<<<< merge worktree
   what is there now
   ||||||| task start
   what both started from
   =======
   what this task wrote
   >>>>>>> task Rename the layer
   ```

   A file one task deleted and another changed, a file two tasks created, and a binary file are not
   merged: the earlier version stays and the file is listed.
3. A task that cannot be merged (it has not finished, saved no changes, or needs your inspection) is
   named with its reason, and the others still go in.
4. The merge worktree becomes one of the lead agent's folders, also in later turns of the chat. It
   resolves what is listed there with its usual file tools, and their cards, and can run the tests
   there.
5. `apply_task_result` with the merge's id brings the whole merge worktree in, as it is then, on **one
   card**, with the tasks it came from and every file's diff. It is refused while a file there still
   carries conflict markers, and like one task's result it is refused when a project file changed
   since the merge began. The files are written through the checkpoint ledger, so the apply can be
   restored like any edit.

The **Subtasks** panel shows the chat's last merge under the tasks, as **Merged results**: **Ready
to bring in**, **Conflicts to resolve** with each file and why, what was not merged, and the merge
worktree's folder. After the card it shows **Brought in** beside the run that did it.

A chat keeps one merge at a time: a new merge replaces an open one, whose worktree stays on disk
until you remove it in Settings › Computer & remote access › **Retained task files**, like any
task's folder. Nothing is merged or brought in by itself; the lead agent decides when, and you
approve every write to the project.

## Commands are not sandboxed

The command sandbox has been off by default since 2026-11-03 (Settings › Permissions ›
**Command sandbox (Windows)**). A child's command starts in its own worktree: that is the child's only folder, and
a command's working folder must be inside it. With the sandbox off, though, nothing stops the command
from writing outside it, into the project, into `.git`, anywhere you can write. Since this change it
can also run while a sibling's command runs.

Before, only the AppContainer on Windows stopped such a write, and a single lock kept two commands
from running at once. A child's commands follow the approval mode of the chat that started it, as it
is at that moment: in **Ask before edits** every command still needs its approval card, which shows
its shell, folder and text; in **Bypass permissions**, the mode a new chat starts in, the child's
commands and edits run without a card too, up to **Subagents at once** of them together. A child
never uses an approval or an allow rule you saved, and your refuse rules apply to it. Since
2026-11-10 the `delegate_task` description and the child's own instructions say this in the same
words; before, they told the model that every action needs approval. Turn the sandbox on to confine
commands to their worktree again.

## Not covered

- The default of 3 has not been measured against the office gateway.
- While a merge is open, nothing stops the lead agent from also editing the project directly. Such an
  edit is not lost: the card refuses a file that changed since the merge began.
- A file only Git ignores, which the lead agent wrote into the merge worktree itself, is not brought
  in unless the merge wrote it too.
