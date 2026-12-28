# Headless runs

You can run the built-in agent from a terminal or a script, without opening a window, the way `claude -p` runs Claude Code. It uses the same provider settings, chats and history as the app.

```text
aib -p "fix the failing test"
git diff | aib -p "review this change" --output-format json
```

## Installing the `aib` command

Open Settings › Computer & remote access › **aib command** and choose **Install in PATH**. Terminals you open afterwards find `aib`; the ones already open, and the app's own terminal panel, find it after they restart. **Remove from PATH** undoes it.

- On Windows the installer puts `aib.exe` alone in the `bin` folder of the install folder, and Install puts that folder on your own PATH (`HKCU\Environment`). No other program comes with it, and no other PATH entry changes. Remove it here before you uninstall the app; an entry left behind names a folder that is gone and does nothing.
- On Linux and macOS, Install makes the link `~/.local/bin/aib` to the helper next to the app. A file of that name that is not AI Bridge's is never replaced or removed. If `~/.local/bin` is not on your PATH, the row says so; add it in your shell profile.

Without installing anything, the same command is `ai-bridge-agent-tools run`, next to the app.

## Options

The options are those of `claude -p`, so a script written for it needs only the program's name changed.

| Option | Meaning |
|------|------|
| `-p`, `--print` | Accepted, so `claude -p` command lines work as they are |
| `--cwd <dir>` | The project folder. Default: the current folder |
| `-c`, `--continue` | Go on in the built-in chat of this folder that was written last |
| `-r`, `--resume <id>` | Go on in this chat; `--session <id>` is the same |
| `--output-format text\|json\|stream-json` | What goes to standard output (below) |
| `--input-format text\|stream-json` | `stream-json` reads one user message per line of standard input, each a turn of the same chat; it needs `--output-format stream-json` |
| `--permission-mode <mode>` | `ask_before_edit` (default), `plan` or `bypass`; Claude Code's `default`, `acceptEdits`, `plan` and `bypassPermissions` too. `--mode` is the same |
| `--dangerously-skip-permissions` | The same as `--permission-mode bypass` |
| `--allowed-tools <list>` | Calls that run without approval (below); `--allowedTools` too |
| `--disallowed-tools <list>` | Tools the model is not offered, and commands that are refused (below); `--disallowedTools` too |
| `--max-turns <n>` | At most n model requests in the turn |
| `--max-wait <seconds>` | The longest wait the run sits out when the provider asks for one (a 429's `Retry-After`); one that asks for longer ends the turn with the provider's words. Default: every wait is sat out |
| `--max-time <seconds>` | The longest a turn may run: past it the turn is stopped as Stop stops it, and the result still names the chat, so `--resume` goes on from where it was. Default: no limit |
| `--append-system-prompt <text>` | Text the model reads after its system prompt |
| `--no-project-rules` | The project's `AGENTS.md` and `CLAUDE.md` are not given to the model as instructions; it can still read them as files |
| `--model <model>` | The chat's model from now on, as the model picker sets it |
| `--profile <id or name>` | The chat's provider profile from now on |
| `-h`, `--help` / `-v`, `--version` | The usage text / the version |

The prompt is the argument, the text piped to standard input, or both: the argument first, then a blank line, then the piped text.

## What you see

| `--output-format` | Standard output |
|------|------|
| `text` (default) | The final answer |
| `json` | One object at the end: `type: "result"`, `sessionId`, `status`, `isError`, `result` (the final answer), `declined` (each declined call's `name` and `target`), `usage` (requests and tokens), `durationMs`, and `error` when there was one |
| `stream-json` | Every event of the turn as the chat records it, one JSON object per line, then the same result object. `--json` is the same |

The events are the built-in agent's own records, the ones the app draws the chat from. They are not Claude Code's events and are not made to look like them, so a parser written for `claude -p --output-format stream-json` reads the result object the same way but not the events before it.

Standard error has the chat's id (`session: <id>`), anything that was declined, notices, and errors. Use the id with `--resume` to go on in the same chat, here or in the app.

| Exit code | Meaning |
|------|------|
| 0 | The turn completed |
| 1 | It did not: an error, a stop, `--max-turns` reached, a wait longer than `--max-wait`, a turn longer than `--max-time`, or a chat in use elsewhere |
| 2 | The command line was wrong, `--resume` names no built-in chat in that folder, `--continue` found none, or `--profile` names no profile |

## Approvals

Nobody can answer a card here, so anything that needs your approval is declined at once and the agent is told to finish what it can and say what was left undone. Each decline is printed and recorded. When you open that chat in the app, the list above the composer shows them.

`--allowed-tools` names the calls that run without a card instead. Entries are separated by commas or spaces:

- A tool's name: `read_file`, `edit_file`, or Claude Code's name for it (`Read`, `Edit`, `MultiEdit`, `Write`, `Bash`, `Grep`, `Glob`, `LS`, `WebFetch`, `WebSearch`, `Task`, `TodoWrite`).
- A command: `run_command(git diff:*)` allows the commands that start with those words, `run_command(npm test)` that command only. `Bash(...)` is the same. As with an allow rule from a card, a command that chains others, or a launcher such as `bash` or `python` with no further words, is never allowed by a prefix.
- An MCP server or one of its tools: `mcp__<server>`, `mcp__<server>__<tool>`.

What the app always asks about is still declined: a command that touches the repository's Git metadata, a call that names a secret, and anything your deny rules refuse. Calls that run without approval are recorded with the entry that allowed them.

`--disallowed-tools` takes the same entries the other way round. A tool named whole is not offered to the model at all, in the chat and in the chats it starts; an entry the chat has no tool for is reported as a notice. `run_command(<words>:*)` keeps the tool and refuses the commands that start with those words, before any approval.

`--permission-mode acceptEdits` is `ask_before_edit` with the file tools allowed. `--permission-mode bypass` turns approvals off for this run, as the same mode does in the composer. Only use it for work you would let the agent do unwatched. `plan` is read-only.

## What to keep in mind

- A chat can only be written by one program at a time. While the app is running a turn in a chat, a run on that chat is refused, and the other way around. An idle window does not hold a chat.
- A chat that is working on a goal is refused, because the app carries on with it by itself.
- The options of a run are recorded with its turn (`commandLine` in the chat's journal), so the app can tell what a run was allowed.
- Press Ctrl+C to stop a run.
