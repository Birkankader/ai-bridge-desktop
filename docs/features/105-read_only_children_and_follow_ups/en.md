# Read-only subagents and follow-ups

When the built-in agent delegates research, the child no longer needs a copy of your repository. A read-only child runs in your own folders, in plan mode, so it starts at once, works outside Git and sees what you see.

The child has no tools to write, edit, run commands, start processes, delegate or call MCP servers. If the model asks for one anyway, the call is refused and nothing changes.

## Going on with a child

`follow_up_task` sends a finished child another prompt. It continues the same chat, so the child keeps what it already knows, and the left sidebar still shows one row for it. A child that had a worktree gets a new one with its saved changes carried over.

## What to keep in mind

- A read-only child can read files Git ignores, such as `.env`, because it works in your folder. Secret files still ask for approval before they are read.
- A task that ran in place has nothing to apply, so `apply_task_result` and `continue_from` refuse it and point to `follow_up_task`.
- A follow-up is refused if the child's agent file has since been turned off, so a follow-up can never have more authority than you left it.
