# A simpler top bar

The top bar of a chat had filled up. Beside the ⋮ button sat three or four more icons (the conversation tools, Export
as Markdown, the task board and whatever you had pulled into the dock), and the ⋮ menu itself listed every item twice
over, each with a drag handle and an eye. Now the bar ends in two controls, and the menu is a plain list.

## What is left in the bar

- **Task board**, only in a chat on the built-in agent. It is coloured while the board is open and while tasks are at
  work, with a count of those still running. `Ctrl+Alt+B` and the command palette still show and hide the board as
  before ([the task board](../130-task_board/en.md)).
- **⋮ (More)**, everything else.

The session title gets the width the other icons gave up.

## The ⋮ menu, in three groups

1. **The bottom panels**: Terminal (with its key, `Ctrl+backtick`), Files, Git and Browser preview. Each row is a
   switch: it opens the panel, or closes it when it is already open, and a check mark at the end of the row says which
   panels are open now.
2. **This chat**: Search conversations and bookmarks; on the built-in agent also File checkpoints, Compact context and
   AI Bridge event records; Export as Markdown; on the built-in agent Export built-in chat; and Import built-in chat.
   A row that cannot work yet is shown dimmed rather than hidden: Export as Markdown before the chat's first message,
   File checkpoints and Compact context while the agent does not offer them.
3. **Resources & tasks**, the drawer with the runtime queue and what each chat is using.

A row runs what it names and closes the menu. There is nothing to drag, pin or hide.

## What moved out

What the user menu at the foot of the session rail already holds is no longer repeated in ⋮: **Settings**, **MCP
servers**, **Scheduled messages** and **Background tasks** open from there, and the dot on the avatar still tells you
that a background task is running.

## The dock is gone

The dock (icons beside ⋮ that you chose with the eye in each row, in an order you set with the handle) is removed
([what it was](../026-customizable_header_dock/en.md)). The eye was the confusing part: it said whether an item sat
in the dock, not whether its panel or board was open, so opening and closing the task board never changed it. The
check mark on a panel row and the colour of the task board button now say what is open.

A dock layout saved by an earlier version stays in your settings file, but nothing reads it any more.

## The browser preview panel closes

Closing the **Browser preview** panel with its × hid only its controls: the panel's frame and title row stayed at the
foot of the chat, so it looked as if it would not close. It now goes away as a whole, like the other panels, and
comes back with the address you had typed.

## From the keyboard

- On ⋮, `Enter`, `Space`, `↓` or `↑` opens the menu.
- `↑` `↓` move between the rows (dimmed rows are skipped), `Home` and `End` jump, `Enter` runs the row.
- `Esc` or `Tab` closes the menu and focus returns to ⋮; a click outside closes it too.
- In right-to-left the menu opens from the other side, back over the bar.
