# It feels like a desktop app

AI Bridge used to feel like a web page in a frame: the operating system's title
bar sat above the app's own header, Windows scrollbars had arrow buttons, the
browser's keys and menu answered, and the first thing a new user saw was "No
projects available". This release gives the app its own window: one title bar,
the app's own window buttons, a palette that reaches the native frame, one
scrollbar, one logo, and a first screen that says what the product is.

## One title bar

On Windows the window is now frameless and the app header is the title bar. The
empty space in the header and in the rail's top row drags the window, a double
click maximizes or restores it (the app counts the two presses itself: the first
one starts a drag, and Windows keeps the button's release, so the browser never
reports a double click), and the minimize, maximize and close buttons are
drawn by the app at the inline end of the window, 46 pixels wide and the full
height of the bar, as Windows draws them. They follow the layout direction the
way Windows mirrors its own caption buttons: on the right in left-to-right, and
in right-to-left the row is mirrored with close at the far left. They have
accessible names, tooltips, a visible keyboard focus ring, and the close button
turns red on hover. The maximize button follows the real window state, including
a snap or the keyboard shortcut. They appear on every window: the chat, Settings,
the project screen and the review window.

Linux and macOS keep their own title bars: the app asks the core what kind of
frame it has instead of guessing from the user agent, and draws no controls
there. The window title is still set for the taskbar and Alt+Tab, and windows
still come back at the same place and size after a restart.

A window is now opened hidden and shown once its page has painted, so starting
or restoring a window no longer flashes a white frame. If a page never gets
that far, the window is shown after five seconds anyway.

## The theme reaches the window

The window's native frame and its background colour follow the UI theme, at
start and whenever the theme changes, including a change of the operating
system's dark mode. Native dialogs and menus match the app, and a resize shows
the page's own colour in its empty edge rather than white.

## One scrollbar

Every scrollable part of the app now takes the same thin, arrowless scrollbar,
in light and dark. The old per-panel copies are gone. The one place that must
hide its bar, the message navigator, still does.

## The WebView stops behaving like a browser

In a release build, the browser's keys do nothing: reload, view source, find,
save, history, downloads, open, the DevTools shortcuts, the page function keys
and the browser's zoom. The app's own zoom (Ctrl/Cmd with plus, minus, zero and
the wheel) and its own shortcuts (the composer panels on Ctrl+P and
Ctrl+Shift+P) keep working. Editing keys (cut, copy, paste, undo and select all)
are never taken away.

Mouse clicks no longer leave a browser focus ring; the ring belongs to the
keyboard. Chrome text — the rail, headers, buttons, menus and labels — is not
selectable, while the transcript, code, diffs, the review sheet and every input
stay selectable. Images and links do not start a browser drag, and a file
dropped on the window never navigates it. The browser's own context menu is
never shown in a release build.

## One logo

The app icon's arched AB monogram, graphite on ivory, is the product's mark. It
is the one drawing everywhere the app shows a logo, including the top of the
rail, instead of the mint tile the Odak boards used.

## The operating system tells you when the app needs you

While a turn runs, the window shows an indeterminate progress bar in the
taskbar, cleared when the turn stops. A run in a window that is not in front
asks for attention when it starts waiting for an approval or when it finishes,
and the flash stops as soon as you come back. A notification is still sent in
the same moments, and it is never sent twice.

**Reveal in Explorer** (Finder on macOS, the file manager on Linux) is available
wherever a file path appears: on a path chip, a link to a file, or a tool row
for a file. The core checks that the path is inside the project or is an
absolute path the transcript already shows, and hands it to the operating
system as one argument.

**Not in this release, by decision:** there is no system tray (Cursor has none),
no Windows jump list and no deep links (they would need a new plugin, and a URL
scheme is a public contract), and no native Windows menu bar (the app has its
own menus and command palette).

## Context menus

Right-click now offers what each place can actually do. In the transcript it is
Copy, Quote in reply, Copy code block, Copy message, Select all and Select
message; on a file path or a tool row with a file it is Open file, Reveal in
Explorer and Copy path. A chat in the rail has Open in new window, Pin chat,
Archive, Copy title, Rename chat and Delete chat. The composer has Cut, Copy,
Paste and Select all, which work in the WebView. An action that cannot apply is
not shown.

## First run

With no projects, the app no longer shows "No projects available". It shows the
product's mark and name, one sentence about what it does, and a primary **Open a
folder…** action. When the built-in agent has no connection yet, a second step
explains it, and **Set up the agent** asks for the key and the model right there.
It is one screen: no tutorial and no carousel. Settings and the user menu still
work from here; what needs a conversation is not in the menu until one is open.

## Defaults for a clean install

The built-in agent is now the default runtime for a **clean install** (no
`settings.js`); Claude Code, OpenCode and DeepSeek stay available as adapters.
Until [New defaults](../127-new_defaults/en.md) an existing `settings.js` written before the `harness` key existed
behaved as Claude Code; it now means the built-in agent too. A settings file
that names a harness keeps it. A chat that already recorded its runtime keeps it, and a
transcript with no harness stays Claude Code. When the built-in agent has no
connection, the welcome and first-run screens offer to set it up. Low resource
mode is off by default, and the root font size was 14 pixels rather than 13 (a
new install starts at **Small**, 12 pixels, today). A saved setting is never
rewritten: only a missing key takes the new default.

## Smaller fixes

- Every window's title bar is one 44px row, drawn outside the scrolling page: in
  Settings the scrollbar no longer runs through it, the window buttons sit at
  exactly the same place as on the chat screen, the page title is vertically
  centred, and the settings pages no longer show a horizontal scrollbar along
  the bottom. The rail's top row lines up with the bar.
- A tool step that was running when the app last quit reads "Run node test.js ·
  Did not finish" instead of claiming it is still running. A plan left
  unfinished by an ended run no longer keeps its compact line above the
  composer; the plan in the transcript stays.
- Claude tool rows use the same status-aware verbs as the built-in agent's rows
  (Running … while it runs, Ran … when it did, Run … when it failed).
- With the rail hidden, the Settings page's toggle is at the inline start, as on
  every other page.
- The top bar stays usable at the minimum window size and in right-to-left
  layouts; a long session title truncates with its full text in a tooltip.
- A running tool step no longer ends with a second "Running"; a step waiting for
  approval reads "Run node test.js … Waiting for approval" instead of claiming
  it has started.
- A lone tool step is as wide as the same step inside a group card.
- The file-checkpoint dialog's test no longer mistakes its "Recorded turns"
  heading for a row's status word.

## Not in this release

The app keeps windows and the session rail; it does not add tabs.
