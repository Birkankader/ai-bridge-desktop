# Codex as an agent

AI Bridge can now run OpenAI's Codex as one of its optional agents, beside Claude Code, OpenCode and DeepSeek Harness.
A chat on Codex streams its answer, its commands and its file changes like any other chat, and asks you before it acts.

## What runs

The Codex CLI has no Agent Client Protocol (ACP) command of its own, so AI Bridge starts Codex through `codex-acp`, the
ACP adapter the [Agent Client Protocol project](https://github.com/agentclientprotocol/codex-acp) publishes for it
(npm package `@agentclientprotocol/codex-acp`). The adapter carries a compatible Codex and runs Codex's own app server;
AI Bridge talks to it over stdio through the same ACP bridge that runs OpenCode and DeepSeek Harness. Nothing here uses
an SDK or a protocol of OpenAI's that its own users could not run.

## Setting it up

1. **Install the adapter.** Settings › Agents & models lists Codex when `codex-acp` is found: a location you entered,
   the copy AI Bridge installed, or the `codex-acp` on your PATH. When it is not found, Codex waits under **Set up
   another agent**; **Show setup** › **Install** puts `@agentclientprotocol/codex-acp` into `~/.ai-bridge/harnesses/codex`
   (it needs Node.js). You can also install it yourself with `npm install -g @agentclientprotocol/codex-acp`, or enter
   where your `codex-acp` is in the location field.
2. **Sign in to Codex** in a terminal with `codex login`, or set `CODEX_API_KEY` or `OPENAI_API_KEY`. The adapter uses
   the login Codex keeps in `~/.codex`, so the terminal and AI Bridge share one sign-in. When Codex is not signed in, the
   chat's error says to run `codex login` and send the message again.
3. **Choose Codex** as **Default agent for new chats**. A chat keeps the agent it started on, so chats you already have
   stay where they are.

## Codex asks before it acts

On its own Codex works in your project without asking (its **Auto review** mode). AI Bridge starts it in its
**read-only** mode instead, so Codex asks before it edits a file and before a command needs more than reading, and your
permission mode answers: the approval card in **Ask before edits**, edits allowed in **Edit automatically**,
everything allowed in **Bypass permissions**. This is what AI Bridge already does for OpenCode.

If you set `INITIAL_AGENT_MODE` yourself (for example `agent-full-access`), AI Bridge leaves it as it is and Codex
starts in your mode.

## What to keep in mind

- **Rewind code to here** and **Fork conversation from here** are not offered on a Codex chat, as on the other ACP
  agents: the conversation and its edits live in Codex's own session.
- A Codex chat is listed in the session rail with the tag **CX**, and deleting a project counts its Codex chats with the
  others.

See [Agents that are not installed step aside](../200-agents_not_installed/en.md) and
[Agents & models](../075-agents_and_models/en.md).
