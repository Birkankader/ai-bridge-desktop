# Bypass permissions on the built-in agent

The built-in agent now has the third mode in the composer's mode menu: **Bypass permissions**, next to Ask before edits and Plan. Pick it, and the agent stops asking before it edits, runs a command or calls an MCP tool.

## What it does

- **No approval cards.** Edits, commands, background processes, git actions, web requests and MCP calls run at once. Each one is still written in the chat's record with the reason it ran without a card, and still shows in the transcript.
- **Network for commands.** On Windows, a command normally has no network unless you tick the box on its card. With no card there is no box, so in this mode commands get network. Everything else about the sandbox stays: a command can still only write to the folders the sandbox allows.
- **Delegated tasks follow.** A subagent started from a chat in this mode runs without cards as well.

## What still asks

- A change under a `.git` folder, or to a file with more than one hard link. A slip there reaches beyond the file you can see.
- Anything one of your own [command hooks](../072-hooks/en.md) answers with `ask`. Hooks can only tighten, in this mode too.
- A request from an MCP server to use your model (sampling).

## When it applies

- **Only when you pick it, in that chat.** A built-in chat always starts at Ask before edits. A repository's `permissions.defaultMode` has no effect on it, so opening a project can never turn approvals off. A chat you reopen starts at Ask before edits again.
- **Mid-turn, from the next action.** Changing the mode while the agent works applies to its next action. A card that is already open stays open until you answer it.
- **The bypass switch in Settings holds.** With *Behaviour & permissions › Bypass permissions* disabled, the mode is not offered, on any agent.

Computer use has [its own setting](../078-built_in_agent_computer_use_and_recovery/en.md) for handing the computer over, which stays on from chat to chat. Bypass permissions covers computer use too, for the chat it is on.
