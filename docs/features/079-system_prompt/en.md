# Edit the built-in agent's system prompt

The built-in agent's instructions are now yours to change, in Settings › Agents & models › AI Bridge ›
**System prompt**.

## Looking things up and delegating without being told (0.30.0)

The default text now asks the agent to act on two things without you saying so:

- **It looks things up instead of saying it does not know.** When an answer depends on something outside
  your project that it does not know or that may have changed, such as a library's latest version, an error
  message, documentation or a standard, it searches the web with `web_search` if you have web search on.
  Otherwise it reads the official documentation, the package registry or the project's repository with
  `web_fetch`, and it says where the answer came from. It still reads your project first when the project
  can answer.
- **It starts subagents by itself.** It hands independent parts of a job to child tasks without being
  asked: broad research across many files or sources goes to a read-only child, and development, tests and
  review that can run apart go to separate children, several at once. When one of your subagents fits a
  part, it gives that part to that subagent. Work with steps that depend on each other, or a message that
  carries a team, still goes through the plan card first.

Every request it makes still follows your approval mode. With approvals on, a web page or a child's edit
still shows its card. In bypass mode the mode line now also says that looking things up and delegating
need no permission. If you kept an edited system prompt, it does not get this text: **Restore default**
brings it in.

## Editing it

The row says whether the agent uses the **Default text** or one you **Changed**. **Edit** opens the box
with the text in use, and **Done** closes it. Change the text and click elsewhere: it is saved, and the
agent uses it from its next model request, including a chat that is already running and its child tasks.
There is no Save button.

**Restore default**, under the box, returns to the text that came with the app and is available while
you have an edit of your own. Saving text identical to the default does the same, so a later release's
improved default still reaches you.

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
