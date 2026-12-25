# A long chat you leave alone is summarized while you are away

A provider keeps the start of a conversation in its cache for a while, so the next message of a long
chat costs little. After about an hour that cache is gone, and the next message sends the whole history
again at full price. Claude Code now summarizes a long conversation you left alone before that happens,
and the built-in agent does the same: you come back to a chat that is smaller, and the app tells you
what it did.

Last updated 2026-12-07.

## How it works

1. A built-in chat's turn ends with a reply, and you leave the chat alone.
2. About 54 minutes later, if nothing happened in the chat since, the app summarizes its older turns,
   exactly as **Summarize context** does when you ask for it. The last two turns stay as they were.
3. The transcript shows the summary where it was made, saying it was made while you were away.
4. When you send your next message, a line above the box says that the chat was summarized while you
   were away, how many turns became the summary and how many were kept. Close it with its X; it also
   goes away with your next message.

Nothing is lost: the whole history, the provider's original data and the file checkpoints stay in the
chat, as with any summary.

## When it does not happen

- The chat is short: the last request has to have reached half of the chat's working budget
  (Settings › Agents & models, 200,000 tokens unless you changed it, so 100,000 tokens by default).
- You came back earlier: any new turn, a queued or scheduled message, or a summary of your own cancels
  the wait.
- A **goal** is working (`/goal`), the chat is a **child chat** a team or `delegate_task` started, or it
  runs from the console (`aib`).
- The app was closed: the wait lives in the running app, and a restart starts none.

If you send a message while the summary is being made, it waits in the queue and goes out right after.

## What it costs

One summary request to the chat's provider, the same request **Summarize context** sends. It replaces
the request that would have sent the whole history again.

## Turning it off

Settings › Chat & notifications › **Summarize idle chats**. The switch is saved for all projects, as `idleCompaction` in
`~/.ai-bridge/settings.js`, the same key Claude Code uses in its own settings. A project's settings never
turn it on or off.

Chats with Claude Code, OpenCode or DeepSeek Harness use their own agent's compaction.
