# A terminal, background processes and a file panel

AI Bridge now has three more of the things one reaches for while coding, and none of them requires leaving the window.

## Your own terminal

`Ctrl+backtick` opens the **Terminal** tab of the panels beside the chat: real shells in the project folder. Tabs hold separate shells, `+` starts another, and the tab's × closes that shell. The panel follows the app's theme and text size, has a thin scrollbar, and remembers its size per window.

This is your terminal, not the agent's: the shell is **not sandboxed**, the model never sees it and cannot type into it. Holding `Ctrl+Shift+C` copies the selection and `Ctrl+Shift+V` pastes — the app's browser-key guard steps aside inside the panel, so those keys mean the terminal's copy and paste rather than the browser's inspector.

The program is the platform default — PowerShell on Windows (falling back to `cmd.exe` when PowerShell is missing), `$SHELL` elsewhere — or the absolute path in the `terminalShell` setting of `~/.ai-bridge/settings.js`. That setting is global only: a project file can never choose what runs on your machine. A configured value that is not an installed program refuses to open, with a stated reason.

A shell belongs to the window that opened it. Another window cannot write into it or close it, and closing the window or quitting the app ends it. `xterm` is loaded the first time a terminal opens, so a chat that never uses the panel does not pay for it at startup.

## Background processes for the agent

The built-in agent can now keep something running while the conversation continues:

- `start_process` prepares a command exactly like `run_command` — the same approval card, the same shell, the same environment, the same sandbox (on Windows, an AppContainer with the network denied unless the card allows it for this one process). The difference is that it has **no timeout** and returns as soon as the process started. The approval card says so. A **"Always allow commands starting with …" rule never covers it**: the card does not offer one, and rules already saved for a command are not used to start a process, because a rule is consent for one bounded command and a process keeps running after the turn.
- `read_process_output` reads what it printed from a byte cursor, at most 32 KiB per call.
- `stop_process` ends it, `list_processes` lists the chat's processes.

**At most four run in one chat.** Output is written into the chat's own folder, capped at 8 MiB; past the cap the bytes are dropped while the pipe keeps draining, so a chatty program is never blocked by us. The journal records the start and the end of each process with its exit code, and the first look after an app restart records that the previous run's process is gone — the history never claims a dead run's process is still running.

They end when you stop the chat, delete the chat, or quit the app. **Survival over a restart is not promised**, and there is no detached job, automatic restart or reattach. While one is running the composer shows a compact "1 background process running" line with a stop button (and "Stop all" for several).

On Windows there is one limit worth knowing before you ask for a server: **a process started in the sandbox cannot be reached from a normal browser**, because AppContainer loopback needs an administrator exemption and AI Bridge does not add one. Watchers, builds and test runners — the things whose output the agent then reads — are the intended use. Network still follows the per-command permission: it is denied unless the approval card allows it for that exact process.

## The project file panel and a read-only viewer

**Files** is a tab of the same panels, with the project tree and a viewer under it (beside it once the panel is wide enough or docked at the foot):

- The tree lists one folder at a time and **honours `.gitignore`**, `.ignore` and Git's own excludes through the same walker the agent's file tools use. Folders open when you ask for them; symbolic links and reparse points are never followed.
- Keyboard: the arrow keys walk and expand, `Enter` opens, `Home`/`End` jump. Right-click opens a menu: **Open in viewer**, **Open file**, **Reveal in the file manager**, **Copy path**, **Mention in the message box**.
- The viewer is read-only. It shows a file up to 512 KiB with syntax colour and line numbers, and names "too large" or "binary" instead of showing part of it. Nothing in the panel edits, checkpoints or writes.

"Open file" and "Reveal" still go to your own editor and file manager — the same behaviour as every other file link in the app.

## Where they live

Both are panels beside the chat: open them with the panels button at the end of the top bar and pick the tab, or type its name in the command palette (`Ctrl+K`). While the panels are docked at the foot of the chat, both are rows of the top bar's ⋮ menu too, each with a check mark while it is open ([Panels on the side](../159-chat_or_code_pinned_chats_and_the_side_panel/en.md#panels-on-the-side)).

## Limits

- The terminal and the file panel are per window; they are not shared between windows.
- A shell dies with its window even if the window is still "open" in a saved layout — nothing survives a restart.
- Background processes are in-memory supervision: no detached jobs, no survival over a restart, and the Windows loopback limitation above.
- The viewer never edits, and a file over 512 KiB is refused rather than truncated.
- The panel's own UI strings are translated into all nine UI languages. The strings the *agent* reads (tool descriptions) and terminal program output stay exactly as they are, by design.
