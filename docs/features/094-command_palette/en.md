# Command palette

Press `Ctrl+K` (`⌘K` on a Mac) anywhere in the app shell, type a few letters and press Enter.

## What it finds

- **Actions:** new chat, new window, open a folder, search chats, show or hide the sidebar, a new subagent or skill, a chat with one of your teams, voice control (on Windows), what's new in this version, report a bug.
- **Pages:** Settings, Subagents, Skills, Teams, Jira & PRs, Scheduled tasks, the Guide and Office.
- **Settings:** every settings page, and every single setting. The pages are listed straight away, and a setting appears when you type some of its words. Its row says which page it is on, and Enter opens the page at that setting.
- **This chat:** what the chat's ⋮ menu holds (search in the conversation, the exports, Running chats & resources and the rest), its subtasks and its scheduled messages.
- **Panels:** Changes, Canvas, Notes, Terminal, Files, Git and Preview.
- **Modes:** any mode you can switch this chat to.
- **Your commands:** the `/commands` from `~/.ai-bridge/commands` and your skills. A command with `$ARGUMENTS` fills the composer with its name so you can type the argument, as it does from the `/` panel.
- **Chats:** the chats of the current environment. The ten most recent are listed straight away, and the rest appear when you type part of their title.

What belongs to the chat (its menu, the panels, the modes and your commands) is offered only on the chat screen, not on a settings page.

## How it matches

Type it as you would say it. Everyday words find a setting whose name you do not know, Turkish endings do not get in the way, and a name is found in English and in Turkish, whichever language the app is in. Upper and lower case and accents do not count, and `ı` finds `i`. The closest name comes first; when nothing has all your words, the nearest rows are shown and a line says so.

A few letters of a name, in their order, work too: `nwin` finds "New window".

Arrow keys move, Enter runs, Escape closes, and `Ctrl+K` closes it again. It does not open over another dialog, and inside the terminal panel `Ctrl+K` stays the shell's.

## What changed

`Ctrl+K` used to put the keyboard in the rail's chat search. That search is now `Ctrl+Shift+K` (`⌘⇧K`), and the row in the rail shows its key. Both keys can be changed: see [Keyboard shortcuts you can change](../095-keyboard_shortcuts/en.md).

## What to keep in mind

The palette runs what the app can already do; it has no actions of its own. Chats of other environments are not listed, because the app loads a list of chats only for the environment on screen. Find those in the session rail, whose search has **Search all projects**.
