# Chat or Code, pinned chats on top, and panels on the side

Three changes to how a window is laid out.

## Chat or Code

A switch at the top of the session rail: **Chat** | **Code**.

- **Code** is the app as it was: your project folders (environments) and their chats.
- **Chat** is for talking without a project. It is the app's own folder for such chats
  (`AI Bridge Chats` in your home folder), where the built-in agent is told that this is a general
  conversation: it answers, and looks at files or runs commands only when you ask for work that
  needs them. Your code is not in that folder, so it is not touched.

The mode is **where the window is**, not a setting: switching to Chat opens a new chat there, and
switching back to Code returns to the chat you were on in a project (or to your first project).
In Chat mode the rail lists only these chats, under **Chats**; in Code mode it leaves that place
out of the environments.

The switch is new; chats without a folder are not (they were **Chat without a folder** in the
environments' + menu and on the start page, and still are).

## Pinned chats on top

Pinned chats are now together in a **Pinned** group at the top of the rail, above the
environments, whatever project they belong to. Each row shows the chat's title and its folder's
name, and a click opens the chat where it lives (the window moves to that folder). A pinned chat no
longer also appears inside its environment's list.

A pinned row is a chat's row like any other: it shows whether the chat works or waits for you, and
its ⋯ menu (or a right-click) renames, unpins, archives and deletes it or opens it in a new window.
The chats it started are nested under it and open in its folder too.

The rail's search narrows the group by title. When it finds another environment by its name, or by
the name of its folder, that environment's pinned chats stay in the group too, whatever their title.

A chat you pinned **before this version** shows up in the group once you open its environment in
the rail: until then the app does not know which folder it is in. Until then it stays where it
was, first in its environment.

Where each pinned chat is (its folder, its title, its environment) is kept with the pins in
`~/.ai-bridge/projects.json`, under `pinnedSessionPlaces`.

## Panels on the side

The terminal, the file panel, Git and the browser preview are now one **tabbed panel on
the side of the chat** (its inline end), instead of one panel at a time at the foot. What the
conversation changed, the canvas and your notes have joined them there.

- Open it with the panels button in the top bar or Ctrl+J (both open the panel you used last), with
  Ctrl+backtick for the terminal, or by a panel's name in the command palette (Ctrl+K).
- The tabs **Changes**, **Canvas**, **Notes**, **Terminal**, **Files** and **Preview** switch between
  the panels; Git is a view of **Changes** ([since then](../243-project_summary_and_explaining_your_own_change/en.md)). A panel you leave keeps running: a terminal keeps its shells, a
  commit message half written is still there.
- Drag the panel's edge to resize it (320 to 960 px, or the arrow keys on the edge; a double
  click resets it). The chat always keeps at least 360 px.
- In **Files** and in **Changes** under **Git** the list stands above the file or the diff, and beside it once the panel is
  wider than 700 px.
- The button at the end of the tab row **docks the panels at the bottom**, as they were; the
  bottom panel's own header has the button that brings them back to the side. At the bottom they
  are also in the ⋮ menu, one switch each. Each window remembers its own choice and width. Moving
  the dock does not restart a terminal.
- With the **Subtasks** panel open as well, the panel sits beside it.

The **Preview** tab holds the browser preview's controls: the address, Open, Pick element and
Close. Since 2026-11-12 the page itself is shown in this tab too, under those controls, and no
longer in a window of its own ([Browser preview](../113-browser_preview/en.md)).

## Not yet

- Not looked at in the real app window yet.
