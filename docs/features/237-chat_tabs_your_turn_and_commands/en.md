# Chat tabs, your turn, and the project's commands

Three things in the top bar for whoever has several chats at work: the open chats as tabs, a button that leads to the chat
that waits for you, and the project's test, build and start commands one click away.

## Tabs

The top bar is a row of tabs, as in a browser. Every chat you open gets one, and the tab of the chat on screen is one with
the page below it.

- A tab carries the tile of its project, as in the sidebar. In its place stands what the chat does: a dot while it waits for
  you, a turning ring while it works. A coloured dot and a bold title say it finished something you have not read.
- **+** after the tabs starts a new chat. **Drag** a tab to put it somewhere else in the row.
- `Ctrl+Tab` and `Ctrl+Shift+Tab` go to the next and the previous tab, and `Ctrl+W` closes the one on screen (in the Terminal
  panel `Ctrl+W` stays the shell's). They can be changed in Settings.
- **Close a tab** with its X, the middle mouse button, or `Delete` while it has the keyboard. The chat is not deleted and
  its work goes on; it stays in the sidebar. **Close other tabs** is in the menu of a right click.
- The tabs that do not fit are behind **+3** at the end of the row. The chat on screen always keeps its tab. In a very narrow
  window, on a phone for example, the title is shown instead.
- Chats of different projects, and chats without a project, stand in one row; point at a tab to see its project. Closing the
  last tab starts a new chat.
- The tabs belong to the window and are there again when you start the app the next time. A window keeps at most 20; then
  the one you looked at longest ago makes room.

## Your turn

While another chat waits for you, for an approval or an answer, **Your turn** stands in the top bar with how many there are.
Click it, or press `Ctrl+Shift+J` on any page, to go to the first of them, the oldest work first; press again for the next. On a Mac,
`Ctrl` is `Cmd`, and the key can be changed in Settings.

A chat on the built-in agent is counted wherever it is open. A chat on Claude Code or another agent says that it waits only
while it is on screen, so it is not counted here.

## Commands

**Commands** lists what this project can run: first the commands you added, then the ones its build files suggest (the
scripts of `package.json` with the project's own package manager, Cargo, Go, .NET, Maven, Gradle and pytest).

1. Click a command. It runs in the project folder, in your own shell, and its output opens in the **Terminal** panel.
2. The button says how it goes: **Tests running**, then **Tests passed** or **Tests failed**. A failure stays until you
   open the menu again.
3. Click a command that still runs to see its output again; it is not started twice. Close its tab in the Terminal panel to
   stop it.

**Add a command…** at the end of the menu keeps one of your own for this project: a name and the line you would type in a
terminal. The same window deletes it. Your commands are kept in `~/.ai-bridge/projects.json`, not in the project.

- Nothing runs by itself: a suggested command is only a line in the menu until you click it. It then runs with your own
  permissions, outside the agent's sandbox, as if you had typed it.
- A chat without a project has no commands.

## The terminals stay

A shell or a command in the Terminal panel now goes on while you are in Settings, on another page or in a chat of another
project, and is there when you come back. Each belongs to the project it was opened in. A window can have 16 of them running
at once. They end when you close their tab or the window.
