# Agents as files

Write a reviewer, a test writer or a migration specialist once, and let the built-in agent start a task as that agent whenever it fits.

## How to add one

Since 0.30.0 the easiest way is the **Agents** tab next to Teams (user menu › **Agents & skills**): **New
agent** opens an editor for every field below, with a colour and an icon, and writes the file for you. See
[Make agents and skills in the app](../152-make_agents_and_skills/en.md).

You can still write the file by hand. Put a Markdown file in `~/.ai-bridge/agents/`. The file name is the
agent's name:

```markdown
---
description: Reviews a diff for real bugs and does not change anything
tools: [read_file, search_files, list_files]
read_only: true
---
Find real bugs. For each one, say which file and line and why it is wrong.
```

- **`description`** (required): what the agent is for. The model reads this to choose it.
- **`tools`** (optional): the only tools the task may use, by name. Leave it out and the task keeps every tool a child chat has. An MCP tool is named as in Claude Code: `mcp__<server>__<tool>` (the server's name in Settings and the tool's own name), or `mcp__<server>` for every tool of that server.
- **`read_only`** (optional, `true` or `false`): the task runs in plan mode.
- **`color`** and **`icon`** (optional): how the agent is drawn. `color` is one of Claude Code's names (`red`,
  `orange`, `yellow`, `green`, `cyan`, `blue`, `purple`, `pink`); `icon` is one of the app's 24 icon names. A
  value the app does not know is ignored and the default is drawn.
- **The rest of the file** is the agent's instructions.

## What changes for you

- **The model sees your agents as named choices** when it starts a task, and the child chat begins with those instructions and that tool set.
- **The Agents tab** lists them with a switch for each (Settings › Commands & skills › Agents now only opens it).
- **A broken file does not break a chat.** That one agent is left out, the Agents tab says why and offers **Fix**, and the chat shows one notice.

## What to keep in mind

- **An agent file adds no authority.** `tools` can only narrow what a child has: a child still cannot delegate, ask you a question or read the web, and each edit and command still asks for approval.
- **Global only.** Files are read from your own data folder and never from a project, so repository text cannot become an agent you trust. The on/off choice is in `~/.ai-bridge/native-agents.json`.
- **A file is read when it is used.** The list goes with each turn, and the file is read again when a task starts, so an edit applies from the next task on and a task already running keeps what it started with.
- **The list counts toward every request of a chat**, so at most about 8 KiB of names and descriptions is offered; an agent past that is named in the notice. Files are limited to 32 KiB.
- **`model`** names the model the agent's tasks run on, on the chat's own provider; without it, or with Claude Code's `inherit`, they run on the chat's model. See [A model per agent](../160-a_model_per_agent/en.md).
- **Other agents' fields** are ignored, and a save from the editor keeps them in the file as they were.
