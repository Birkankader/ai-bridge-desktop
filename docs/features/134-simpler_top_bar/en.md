# A simpler top bar

The top bar of a chat had filled up. Beside the ⋮ button sat three or four more icons (the conversation tools, Export
as Markdown, the task board and whatever you had pulled into the dock), and the ⋮ menu itself listed every item twice
over, each with a drag handle and an eye. Now the bar ends in two or three controls, and the menu is a plain list.

## What is left in the bar

- **The panels button**, which shows and hides the panels beside the chat, such as Changes, Terminal and Files
  ([one panel at the side](../159-chat_or_code_pinned_chats_and_the_side_panel/en.md)). `Ctrl+J` does the same.
- **Subtasks**, only in a chat on the built-in agent, and only once the chat has subtasks or while their panel is
  open. It is coloured while the panel is open and while tasks are at work, with a count of those still running.
  `Ctrl+Alt+B`, the command palette and the user menu show the panel at any time
  ([Subtasks](../130-task_board/en.md)).
- **⋮ (More)**, the rest of what you can do with this chat.

The session title gets the width the other icons gave up.

The session rail stays beside the chat in a window 900 pixels wide or wider. In a narrower one, or when a panel beside
the chat needs the room, it is a drawer over the page, which the button at the start of the bar opens.

## The ⋮ menu, in groups

1. **This chat**: **Search conversations and bookmarks**; on the built-in agent also **File checkpoints** and
   **Compact context**.
2. **Export and import**: **Export as Markdown**; in a built-in chat also **Export as an AI Bridge file**; and
   **Import a chat from a file**.
3. **Diagnostics**: **Running chats & resources**, the drawer with the runtime queue and what each chat is using; on
   the built-in agent also **Look at a turn step by step** and **Raw records (JSON)**.
4. **Panels**, only while the panels are docked at the foot of the chat: Changes, Canvas, Notes, Terminal (with its
   key, `Ctrl+backtick`), Files, Git and Preview. Each row is a switch: it opens the panel, or closes it when it is
   already open, and a check mark at the end of the row says which panel is open now. At the side of the chat the
   panels have tabs of their own instead.

A row that cannot work yet is shown dimmed rather than hidden: **Export as Markdown** before the chat's first message,
**File checkpoints** and **Compact context** while the agent does not offer them.

A row runs what it names and closes the menu. There is nothing to drag, pin or hide.

## What moved out

What the user menu at the foot of the session rail already holds is no longer repeated in ⋮. **Settings**, **Guide** and
**What's new in this version** open from there, and for the open chat **This chat's scheduled messages** (while one
waits) and **Subtasks**, or **Background tasks** in a chat on another agent. The dot on the avatar still tells you that
a background task is running. The MCP servers are in Settings › Tools & MCP servers.

## The dock is gone

The dock (icons beside ⋮ that you chose with the eye in each row, in an order you set with the handle) is removed
([what it was](../026-customizable_header_dock/en.md)). The eye was the confusing part: it said whether an item sat
in the dock, not whether its panel or board was open, so opening and closing the task board never changed it. The
check mark on a panel row and the colour of the **Subtasks** button now say what is open.

A dock layout saved by an earlier version stays in your settings file, but nothing reads it any more.

## The browser preview panel closes

Closing the **Preview** panel with its × hid only its controls: the panel's frame and title row stayed at the
foot of the chat, so it looked as if it would not close. It now goes away as a whole, like the other panels, and
comes back with the address you had typed.

## From the keyboard

- On ⋮, `Enter`, `Space`, `↓` or `↑` opens the menu.
- `↑` `↓` move between the rows (dimmed rows are skipped), `Home` and `End` jump, `Enter` runs the row.
- `Esc` or `Tab` closes the menu and focus returns to ⋮; a click outside closes it too.
- In right-to-left the menu opens from the other side, back over the bar.
