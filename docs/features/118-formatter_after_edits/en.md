# A formatter after edits

## What it does

When you set one in Settings › Tools & MCP servers, the built-in agent runs your command on a file after each successful edit of a matching type, for example `rustfmt $FILE` for `.rs`. It is off until you turn it on.

## How it behaves

- `$FILE` is the edited file. Without it, the path goes at the end of the command.
- It runs in the same sandbox as the agent's commands, for at most 60 seconds, with no approval card, because you set it yourself.
- A failure or a timeout is a note the model reads. The edit stands.
- The agent sees the file as it ends up, and Restore brings back the file from before the edit.

## What to keep in mind

- The setting is global. A project cannot set it, change its command or turn it on.
- If its file cannot be read, no formatter runs and Settings says so until you save.
- Restore covers the edited file. Anything else your command changes is not in the file checkpoints.
