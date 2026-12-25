# /clear asks before it stops a chat that is still working

`/clear`, its key (`Ctrl+Shift+C` by default, `Cmd+Shift+C` on macOS) and **Stop and start a new chat (/clear)** in
the `/` panel start a new chat in the window. Until now they did it at once: a reply that was streaming was stopped
without a word, and work the chat had queued or handed to child tasks went on, or was cut off, out of sight.

Last updated 2026-11-26.

## What changes

When the chat on screen is idle, nothing changes: the new chat opens at once, with no question.

When it is still working, a question comes first: **Stop and start a new chat?** It says what clearing would end,
and only what applies to this chat:

- **The reply in progress is stopped.** A reply is streaming, or a turn has started (it may be waiting for an
  approval).
- **N subtasks are cancelled.** A built-in chat has subtasks that are still running.
- **N queued messages are not sent.** Messages you sent while the chat worked are still waiting in its queue.
- **Its goal is paused.** The chat has a goal (`/goal`) that is active or waiting for its provider, and would
  otherwise start another turn by itself in the chat you left.

It ends with **The chat stays in the sidebar**: nothing is deleted, and you can open the chat again and go on, or
resume its goal from the goal line.

**Stop and start a new chat** does all of that and opens the new chat. **Cancel** (and Escape) leave everything as it was.
Cancel has the keyboard focus, as in the other questions that stop work.

## Good to know

- The three ways in are one action, so they ask the same question.
- Pressing the key again while the question is open does nothing.
- If the turn ends while the question is open, **Stop and start a new chat** stops nothing: only what still runs is
  stopped.
- Messages held from before the app last closed are not part of the question: they are never sent by themselves and
  stay with the chat you left.
- Background tasks of a Claude Code chat are not stopped by clearing, as before, so the question does not mention
  them. Stop them from the activity line or **Running chats & resources** in the chat's ⋮ menu.
- The key can be changed in Settings › Keyboard shortcuts ([Keyboard shortcuts you can change](../095-keyboard_shortcuts/en.md)).
