# Archive chats, and sort and filter the rail

The session rail lists every chat of an environment. A long history buries the chats you use, and
deleting a chat you might want back is too much. Two things help:

- **Archive** takes a chat off the rail without touching it.
- A button beside the rail's search **sorts** the chats and **filters** them by agent.

## Archive a chat

Open the ⋮ menu of a chat in the rail (or right-click it) and pick **Archive**. The chat leaves the
rail of every window at once. Nothing is deleted or moved: its transcript or journal is not
opened, changed or copied, and it keeps working with `/resume`, the command palette and the old
session dropdown, which still list every chat so an archived chat can always be found by name.

Archiving a pinned chat also unpins it, and an archived chat has no **Pin** item in its menu:
unarchive it first.

A window never loses its own chat. An archived chat that is open in this window, running, or
waiting for an answer stays in its list, with a small archive icon like the pin icon, until you
close it and it is idle. While the rail's search has text, archived chats are searched too and show
the same icon.

An archived chat does not come back by itself when it gets a new message; the way back is
**Unarchive**.

Child chats have no archive of their own: they follow their parent's row.

## Archived chats

Each environment's ⋮ menu has **Archived chats…**. It opens a dialog with that environment's
archived chats, the most recently archived first. Each row shows the title, the agent when it is
not the default one, and **Archived** with how long ago. Three buttons act on a row:

- **Open** moves the window to the chat.
- **Unarchive** puts it back on the rail.
- **Delete** asks first, exactly as the rail's delete does.

The list comes from the app's core, so it is complete however far down the history a chat sits.
**Show more** loads further pages. An environment with none says **No archived chats here.**

## Sort and filter

The button at the end of the search row (**Sort and filter chats**) opens a menu with two groups:

- **Sort by**: **Last activity** (the default, the order the rail always had), **Date created**,
  **Title** (ignoring case, in the language of the app).
- **Show**: **All agents** (the default), **Built-in agent**, **Other agents**.

Pinned chats stay first in each list, whatever the order. The choice applies to every environment
in the rail, and a dot on the button tells you that a non-default choice is on. The chat that is
open (or running) stays in its list even when the filter would leave it out.

The choice is kept in this window's browser storage, like the rail's width. It is not a setting and
is not shared between windows.

A sort other than the last activity needs the whole list: like the search, it asks for every chat
of the environments you have open before it orders them. On a very large history that costs what a
search costs.

## Where it is kept

The archive is a fact about you, not about the chat, so it is kept with the pins in
`~/.ai-bridge/projects.json` under `archivedSessions` (a chat id and the time it was archived), for
every agent. A file the app cannot read means nothing is archived, and the file is never rewritten
until you change something. Deleting a chat drops its archive mark.

## Left out on purpose

- No bulk archive and no "archive everything older than N days".
- No automatic unarchive when an archived chat gets a message.
- No "unread only" or "running only" filter.
