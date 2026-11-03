# Headless runs

You can run one turn of the built-in agent from a console, without opening a window. It uses the same provider settings, chats and history as the app.

```text
ai-bridge-agent-tools run --cwd <folder> [--session <id>] [--json] [--mode ask_before_edit|plan|bypass] "<prompt>"
```

The program is installed next to the app.

## What you see

The final answer goes to standard output. With `--json`, every event of the turn goes there instead, one JSON object per line. Standard error has the chat's id, anything that was declined, and errors. Use the id with `--session` to go on in the same chat, here or in the app.

| Exit code | Meaning |
|------|------|
| 0 | The turn completed |
| 1 | It did not: an error, a stop, or a chat in use elsewhere |
| 2 | The command line was wrong, or `--session` names no built-in chat in that folder |

## Approvals

Nobody can answer a card here, so anything that needs your approval is declined at once and the agent is told to finish what it can and say what was left undone. Each decline is printed and recorded. When you open that chat in the app, the list above the composer shows them.

`--mode bypass` turns approvals off for this run, as the same mode does in the composer. Only use it for work you would let the agent do unwatched. `--mode plan` is read-only.

## What to keep in mind

- A chat can only be written by one program at a time. While the app is running a turn in a chat, a run on that chat is refused, and the other way around. An idle window does not hold a chat.
- A chat that is working on a goal is refused, because the app carries on with it by itself.
- Press Ctrl+C to stop a run.
