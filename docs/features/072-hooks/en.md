# Your own hooks for the built-in agent

The built-in agent can now run one of your own commands at a moment in its work: when a chat
starts, before a message is sent to the model, before or after it uses a tool, and when its turn is
about to end. A hook can stop an action or ask you about it. It can never approve one.

The app also ships three hooks of its own, listed above yours with a switch each. They are checks
built into the app, not commands, and need no enabling:
[Skills, subagents, hooks and a plugin come with the app](../162-skills_agents_hooks_and_a_plugin_come_with_the_app/en.md).

## Starting from a preset

Settings → Plugins & hooks offers three presets. One adds the local date when a session
starts. The other two request confirmation before shell commands or file edits. Select a
preset to review its event, matcher and command, then choose **Add hook**. The status above the list shows whether the saved hooks are enabled.

## The file

`~/.ai-bridge/native-hooks.json`, in Claude Code's shape, so a block you already have can be pasted
in:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "run_command|edit_file",
        "hooks": [{ "type": "command", "command": "node ~/check.mjs", "timeout": 30 }]
      }
    ]
  }
}
```

It is **global only**. A project is never read, and neither is `~/.claude`, so a repository can
never become a command that runs on your machine. The file is also the only thing that matters:
`hooks` handlers of any type other than `command`, and any event not listed below, are skipped and
listed under **Not supported here** in Settings.

## The trust rule

A hook runs only while **the exact bytes of the file** are the ones you enabled. The enablement is
`~/.ai-bridge/native-hooks-grant.json`, holding the SHA-256 of those bytes and a signature of it with
a key of this install (in Windows Credential Manager as `ai-bridge/grant-key`, elsewhere in
`~/.ai-bridge/grant-key`).

- A grant this install did not sign enables nothing: one written by hand, brought from another
  computer or left by a release before 2026-11-04. After that update your hooks are off once, Settings
  shows them as not enabled yet, the chat says why, and **Enable these hooks** signs them again.

- A new file you paste in is **not enabled yet**: Settings says so, shows every command, and offers
  **Enable these hooks**. The first hook you add from Settings is different: the file did not exist
  before, so it holds only what you typed, and adding it enables it in the same click.
- A file that changed outside Settings does **not** run. Settings says the file changed, shows every
  command, and offers **Enable these hooks**; nothing else switches it back on.
- **Enable these hooks** grants exactly the bytes the page showed you. If the file changes again
  between showing it and your click, the click is refused with *The hooks file changed since this
  page showed it* and the page shows the new contents, so you never enable commands you did not see.
- Settings' own **Add** and **Delete** write the file and move the grant with it — but only if the
  grant matched the file before the edit. A file that was changed outside Settings stays disabled
  until you review it, even if you click Add afterwards.
- A file that cannot be read, is not valid JSON, or holds an invalid matcher regular expression
  means **no hook runs at all** and one notice appears in the transcript. There is never a partial
  set, and the chat is never failed because of it.

The chat itself tells you when a file you rely on is not running: **Your hooks file changed, so no
hook runs until you enable it again in Settings › Plugins & hooks.** or **Your hooks file is
not enabled, so no hook runs. Enable it in Settings › Plugins & hooks.** A guard that stops
silently is worse than no guard. One notice per chat is enough, so reopening the chat does not pile
them up.

## The events

| Event | When | What a hook can do |
|---|---|---|
| `SessionStart` | the first turn of a chat in this app run (`source` is `startup` for a new chat, `resume` for an existing one) | add context |
| `UserPromptSubmit` | before the turn's first model request | block with a reason shown to you, or add context. A blocked prompt is never sent to the model, not even on a later turn |
| `PreToolUse` | after a tool call's arguments are known, before anything is prepared or run | deny the call, or ask for approval |
| `PostToolUse` | after a tool finished | block and feed the model a reason (the result itself stays), or add context |
| `Stop` | when the turn is about to end | block with a reason, which gives the model one more step, at most eight blocks per turn |
| `SubagentStop` | when a delegated task's turn is about to end (in place of `Stop`, which a task never runs) | the same as `Stop`, for the task's turn |

Tool hooks also run for delegated child tasks, so delegating cannot bypass a guard. `SessionStart`,
`UserPromptSubmit` and `Stop` are root-only, and `SubagentStop` runs only in a delegated task.
`SubagentStart`, `PreCompact` and `Notification` are not built.

`Stop` may block at most **eight times in one turn**. The hook is asked again after the eighth, and
only if it blocks then does the turn end, with a visible notice — a hook that stops blocking is
honoured at once.

## Writing a hook

The command runs in the chat's project folder, as you, **outside the sandbox**, with the same shell
that `run_command` uses (PowerShell on Windows unless `shell` says `cmd`; `sh` on Linux and macOS
unless it says `bash`). It gets the clean command environment — the same variables your approved
commands see, never a provider credential — plus `CLAUDE_PROJECT_DIR` and `AI_BRIDGE_PROJECT_DIR`.
`${CLAUDE_PROJECT_DIR}` in the command text is replaced with the project folder before it runs.

One JSON object arrives on stdin and then the stream closes:

```json
{
  "session_id": "…",
  "transcript_path": "…/journal.jsonl",
  "cwd": "/path/to/project",
  "hook_event_name": "PreToolUse",
  "permission_mode": "default",
  "tool_name": "run_command",
  "tool_input": { "command": "npm test" },
  "tool_use_id": "call-1"
}
```

`UserPromptSubmit` carries `prompt`, `SessionStart` carries `source`, `PostToolUse` adds
`tool_response` (the tool's own result, unedited) and `Stop` and `SubagentStop` carry
`stop_hook_active`.

### What your hook says back

- **Exit 2** blocks, and what it wrote to stderr is the reason. On `PreToolUse` the call is denied
  before anything runs; on `PostToolUse` the model gets the text as feedback; on `Stop` the model
  takes one more step; on `UserPromptSubmit` the message is not sent to the model.
- **Exit 0 with a JSON object on stdout** is read leniently. `hookSpecificOutput.permissionDecision`
  is `allow`, `deny` or `ask`; `permissionDecisionReason` is the reason; `additionalContext` is text
  the model reads. The block's `hookEventName` must equal the event that fired, or its fields are
  discarded. `hookSpecificOutput.updatedInput` is ignored, and the legacy top-level `decision`
  accepts only `approve` or `block`.
- **Exit 0 with plain text** adds context on `SessionStart` and `UserPromptSubmit`, and is ignored
  elsewhere.
- **Any other exit, a command that cannot start, or a timeout** is a warning: the row says **A hook
  failed …** with the exit code and the first part of stderr, and the turn continues.

A guard that fails, times out or cannot start does not stop the action. Only exit 2 or a deny does.
That is deliberate — a broken script must not be able to lock you out of your own agent — so watch
for the warning row when you rely on a guard.

A denied call is drawn as a call that never started, not as one in progress: **Run echo forbidden ·
Not started**, with the command the model sent.

Hooks on one event run one after another, in the order they appear in the file. Their results are
merged most-restrictively: `deny` beats `ask` beats `allow`, blocking reasons are joined, and added
contexts arrive in order. A reason a hook gives is capped like added context (10 KiB), so a guard
that dumps a whole log cannot flood the conversation.

### What a hook cannot do

Hooks can only tighten, never loosen:

- `permissionDecision: "allow"` is recorded and **never** skips an approval card, a session grant or
  the sandbox.
- `ask` forces the approval card even when a session grant or a command-prefix rule would have
  skipped it. A tool that has no card (every read-only tool) fails closed as a denial that says so.
- `updatedInput` is ignored and recorded as ignored: arguments are never rewritten.
- `continue: false` is recorded and not honoured; use a blocking decision instead. The transcript
  row says it was ignored.
- A `SessionStart` hook cannot block: exit 2 there has no effect, and the row says its result was
  ignored.

## Timeouts and stopping

The default timeout is **60 seconds** — shorter than Claude Code's ten minutes, because a hung hook
would hold the whole chat that long. `"timeout"` takes 1–600 seconds. On a timeout, and when you
press Stop, the hook's **whole process tree** is killed, the cancelled turn runs no further hook and
**the action the hook was guarding does not run**: a guard cannot be killed out of the way. Output is
bounded to 256 KiB per stream (the rest is still read and discarded, so a chatty hook cannot block),
and the transcript says when it was cut.

A hook that only records something need not hold the chat at all: with `"async": true`, as in Claude
Code, it is started and the turn goes on at once. Such a hook cannot block, ask or add context, whatever
it prints, and Stop does not end it. Leave `async` out of a hook that guards something.

## In the transcript

A hook that succeeded and had nothing to say leaves no row. A block, a denial, an `ask`, a warning or
added context is one compact row, worded for the event it happened on, with the exact command behind
it:

- `PreToolUse` and `UserPromptSubmit`: **Hook blocked this: …**
- `PostToolUse`: **A hook gave the agent feedback: …** (the tool already ran; the result is intact)
- `Stop` and `SubagentStop`: **A hook asked the agent to continue: …**
- `ask`: **A hook asked for your approval: …**
- any failure, including a timeout: **A hook failed (Event): …** in one sentence, with the exit code
  and stderr, and nothing repeated underneath
- added context: **A SessionStart hook added context.** — the row names the event, so notes from
  `SessionStart` and `UserPromptSubmit` cannot be mistaken for each other
- you pressed Stop while a hook ran: **A hook was stopped because you stopped this response.** —
  nothing failed, so nothing says it did
- `SessionStart`: **A SessionStart hook cannot block; its result was ignored.**

The journal keeps one bounded record per hook run: the event, the command, the matcher, the decision,
the exit code, how long it took, whether it timed out, a `systemMessage` a hook wrote, and the first
500 characters of each stream.

Added context and feedback reach the model as text that is clearly labelled as coming from a hook —
not from you and not from the provider — so it survives closing and reopening the chat and context
compaction. A prompt a hook blocked never reaches the model later: the whole turn of that prompt is
left out of the conversation the model sees, while your own bubble stays on screen.

## Three working examples

Windows, block a command that looks like a force push:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [
          {
            "type": "command",
            "shell": "powershell",
            "command": "$in = [Console]::In.ReadToEnd() | ConvertFrom-Json; if ($in.tool_input.command -match 'push\\s+.*--force') { [Console]::Error.WriteLine('Do not force-push.'); exit 2 }"
          }
        ]
      }
    ]
  }
}
```

Windows, a guard script: `node` (or Python, or anything else) writes to stderr and exits 2, and the
call is denied. This works because a native command's exit code reaches PowerShell through the
runtime, so a failing script is never read as success:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "edit_file|write_file",
        "hooks": [
          {
            "type": "command",
            "command": "node \"${CLAUDE_PROJECT_DIR}\\scripts\\guard.mjs\"",
            "timeout": 30
          }
        ]
      }
    ]
  }
}
```

Unix, add the current git branch to every chat's context:

```json
{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "shell": "bash",
            "command": "printf '{\"hookSpecificOutput\":{\"hookEventName\":\"SessionStart\",\"additionalContext\":\"Branch: %s\"}}' \"$(git -C \"$CLAUDE_PROJECT_DIR\" branch --show-current)\""
          }
        ]
      }
    ]
  }
}
```

## Matchers

The matcher selects tools by their native name: `list_files`, `read_file`, `search_files`,
`edit_file`, `write_file`, `run_command`, `start_process`, `read_process_output`, `stop_process`,
`list_processes`, `git_status`, `git_diff`, `git_log`, `git_add`, `git_commit`, `git_create_branch`,
`git_switch`, `web_fetch`, `web_search`, `update_plan`, `read_skill`, `delegate_task`,
`follow_up_task`, `wait_for_tasks`, `cancel_task`, `list_mcp_resources`, `read_mcp_resource`, and each MCP tool as
`mcp__<server>__<tool>`, as in Claude Code: the server's name in Settings and the tool's own name, so
`mcp__memory__.*` matches every tool of the server named `memory`. The hook's `tool_name` is the same name; the
hashed name the model calls the tool by is never matched. A tool called through Code Mode (`mcp_run` or a script of
`mcp_script`) is matched under the same name; `mcp_search` and `mcp_script` themselves are matched under their own. There
are no aliases: `Bash` and `Edit` never match.

- Absent, empty or `*` matches every tool.
- A pattern of letters, digits, `_` and `|` only is an exact list: `run_command|edit_file`.
- Anything else is a regular expression, unanchored: `^git_`.

`SessionStart` matches its `source`. `UserPromptSubmit`, `Stop` and `SubagentStop` have no subject,
so their matchers are ignored.

## Settings

Settings › Plugins & hooks › **Hooks** shows the state — enabled, not enabled yet, changed
outside Settings and needing review, or broken with the reason — every hook with its event, matcher,
full command and timeout, a Delete button, an Add form (event, matcher, command, timeout, shell),
**Enable these hooks** when there is something to review, **Open folder**, and the entries that are
not supported here. A file holding no hooks at all just says so.

## What is not built, compared with Claude Code

- Only `command` handlers. `http`, `mcp_tool`, `prompt` and `agent` handlers are skipped.
- No `allow`, no `updatedInput`, no `continue: false` — see above.
- No subagent events, and no matcher aliases such as `Bash` or `Edit`.
- The default timeout is 60 seconds rather than ten minutes.
- On Windows a command runs in PowerShell unless `shell` says otherwise.
- Only these five events; every other event name is skipped and listed in Settings.
- The file is global and read once per turn; there is no live reload while a turn runs.

There is no sandbox around a hook: it is your own command, exactly like a command you type in the
terminal panel. Hooks are not visible to the agent as tools, and an MCP server cannot add one.
