# A quieter, more readable chat screen

> Related: **Odak readable workbench** (`docs/desktop/design/odak-readability-2026-10-30.md`), AI Bridge 0.13, deepseek-v4.1-flash working tree

## What's new

The conversation column was doing too much talking. Three tool calls in a row were three full rows, each with its own clock, the agent's name and a bookmark icon; a plan was ASCII brackets and half the window; a command approval explained the Windows sandbox in nine sentences and pushed its own buttons off the screen. This update tidies all of that for native chats (the built-in agent) without changing what any of it does, and finishes the promises the readability brief made for the screen you read most.

Nothing was deleted to do it. The original provider records, the tool arguments, the full paths, the exact timeout and the exact sandbox policy are all still there, one click away.

## What you see now

### Tool work is grouped, and titled by what it did

Consecutive tool steps of one turn are folded into one card — **Reading files** (reading a file or listing a folder), **Searching the project**, **Exploring the project** when a run both reads and searches, **Editing files**, **Running commands**, or **Agent activity** when the run mixes in edits, commands or other tools — with the operation count at the end. The same grouping covers the built-in agent's own tools (`read_file`, `list_files`, `search_files`, `edit_file`, `write_file`, `run_command`, the git readers). A group opens by itself while it is running, and when something failed or was declined, so those states never hide behind a fold; everything inside — the command, its output, the working directory, the path, the time — is in the card when you open it.

A run of **one** step is not a card. The step is drawn as its own row, so the only call in a turn is not hidden behind "Editing files · 1 step", and its details still open on click.

Failures, declined requests, running and waiting steps, permission cards, questions, plans and substantial replies are never folded away.

### One time per run, and a quieter gutter

Only the first entry of a run by the same author in the same minute shows the clock and the name. A step card has one time for the whole card; the details keep the exact timing. The bookmark icon appears when you hover the row or reach it with the keyboard, and stays visible on an entry this window knows is bookmarked. The message navigator and the bookmark list work as before.

### Tools speak in plain words, in the right tense

A row says **Read src/math.js**, **Search for add**, **List .**, **Edit src/math.js**, **Run node test.js**, and MCP calls read **server › tool** — and the verb follows what actually happened: **Editing src/math.js** while it runs, **Edited src/math.js** once it did, and **Edit src/math.js** with *Failed* or *Declined* beside it when it did not, or with *No result* when the turn ended before the call finished (you pressed Stop while a hook ran). A failed edit no longer claims "Edited … Failed", and a running command no longer claims "Ran … Running".

Permission titles ask **Edit src/math.js?** and **Run this command?** instead of naming the tool. The raw tool name and the absolute path stay in the expanded details, and the whole path is the tooltip behind the shortened one. Every built-in agent row shows paths relative to the project when the file is inside it.

### The plan is a plan

The plan the agent records is drawn with real status icons (done, in progress, pending), each with its name for a screen reader, in the conversation's own column — not ASCII `[x]`/`[~]`/`[ ]`. The `update_plan` tool row that used to sit next to it is gone; its record stays in the events. While the plan has unfinished steps, a compact line above the composer says where the work stands (**Plan 1/3 · Fix the parser**) and opens the whole list on click; a finished plan leaves no line behind.

### The command approval fits on the screen

The card is bounded by the space it has, scrolls only its middle, and keeps its answers and the **Esc to cancel** hint visible. The line above the command is short — **PowerShell · src/app · 2 min** — with the shell's name instead of its executable path, the folder written relative to the project (left out when the command runs at the project root, `~`-style under your home folder) and the timeout in plain minutes. The executable, the whole folder and the exact milliseconds stay under **Technical details**. The sandbox is one line — *Runs in the Windows sandbox: no network, this project's folders only, temporary files in the sandbox's own storage.* — with the exact policy one click away, and the `\\?\` long-path prefix is gone from what you read. **Always allow this exact command** was renamed **Allow this exact command for this chat**, which is what it does: the grant is held for this conversation only, and only for the same command, shell, folder, timeout and environment.

### The chat names the agent that is running

**Tell Claude what to do instead**, **Claude will ask for approval**, the plan approval's feedback box, the "the file changed too much" notice and the output-limit recovery hint now say the agent running this chat — *Claude* for Claude Code, *AI Bridge* for the built-in agent, the harness's name for the others. Claude chats keep saying Claude.

### Welcome and composer

The welcome screen no longer offers the paperclip when attachments are off for the current agent and model; it describes what really works. With no provider configured, **Set up the built-in agent** is the screen's main action instead of a small chip. The icon-only composer buttons (minimize, prompts, commands) have a tooltip and a name for assistive tech in every language. A model chip you cannot change is no longer a button: no pointer, no hover, and its tooltip says the model comes from the AI Bridge connection.

### The `/` and `@` panels

The `/` panel sits above the composer at the composer's width, with the app's thin scrollbar instead of a second native one. `@` at the project root now lists the files that live beside the folders — `test.js` next to `src/` — instead of directories only. The note about linked projects appears only when the workspace really has linked projects.

### Keyboard

- `Ctrl+P` (`⌘P`) focuses the composer and opens the `@` file picker.
- `Ctrl+Shift+P` (`⌘Shift+P`) focuses the composer and opens the `/` command panel.
- On a settings page both first go back to the chat.
- Neither fires inside a dialog.
- `Ctrl+K` still searches the session list.

Both keys are named where shortcuts are listed (the composer's commands button and the palette's "Mention file…" row).

### Developer detail moved out of the reading flow

- **AI Bridge event records** (the raw JSON) is no longer a block under every transcript. It is a dialog from the conversation tools, and it is still complete: every original event, in order, nothing edited or summarised.
- **Compact context** says *about 16 KB of conversation* instead of *Serialized context: 16,817 bytes*, with the catalog hash, request ID and exact bytes under **Technical details**. Instead of a disabled **Preview older turns** button, the reason replaces it.
- **File checkpoints** list each recorded turn with a local date, correct plurals and plain words; a normal turn carries no "recorded" tag (an unusual one says *Needs attention*). The note about child checkpoints appears only in a chat that really delegated work, and the three opening lines are one size. **Review restore** says what restoring will write — *Only files the agent edited are restored* — names the files relative to the project (the whole path is the tooltip, the encoding shows only when it is not UTF-8), counts approved commands through proper plurals, and asks once before it writes.

### The review sheet

- A file with exactly one applied edit shows one diff: the net change, with the edit's tool and status on a single line under it — not the same change again under "Edit 1 of 1". Two or more edits keep their per-edit history.
- **Individual edits** no longer appears above nothing when the file has a single edit.
- One close control (the X), not an X and a second **Close review**.
- **Open file** per file, through the same open-file path the rest of the app uses.

## What was not changed

Runtime behaviour, permissions, saved preferences, provider data and the Claude Code chats are untouched. The grouping, wording and layout are presentation only; `provider.raw`, the journals and every tool argument stay unedited and complete.

## Verified

The first pass was checked with `bash ./scripts/build.sh wv-lint`, the full `wv-test` suite and the Rust tests for the `@` file list. The corrections described above changed code and tests again and were checked only with `wv-tsc` (TypeScript); their tests have not been run yet. The live Tauri app, Windows DPI scaling and a real gateway were not run for this change; the checks are the test suite and a review of the working tree.
