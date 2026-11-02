# Edit the built-in agent's system prompt

The built-in agent's instructions are now yours to change, in Settings › Agents & models ›
**System prompt**.

## Editing it

The box shows the text in use. Change it and click elsewhere: it is saved, and the agent uses it from
its next model request, including a chat that is already running and its child tasks. There is no Save
button.

**Restore default** returns to the text that came with the app and is available while you have an edit
of your own. Saving text identical to the default does the same, so a later release's improved default
still reaches you.

The text is stored in `~/.ai-bridge/native-system-prompt.md` and applies to every project. A project
can never set it, so a repository cannot rewrite the agent's instructions.

## What to keep in mind

- **It changes what the agent is told, not what it may do.** Every edit, command and MCP call still
  shows its approval, and the sandbox still applies, whatever the text says.
- **It replaces the main instructions only.** Your project's `AGENTS.md`/`CLAUDE.md`, your skills, the
  workspace details and the current mode are still added after it.
- **The default describes the agent's tools and how it should use them.** If you delete those parts
  the agent may use its tools worse, and an edited text does not pick up tools that a later release adds.
  Restore default gets you the current text.
- **It is limited to 64 KiB and cannot be empty.** A refused save leaves the previous text in place and
  says why.
- **It applies to the built-in agent only.** Claude Code, OpenCode and DeepSeek chats keep their own
  system prompts.

If the file cannot be read, is empty or is too large, the agent uses the default, Settings says so, and
the file stays untouched until you save.
