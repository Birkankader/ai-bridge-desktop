# Subtasks

When the built-in agent hands work to subagents (`delegate_task`), the chat has a **Subtasks** panel
beside it: one card per task, and at the top how far the run has come. It replaces the background
tasks panel of a built-in chat. Claude Code, OpenCode and DeepSeek chats keep that panel as it was.

## Showing and hiding it

- The **Subtasks** button in the top bar, beside **⋮**. It is there once the chat has subtasks, and
  while the panel is open. Its badge counts the tasks still at work, and it is coloured while one
  runs or the panel is open.
- **Ctrl+Alt+B** (Cmd+Alt+B on a Mac), which can be rebound in Settings › Keyboard
  shortcuts, and **Subtasks** in the command palette (Ctrl+K) and in the user menu at the foot of the
  session rail. These open it before the first subtask too.
- **Escape** closes it while the focus is inside it and no dialog is open over it.

Each window remembers whether its panel is open and how wide it is (280 to 640 pixels, 360 at
first). A paired device remembers its own. Drag the panel's edge to resize it, or focus the edge and
use the arrow keys (Shift for bigger steps), Home and End; the keys move toward the chat in either
direction of writing. When the window is too narrow to keep 520 pixels for the chat beside it, the
panel lies over the chat instead of pushing it aside. While the side dock is open as well, the dock
makes room for it down to 240 pixels; with less than that left, the panel lies over the dock.

The panel opens by itself once a run, when its first task is accepted, without taking the focus.
Close it in a chat and it no longer opens by itself in that chat until you open it there again; the
app remembers this for the last 200 chats.

## What it shows

At the top, for the run on screen:

- the goal of the chat, when it has one (`/goal`);
- the progress, for example **3 of 5 done**, and under it **Did not complete: 2** when some of the
  tasks that ended failed or were stopped, so a run whose tasks all failed does not read as done;
- how many tasks run and how many wait, for example **Running: 3 · queued: 2**, with the run's
  status and what it used;
- **Stop all**, which stops every task that has not ended, one after another;
- the run's budgets, folded away under **Budgets and usage**.

A **card** per task, in the order the tasks were accepted:

- the subagent it runs as (one of [the agent files](../093-agents_as_files/en.md), or **General subagent**),
  its title and its state: **Queued**, **Running**, **Waiting for you**, **Done**, **Failed** or
  **Stopped**;
- what it is doing now and why, when the subagent said so;
- the time it has taken, its requests, its tokens and the size of its worktree;
- an approval it waits for, answered right on the card with the same card as in the chat;
- **Open**, which goes to the task's own chat, and **Stop**;
- when it ended, **Report**, the subagent's final answer as it wrote it, and **Changed files**, which
  lists the files of its worktree with lines added and removed when you open it (a file that is not
  text says so);
- **Details**, with what the task was asked and its limits.

There is no price estimate: a gateway's tokens have no price the app could know.

A subagent's own chat shows a short note and **Back to the lead agent** instead of the cards, because
its task belongs to the lead agent's run. Earlier runs of the chat stay reachable from the run list at
the top, read back from the journal as they were.

It is the same for subagents that work one after another and for those that work at the same time
(see [Subagents in parallel](../131-parallel_child_agents/en.md)).

## Under the hood

- The panel reads what the background tasks panel read: the live group of the run
  (`NativeTasksContext`) and, for an earlier run, its journal. It sends nothing new except
  `GET_NATIVE_TASK_CHANGES`, and only when you open a task's changed files.
- A task records the agent file it ran as (`agent`) and, for each changed file of its worktree, the
  lines added and removed (`lines`), counted on the saved before and after text within the same
  byte budget an apply reads. Older records have neither and still show.
- Nothing in the panel grants anything: an approval is the same decision as in the chat, and a
  report is shown as the subagent wrote it.
