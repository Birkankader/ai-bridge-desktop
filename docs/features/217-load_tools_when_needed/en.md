# Load tools when needed

Settings › Tools & MCP servers › Advanced › **Load tools when needed**, on by default. A built-in chat used to send the definition of every tool it has in every request: the screen, the child task tools, the canvas, notes, memory, Jira and Bitbucket, and every tool of every MCP server. In a chat with computer use and a few MCP servers that was more than a hundred tools, over 100 KB of each request, sent again at every step whether the turn needed them or not. On a gateway that bills by input tokens, that was most of the cost of a step.

Now a chat's requests carry the tools most turns use, plus one more, `load_tools`. The rest wait behind it in named groups, and the model loads a group when the task needs one of its tools.

## What is always sent

Reading, searching, editing and patching files; the project's symbols and map; commands and background processes; Git; the plan; asking you a question; web search and web pages; skills; offering a new chat; and the plan document.

## What waits, and in which group

| Group | Tools |
|------|------|
| `screen` | Computer use: screenshots, the mouse, the keyboard and windows |
| `tasks` | `delegate_task`, `wait_for_tasks`, `follow_up_task`, `apply_task_result`, `merge_task_results`, `cancel_task`, `propose_task_plan` |
| `canvas` | `canvas_write`, `canvas_edit`, `canvas_read` |
| `notes` | `add_note`, `read_notes` |
| `memory` | `set_memory`, `delete_memory` |
| `jira` | `atlassian_tools`, `atlassian_run` |
| `chats` | `search_chats` |
| `resources` | `list_mcp_resources`, `read_mcp_resource` |
| `secrets` | `request_secret` |
| one per MCP server | That server's tools, named after the server (`serena`, `context-mode`, `context7`, …) |

A group is listed only when the chat has its tools: no `memory` group while memory is off, no `jira` group without a Jira or Bitbucket connection, no `screen` group while computer use is off.

`load_tools`' description lists every group that waits, with a line on what it is for and the names of its tools, so the model knows what it can load without seeing a single schema.

## How a group comes back

- The model calls `load_tools` with the groups it wants. Their tools are offered from its next step on. The chat shows the step as `load_tools` with the groups beside it.
- The model calls a waiting tool by its name, as an instruction or a skill may tell it to. The call runs, and its group is loaded with it.
- A message that brings a team loads `tasks` at once, because a team is for them.

A loaded group stays for the rest of the chat. The next turn starts with the same tools in the same order, so the provider's prompt cache still holds the list. When the chat is summarized, the groups the history before the summary loaded go back to waiting; what the summary kept of the conversation keeps its groups.

## The screen starts only when it is needed

With computer use on, the helper program that takes screenshots and moves the mouse used to start at every turn. Now it starts only when the model loads the `screen` group, and then stays for the chat as before. A turn that never looks at the screen starts no helper and sends neither its 37 tools nor the "Computer use is on" note. Approvals and full control work as before.

## What it saves

Measured on the requests of one chat with computer use, Serena, context-mode and context7 on: of about 107 KB of tool definitions in each request (112 tools), about 26 KB stays: the always-sent tools and `load_tools`. That is roughly 20,000 fewer input tokens in every step that loads nothing. The rest comes only in the turns that load it.

## What stays the same

- A **delegated child** keeps its whole list: its parent and its agent's allow-list chose it.
- **MCP Code Mode** ([120](../120-mcp_code_mode/en.md)) still replaces a server's schemas with its three tools. Code Mode left computer use and the app's own plugin servers in every request; their groups now wait too.
- Every tool goes through the same approvals, hooks and grants. Loading a group runs nothing and grants nothing.
- Each change of the list is written to the chat's journal as a new `toolset_snapshot`, with the groups still waiting under `deferred`.

## Turning it off

Switch off **Load tools when needed** under Settings › Tools & MCP servers (`"deferTools": false` in `~/.ai-bridge/settings.js`). Chats then send every tool in every request again. A project cannot change it.
