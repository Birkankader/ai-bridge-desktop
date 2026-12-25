# Which agent a setting is for

## What's new

**Commands & skills and Plugins & hooks now say which agents they reach.** Agents & models and MCP servers
(today in **Tools & MCP servers**) already had the agent switch at their top, but these two pages hold things
that sit above any one agent, and nothing on them said whether a Claude Code or OpenCode chat would use them.
Each box and row now carries a small chip:

| Where | Chip | What it means |
|------|------|------|
| Your commands | **Built-in agent** | A `/` command from your commands folder is offered only in chats on the built-in agent |
| Skills | **Every agent** | A skill is a `/` command in every chat, and Claude Code also gets it as a skill of its own |
| Subagents | **Built-in agent** | Your subagents are offered to the built-in agent when it hands work to a child |
| Teams | **Built-in agent** | A team template leads the built-in agent's plan |
| Plugins | **Built-in agent** | A plugin's skills reach every agent like your own; its commands, subagents, hooks and MCP servers only the built-in agent |
| Hooks | **Built-in agent** | Your hooks run around the built-in agent's work, never Claude Code's |

Point at a chip, or reach it with **Tab**, and its tooltip says the same in a sentence. A screen reader hears
"Applies to:" before the chip's words.

## Good to know

- Nothing changed in what reaches which agent; the pages only say it now.
- Claude Code keeps its own commands, agents and hooks in `~/.claude`, which AI Bridge does not write.
