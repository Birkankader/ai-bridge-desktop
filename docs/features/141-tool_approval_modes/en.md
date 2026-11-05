# How often the built-in agent asks, per tool

The built-in agent shows an approval card before a tool changes something or reaches out. Until now every card offered the same answers: allow once, allow for this chat, deny. **Settings › Permissions › Tool approvals** lets you choose, for each kind of tool, how often the card asks. A card can also keep one exact MCP tool, site or search setup for every chat.

Nothing changes until you choose something: a kind of tool left at **Ask, and offer "for this chat"** behaves exactly as before.

## The six kinds of tool

| Kind | Tools | Modes you can pick |
|---|---|---|
| File edits | `edit_file`, `write_file`, `apply_patch`, `apply_task_result` | Ask every time, default, once per chat |
| Commands and background processes | `run_command`, `start_process` | Ask every time, default, once per chat |
| Git changes | `git_add`, `git_commit`, `git_create_branch`, `git_switch` | Ask every time, default, once per chat |
| Reading web pages | `web_fetch`, per site | Ask every time, default, once per chat, once then always |
| Web search | `web_search`, per search setup | Ask every time, default, once per chat, once then always |
| MCP tools and resources | every MCP tool and `read_mcp_resource`, per exact tool or resource | Ask every time, default, once per chat, once then always |

`mcp_sampling` (a server asking the model to answer) stays one request at a time. Questions, plans, secrets and "new chat" offers are not tools and are not touched.

## What each mode does

- **Ask every time.** The card never offers "for this chat", and an approval you gave earlier for that kind of tool in this chat is ignored while the mode is set (it is not deleted: switch back and it applies again). A hint under the card's title says why.
- **Ask, and offer "for this chat"** (the default). The card has Allow once, Allow for this chat and Deny, as before.
- **Ask once per chat.** The card has one allow button, **Allow for this chat**, which remembers the exact approval for the rest of the chat. A command is still the exact command: every different command asks once per chat. The command card's "always allow starting with" option stays.
- **Ask once, then always** (web pages, web search and MCP only). The allow button is **Allow from now on**. It saves the exact approval for every chat, and the same tool, site or setup goes without a card from then on.

In the default mode, a card for an MCP tool, an MCP resource, a site or a search setup also offers **Allow ... in every chat**. It saves the same approval once, without changing the mode. Edits, commands and Git changes never offer it: for those, accept-edits mode and command rules are the way to ask less.

## What an approval for every chat covers

It is the same exact identity a chat approval uses, so it stops applying the moment the thing changes:

- an MCP tool: the server, its saved configuration, its current tool list (names, descriptions and schemas) and the tool. Editing the server or a server changing its tools asks again;
- an MCP resource: the server, configuration, tool list and the exact address;
- a site: the host name;
- a search: the providers in order, the page reader, the ranker, which of them use a key and the SearXNG address.

Saving never starts a server: an MCP server still needs its own enabled launch grant. Saved approvals are listed under the modes as **Allowed in every chat**, with their kind and the date; **Delete** takes one away at once (the card comes back). A deleted or edited server's old entry can never match again; delete it to tidy the list. Up to 256 are kept; at the limit the card says so instead of dropping one.

## What always wins

- A command rule, a console run's `--allowed-tools` and the computer-use hand-over still work in every mode, and full-access mode still skips cards. Tool approvals are separate choices; Settings says so under the title.
- **The app's own computer-use server is never saved for every chat, in any mode.** Screenshots, clicks and typing are the highest-impact tools the app has, so its card offers no "in every chat" answer, the once-then-always mode saves nothing for it, and a saved entry for it would not be used. It keeps the per-call card, "for this chat" and the hand-over setting.
- A hook that answers "ask", a change under `.git` and a hard-linked file always show the card, in every mode.
- **A delegated child never uses a saved approval and its card never offers to save one.** Its own card stays the guarantee. In once-then-always mode a child remembers an approval for that task only, like "Allow for this task".
- A file in `~/.ai-bridge` that cannot be read means every kind is at the default, no saved approval applies, one notice per run says so, and the file is never rewritten until you change something yourself.

## Forget what a chat remembers

In a built-in chat, the permission-mode picker has a footer, **Allowed in this chat: N** (hover for what: file edits, commands, Git changes, sites, search setups, MCP tools and command rules made "for this chat"). **Forget** clears all of it; the next call asks again. The chat's history is not touched. Nothing shows while nothing is remembered. These are kept in memory, so they also end with the app or when the chat is deleted.

## Where it is stored

Both choices live in `~/.ai-bridge/native-permission-rules.json`, the file that already holds command rules, as `tools` (a kind to `ask`, `chat` or `always`; the default has no entry) and `grants` (id, kind, exact key, label and date). It is global only and is never read from a project, so a repository cannot change how often you are asked. `aib run` reads the same file.

A release older than this one reads a file that has `tools` or `grants` as unusable and turns its command rules off with a notice. That is the safe direction (nothing is widened), and it is the same thing that happened when deny rules were added.

## Left out on purpose

- An "always, without asking even once" mode for edits, commands or Git changes. A saved exact command would be a second, weaker rule system next to command rules.
- A mode per MCP tool in Settings. The kind's mode plus the card's "in every chat" covers it, and listing every tool would need discovery in Settings.
- Keeping chat approvals across a restart.
- Signing saved approvals with the grant key (command rules in the same file are not signed either).
- Removing an entry when its MCP server is deleted. It can never match again; delete the row.
