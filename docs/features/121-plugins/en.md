# Plugins

A plugin bundles what the built-in agent already knows how to use: `/commands`, skills, subagents, command hooks and MCP server definitions. It is a folder you can copy, read and share. Nothing in it runs inside the app, and no project can install or turn on a plugin.

Settings › Plugins & hooks › Plugins installs one from a local folder, which copies it to `~/.ai-bridge/plugins/<name>/`, or lists what you put in that folder yourself.

The app also ships plugins of its own (`git`), marked **From AI Bridge**: they are on until you turn them off, hold no hooks and no MCP servers, and cannot be deleted. A plugin of yours with the same name replaces one. See [Skills, subagents, hooks and a plugin come with the app](../162-skills_agents_hooks_and_a_plugin_come_with_the_app/en.md).

## On, off, and what turning it on means

A plugin is off until you enable it. The page says what it holds on one line, such as `2 skills · 6 hooks · 1 MCP server`; a click on that line lists them. Enabling records the SHA-256 of those exact contents in `~/.ai-bridge/native-plugins.json`, signed with a key of this install (in Windows Credential Manager as `ai-bridge/grant-key`, elsewhere in `~/.ai-bridge/grant-key`). A choice this install did not sign, written by hand or left by a release before 2026-11-04, turns nothing on: the plugin is off until you enable it again, and the chat says so once.

- **A changed folder is off again**, wherever the change came from, until you enable it again. A chat says so once. Changing the files back does not turn it on.
- **Its hooks need one more click.** Enabling a plugin offers its commands, skills and subagents. "Allow these hooks" is a separate grant for the same digest, because hooks run as you, outside the sandbox.
- **Its MCP servers start disabled**, listed in Settings › Tools & MCP servers as `<plugin>: <name>`, and go through the same launch grant and approvals as a server you added yourself. Turning the plugin off or a change to its folder removes them and ends any of their processes a chat still kept.
- **A broken plugin is left out**, with the reason on the page. It never breaks a chat or another plugin. A choices file that cannot be read means every plugin is off, with a notice, and the file is not rewritten.
- **Your own item wins a name.** A command, skill or subagent of yours with the same name is the one offered.

## The folder

```
my-plugin/
  plugin.json
  commands/<name>.md
  skills/<name>/SKILL.md
  agents/<name>.md
  hooks.json
  mcp.json
```

Only `plugin.json` is required.

| File | Format |
|------|------|
| `plugin.json` | `name` (required: letters, digits, `-`, `_`), `version`, `description`. The name becomes the folder's name |
| `commands/<name>.md` | A `/command`, as in `~/.ai-bridge/commands/`: Markdown with an optional `description` in the frontmatter, `$ARGUMENTS` replaced. Offered as `/<plugin>-<name>` |
| `skills/<name>/SKILL.md` | A skill, as in `~/.ai-bridge/skills/`: frontmatter `description`, the body the instructions. Offered as `<plugin>-<name>` |
| `agents/<name>.md` | A subagent, as in `~/.ai-bridge/agents/`: frontmatter `description`, optional `tools` and `read_only`, the body the instructions. Offered as `<plugin>-<name>`. An allow-list only narrows what a child has |
| `hooks.json` | The shape of `native-hooks.json`: `{"hooks":{"PreToolUse":[{"matcher":"...","hooks":[{"type":"command","command":"..."}]}]}}`, with the same events and `command` handlers only |
| `mcp.json` | `{"servers":[{"name":"tools","config":{"type":"stdio","command":"...","args":[],"cwd":"...","env":{}}}]}`, where `config` is what a native MCP server holds |

`${PLUGIN_ROOT}` in a hook's command or a server's `config` becomes the installed folder.

A symbolic link refuses the whole plugin. Limits: 32 plugins, 256 files in one, 1 MiB per file, 8 MiB in all.
