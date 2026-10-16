# Implement rewind with a hidden CLI flag, and fork by copying the transcript

> Last updated: 2026-09-05
> Do not record the revision history by editing this file; check it with `git log -- docs/principle-exceptions/356-rewind-and-fork-hidden-cli-flags.md`.

- Related issue: [#356](https://github.com/Swttch/swttch/issues/356)

## What is used

The three features requested in issue #356 are implemented with the commands below.

| Feature | Means |
|---|---|
| Rewind code to here | `claude --resume <sid> --rewind-files <user message uuid>` |
| Fork conversation from here | Create a new session file by **copying the original transcript line by line** up to the fork point |
| Fork conversation and rewind code | A combination of the two above |

Fork, too, was first built with `--resume-session-at <entry uuid> --fork-session` and then changed. The reason is in "Fork writes the transcript directly" below.

For code rewind to work, file checkpointing must be enabled when the session is spawned.

Each means has a different degree of publicity, so they are listed separately.

| Means | Degree of publicity |
|---|---|
| `fileCheckpointingEnabled` setting | **Official.** It is in SchemaStore's `claude-code-settings.json`, its default is `true`, and there is [official documentation](https://code.claude.com/docs/en/checkpointing) |
| `CLAUDE_CODE_DISABLE_FILE_CHECKPOINTING` | **Official.** The description in the schema above states it explicitly |
| `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING` | Undocumented |
| `--rewind-files` | Hidden with `hideHelp()` |
| Session transcript file (JSONL) | Not a documented format. Fork writes to it |

**The checkpointing feature itself is official.** What is recorded as an exception is one hidden flag, one SDK environment variable, and the fact that fork writes to the transcript.

## Which principle does this violate

Of the **★ Core Principles** in `CLAUDE.md`, it is **No. 2, "Independence from official support"**. It runs into "Do not depend on undocumented internal protocols".

However, the nature of the violation differs from [#363](./363-mcp-status-control-request.md). The `control_request{subtype:"mcp_status"}` used by that exception was **an internal protocol exchanged between programs**.

What is used this time is **the CLI's own command-line arguments**. A person can type them as-is in a terminal, the CLI validates the arguments, and on failure it prints error messages meant for people to read.

```
Error: --rewind-files requires --resume
Error: --rewind-files is a standalone operation and cannot be used with a prompt
No message found with message.uuid of: msg_011Ceji...
```

The reason it is still recorded as a principle violation is that the stability standard `CLAUDE.md` adopts is "**the output contract of the official commands users run directly in the terminal**". A flag that does not appear in `--help` does not fully meet that standard.

## Under which criterion is this an exception

Of the three criteria in the [README](./README.md), it meets **the first (unavoidable because there is no other alternative)**.

### `/rewind` cannot run on our path

The CLI also offers the same feature as a slash command. The command definition is as follows.

```js
{ name: "rewind", aliases: ["checkpoint", "undo"],
  description: "Restore the code and/or conversation to a previous point",
  type: "local", supportsNonInteractive: false }
```

It has `supportsNonInteractive: false`, and all the command does is emit an `open_message_selector` event. It is a command that opens the selection screen of the interactive REPL, so it cannot work on our path, which has no such screen.

The list of slash commands provided by a headless session's `system/init` was also measured to contain 0 commands. There is no path at all for sending the command as text.

### The remaining alternative is for us to write the transcript without the CLI

Without the flag, we would have to handle the session JSONL directly. For rewind there is not even such a method (we would have to reproduce the location and format of the backup copies wholesale). For fork there is, and **fork did in fact take that route.** See "Fork writes the transcript directly" below.

## For reference: the official extension uses the same means

Examining `extension.js` of the official VSCode extension 2.1.257 gave the following.

| String | Occurrences |
|---|---|
| `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING` | 3 |
| `resumeSessionAt` | 5 |
| `forkSession` | 5 |
| `fileCheckpointingEnabled` | 1 (the extension also bundles the settings schema) |

This is **not a justification but reference material for assessing risk**. Principle No. 3 firmly states "do not imitate the internal implementation means of reference products", so the argument "it's fine because the official extension uses it" is not used.

That said, if a 1st-party client depends on the same interface, the probability of that interface disappearing without notice can be considered correspondingly lower.

## Fork writes the transcript directly (added 2026-09-05)

The first version of this document stated "Manipulating the JSONL directly is a deeper violation, so we do not do it". **That decision was reversed.**

### Why it could not be left to the CLI

With `--resume-session-at X --fork-session --session-id Y`, the CLI creates exactly the file we want. But it creates it **only together with a first message**. Creating a session and its first message in one go is the CLI's design.

This was confirmed in three ways.

| Attempt | The CLI's answer |
|---|---|
| Empty prompt | `Error: Input contained only whitespace` |
| `--input-format stream-json` + closing stdin immediately | Only the `SessionStart:fork` hook runs, no file, exit 0 |
| Interactive resume + closing stdin | `Provide a prompt to continue the conversation` |

In other words, forking through the CLI requires **injecting a message the user did not write.**

### The injection approach was actually built and then discarded

An approach that injects a seed message wrapped in `<system-reminder>` was implemented and confirmed to work. It does not show on screen (`parseUserContent` strips it). But it had three costs.

- Each fork costs **one API round trip and about 10 seconds**
- **The model's reply stays in the conversation.** Even when tightly told "output nothing", it emits a one-liner such as `(silence)`. A line of someone else's words ends up in a conversation the user never started
- More points of failure (CLI execution, timeouts, response parsing)

The copy approach finishes in **206ms**, and the conversation stays exactly as clean as the original.

### How to measure the size of the violation

The first version called this method "a deeper violation" on the grounds that "the entry structure, the `parentUuid` chain and the meaning of the auxiliary entries would all have to be reproduced". **That premise was wrong.**

What it actually does is **line-by-line copying**. The only parts of an entry it looks into are the two fields `uuid` and `type`, to find the cut point; everything else, including entries it does not understand, is carried over exactly like the entries it does understand. It is not reproducing a structure but **moving bytes**.

And the result has the same shape as what the CLI itself produces. The CLI's fork also copies the original entries as-is, uuids included, and it was measured that the CLI resumes the file we create normally with `--resume`.

If the format changes and this copy breaks, that would be the kind of change that also breaks the CLI's own `--resume`.

### What was narrowed down

- Writes go **only to a new file**. The original is only opened for reading
- It writes to a temp file and renames it. No one ever reads a half-written transcript (a sibling file in the same directory — rename is atomic only within a file system)
- Everything after the fork is the CLI's business. Resuming that session, sending to it and rewinding it all go through the usual paths

### User judgment

In a conversation on 2026-09-05, the developer (@yhk1038) checked the injection approach directly, judged it "a total mess", and instructed a switch to the copy approach.

It is also recorded that, in the same conversation, the developer had until then made clear that **the copy approach was "the method I most want to avoid"**. What was reversed was not the preference among methods, but the result of seeing with their own eyes what the alternative actually costs.

## How was the scope of the violation narrowed

### Code rewind uses a CLI flag instead of an internal protocol

The official extension uses `control_request{subtype:"rewind_files"}` for code rewind. That subtype also exists in the CLI binary, so we could use it too.

**We do not.** That kind of internal protocol is exactly what principle No. 2 targets, and a command-line argument doing the same job exists. At this point we stay closer to the principle than the reference product does.

### The checkpointing setting exposes the official key in our settings UI

`fileCheckpointingEnabled` is an official native setting, so our settings page must have that setting too. This is what principle No. 1 (CLI equivalence) requires.

Rather than inventing a new key of our own, the official key is added as-is to `ClaudeSettingsState` and toggled on the settings page.

At spawn time, that setting value is read to decide whether to inject `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING`. A user who turned the setting off in the terminal has it off in the GUI as well, and a user who touched nothing can rewind exactly as in the terminal, following the default `true`.

### The difference our spawn is currently creating

The CLI's decision function splits by execution mode.

```js
function Uj() {                       // is checkpointing enabled?
  if (R4()) return false;
  if (F8()) return _eO();             // SDK/headless mode goes this way
  return r1("fileCheckpointingEnabled", true).value   // the REPL uses the setting default true
         && !env.CLAUDE_CODE_DISABLE_FILE_CHECKPOINTING;
}
function _eO() { return __(env.CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING) && ...; }
```

A user who simply typed `claude` in the terminal can rewind code without setting anything.

We spawn with `-p --output-format stream-json`, so we fall into the SDK branch, and without the environment variable no backups accumulate at all.

In other words, **our spawn arguments were creating a state where "what works in the CLI does not work in the GUI".** Injecting the environment variable does not break principle No. 1; it keeps it.

### We do not hide the fact that there is no fallback

[#363](./363-mcp-status-control-request.md) was adopted on the condition that the official path is kept alive as a fallback. **This exception has no such fallback.** As described above, no alternative path exists.

Therefore, if the flag disappears, rewind does not get slower — it **disappears.** (Fork does not use the flag, so this does not apply to it.)

Instead, we make sure it does not fail silently. If the command fails, the error text the CLI produced is shown to the user as-is, and for messages with no backup to rewind to, the menu item is drawn disabled from the start. The basis for that decision is the `file-history-snapshot` entry in the session JSONL.

## Conditions under which this exception is no longer justified

- **A documented official path appears.** If a flag or command doing the same job comes to appear in `--help`, we move to it.
- **`--rewind-files` disappears.** We do not move on to restoring the backup copies ourselves to keep rewind alive. We hide the rewind menu and reopen the issue.
- **The CLI becomes able to create an empty branch.** If `--fork-session` creates a session file without a prompt, fork immediately goes back to that path. The reason to keep copying disappears.
- **`/rewind` comes to support non-interactive mode.** If `supportsNonInteractive` changes to `true`, "no alternative", the ground for this exception, disappears.

## User judgment

In a conversation on 2026-09-05, the developer (@yhk1038) was given three options (record as an exception and adopt / adopt without recording / do not adopt and defer) and directly chose **"record as an exception and adopt"**.

In the same conversation, the developer instructed: "if `fileCheckpointingEnabled` is an official native Claude Code setting, it must exist as a setting for us too". The section "The checkpointing setting exposes the official key in our settings UI" above reflects that instruction.
