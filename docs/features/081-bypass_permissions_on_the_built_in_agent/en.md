# Bypass permissions on the built-in agent

The built-in agent now has the third mode in the composer's mode menu: **Bypass permissions**, next to Ask before edits and Plan. Pick it, and the agent stops asking before it edits, runs a command or calls an MCP tool.

## What it does

- **No approval cards.** Edits, commands, background processes, git actions, web requests and MCP calls run at once. Each one is still written in the chat's record with the reason it ran without a card, and still shows in the transcript.
- **Network for commands.** On Windows, while the [command sandbox](../124-commands_without_sandbox/en.md) is on, a command normally has no network unless you tick the box on its card. With no card there is no box, so in this mode commands get network, unless you turn off **Network in Bypass permissions (Windows)** in Settings › Permissions. Everything else about the sandbox stays: a command can still only write to the folders the sandbox allows.
- **Subagents follow.** A subagent started from a chat in this mode runs without cards as well.

## What still asks

- A change under a `.git` folder, or to a file with more than one hard link. A slip there reaches beyond the file you can see. This holds for a change over several files (`apply_patch`) too, and for a path that names the folder by its Windows short name, such as `GIT~1`.
- What one of the app's own [checks that run in every mode](../162-skills_agents_hooks_and_a_plugin_come_with_the_app/en.md) catches, such as a command that cannot be undone.
- Anything one of your own [command hooks](../072-hooks/en.md) answers with `ask`. Hooks can only tighten, in this mode too.
- A request from an MCP server to use your model (sampling).

File tools never write into AI Bridge's own data folder (`~/.ai-bridge`), in this mode too, even when a home folder or the data folder itself is open as a project: it holds your grants for hooks, MCP servers and plugins and your permission rules, and a grant the agent could write would be no grant. You change those in Settings. The one place there they edit is the worktree the app made for a delegated task (`native-worktrees/<id>/tree`), when that task works in it. Nor do they read AI Bridge's own credential files there (provider keys and sign-ins, MCP sign-ins, web search keys, the key that signs your grants, paired devices, the Jira and Bitbucket connections, the browser extension's per-tab keys, Claude accounts older releases saved): `read_file` refuses them without a card, and a search, an outline or a Git diff leaves them out.

## When it applies

- **From the first message, until you pick another mode.** Since [New defaults](../127-new_defaults/en.md) a built-in chat starts in Bypass permissions, and a chat you reopen starts there again. A repository's `permissions.defaultMode` has no effect on it, so opening a project can never change its mode. Ask before edits and Plan are in the same menu, for the chat you are in.
- **Mid-turn, from the next action.** Changing the mode while the agent works applies to its next action. A card that is already open stays open until you answer it.
- **Settings has no switch to hide it.** *Disable bypass mode* left Settings. Claude's own `disableBypassPermissionsMode`, if you set it in `~/.claude/settings.json`, still holds for Claude Code chats; the built-in agent does not read it.

Computer use has [its own setting](../078-built_in_agent_computer_use_and_recovery/en.md) for handing the computer over, which stays on from chat to chat. Bypass permissions covers computer use too, for the chat it is on.
