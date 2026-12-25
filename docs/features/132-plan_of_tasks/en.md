# A plan of tasks

When the built-in agent wants to split work into several [subtasks](../131-parallel_child_agents/en.md),
it can first propose them as a plan. You see the plan on a card in the chat, change it, and approve or
reject it. When you approve it, the app runs it: each step starts as a task once the steps it waits for
are done, a few at a time, and the lead agent gets every report back when the plan has ended.

The lead agent calls `propose_task_plan`. It can still launch one task at a time with `delegate_task`.

## What a plan holds

- **Goal**: what the plan is for, shown as the card's subtitle.
- **Tasks at once**: how many of the plan's steps work at the same time, from 1 to **Subagents at
  once** (Settings › Agents & models, under **Advanced**), which is also the default.
- **Steps**, 1 to 16, each with:
  - an **id** (letters, digits, `-` and `_`), which other steps use to name it;
  - a **title** and **instructions**, what the task is told to do;
  - a **subagent**: one of your enabled agent files, or the general subagent. A read-only subagent's
    step only reads;
  - **files it keeps to**: globs relative to the project, such as `src/map/**`. None means the whole
    project. The task is told to keep to them; nothing enforces it;
  - the steps it **waits for**;
  - what it **starts from**: the project, or the saved changes of a step it waits for, as
    `continue_from` does for one task. A read-only step saves no changes, so nothing can start from it.
    When the lead agent leaves it out and the step waits for exactly one step that writes, it starts
    from that step's changes, so a tester tests the code its developer wrote (new on 2026-11-26);
    otherwise it starts from the project. The card always shows what was chosen, and a step you add
    or change on the card starts from the project unless you pick a step;
  - **locked**, which only you set (below).

## Checked before you see it

The app checks a plan before the card opens: the subagents exist and are enabled, every step a step
waits for is in the plan, no steps wait for each other in a circle, a step starts only from a step it
waits for, the globs stay inside the project, and the texts and the number of steps are within their
limits. A plan that fails goes back to the lead agent as the error, and no card opens.

Two steps that may change files and may run at the same time, whose files can overlap, are allowed:
the card names them, and their results are merged afterwards. Steps without files overlap with every
step. In plan mode every step only reads.

## The card

The card shows the whole plan and lets you change all of it: the goal, the number at once, each
step's title, instructions, subagent, files, what it waits for and starts from, and the order. You can
add and delete steps. Deleting a step also takes it out of the steps that waited for it.

Every change is checked by the app the same way, a moment after you stop typing; the card shows what
would stop the plan and which steps may change the same files. **Approve and run** sends the plan as
it is on the card. The app checks it once more, and a plan it refuses stays on the card with the
reason.

**Reject**, Escape or a reason typed in the box at the bottom sends the plan back to the lead agent,
with the reason.

The proposal and the plan you approved are kept apart in the chat's journal (`task_plan_proposed`,
`task_plan_approved` with whether you changed it), so what you changed can always be told from what
the agent proposed.

### Locked steps

The lock button on a step means "keep this as it is". A later plan in the same chat must contain that
step again exactly as you approved it, or it goes back to the lead agent as an error. Only you lock
and unlock steps; the lead agent cannot.

## Running a plan

After you approve:

1. Steps start in the plan's order as soon as every step they wait for has completed, at most the
   chosen number at once. The others wait.
2. A step whose step it waits for did not complete (it failed, was cancelled, or did not start) does
   not start, with that reason.
3. A step reads the reports of the steps it waited for, with each one's title and whether its
   changes are in the step's own folder (new on 2026-11-26). Long reports are shortened, their
   start and end kept, so that together they take at most 24 KiB of the task's context.
4. The tasks are ordinary subtasks: they appear in the [**Subtasks** panel](../130-task_board/en.md),
   which opens by itself, ask for their approvals there, and leave their notes and four-part reports.
5. The lead agent waits and sends no requests while the plan runs.
6. When every step has ended or cannot start, the lead agent gets one result: each step with its task
   and status, every report, and what to do next. When more than one step left changes, that is
   `merge_task_results` with those steps' tasks; with one, `apply_task_result`. A step whose changes a
   later step started from is not named again, because the later step's result already holds them.

Nothing reaches the project by itself. You approve every result that is brought in.

## Nobody there to approve

The card never waits on an empty room:

- **A goal with no window open** (`/goal` while you are away): the card is not shown. The lead agent
  is told that nobody can approve a plan and to launch the tasks itself with `delegate_task`, in the
  plan's order. The chat lists the declined card for your return, as it does for a question.
- **The window closes while the card is up** during a goal: after the same grace as a question, the
  card is withdrawn with the same answer.
- **A run from a console** (`ai-bridge-agent-tools run`): every card is declined, this one too, and
  the lead agent is told the same.

Outside a goal the card waits like any approval card, also while the window is closed.

## Not covered

- A step's files are guidance: a task can still change other files. Overlaps are caught when the
  results are merged.
- The card cannot change a step's extra context, which the lead agent writes; it is kept as it was.
- The plan does not continue a task with `follow_up_task`; a later plan or the lead agent does.
