# MCP Code Mode

Settings › Tools & MCP servers › Code Mode, off by default. A large MCP server's schemas otherwise sit in every request of a built-in chat. In Code Mode the model has three tools instead, whatever the servers offer:

- **`mcp_search`** finds tools by words, or lists them with an empty query, from the catalogue this turn discovered. No server is called and no approval is asked. A tool's description and schema come back marked as untrusted server content.
- **`mcp_run`** calls one tool by its exact name, `server name/tool name`.
- **`mcp_script`** runs a small program that calls several tools, for calls that depend on each other or output worth filtering before it reaches the model.

## Every call goes through the same gates

A call from `mcp_run` or from a script is an ordinary MCP call: the schema check, `PreToolUse` and `PostToolUse` hooks, the same exact approval card (tool, server, arguments), the session grant, the launch grant check, the effect lease and the journal records, with the complete response in `mcp_response`. A script's calls are asked for one at a time. A call declined or refused by a hook is thrown in the script, which may catch it, and it never reaches the server. A tool's name in the tool list is refused in Code Mode, so there is one way in.

## The script

The language is [Rhai](https://rhai.rs), an interpreter written in Rust with no way out of its own. A script can call `run_tool`, `search_tools`, `parse_json` and `print`. It has no files, network, processes, modules, clock, sleep or closures.

| Limit | Value |
|------|------|
| Tool calls and searches | 32 |
| Time of its own (waiting for a call or an approval does not count) | 10 s |
| Operations | 20 million |
| Function call depth, expression depth | 16, 32 |
| One string, array, map | 1 MiB, 16,384 items, 16,384 items |
| Source, logs, one call's value | 64 KiB, 64 KiB, 1 MiB |

A call's value holds its text and structured content, not images or other binary content. What comes back is framed as untrusted server content under the usual output limit.

A script that fails does not end the turn. The model gets the error, the logs and the list of calls made with their outcomes, so it does not run them blindly again. A call whose outcome is unknown ends the script, is on record as unknown on the script's tool call, and is treated as any unknown MCP outcome. Stopping the turn ends a script at its next operation.

In the journal each of a script's calls has its own `mcp_script_call` record. The script's tool call has the one `tool_result` the provider expects.

## A chat keeps what it started with

The bytes of the tool list are part of the frozen prefix, so they never depend on the servers, the catalogue or the setting. A chat's first turn takes the choice from the setting and its `toolset_snapshot` keeps it (`codeMode`); turning the setting over applies to new chats only. The connected servers are named in a line after the conversation, outside the cached prefix.

The setting is read from the global settings file only, so a project cannot turn it on. A chat in Code Mode may discover up to 1,024 tools and 8 MiB per server; those limits follow the setting, so a chat that started in Code Mode skips a server over the normal limits, with a notice, after the setting is turned off.

## What stays as it was

- **Plan turns** have no MCP tools and no search or run.
- **Delegated children** keep a tool list, because an agent's allow-list narrows it by exact tool name.
- **Computer use** stays in the tool list: its screenshots reach the model through its results.
- **MCP resources** keep `list_mcp_resources` and `read_mcp_resource`, always offered in Code Mode so the list does not change.
