# Command palette

Press `Ctrl+K` (`⌘K` on a Mac) anywhere in the app shell, type a few letters and press Enter.

## What it finds

- **Actions:** new chat, new window, search chats, show or hide the session rail, export chat.
- **Settings pages:** Agents & models, Chat, Permissions, Commands & skills, Plugins & hooks, MCP servers, Keyboard shortcuts, Appearance, Editor & diff, Usage, About & diagnostics.
- **Panels:** the terminal, file and Git panels.
- **Modes:** any mode you can switch this chat to.
- **Your commands:** the `/commands` from `~/.ai-bridge/commands` and your skills. A command with `$ARGUMENTS` fills the composer with its name so you can type the argument, as it does from the `/` panel.
- **Chats:** the chats of the current environment. The ten most recent are listed straight away, and the rest appear when you type part of their title.

Panels, modes, the export and your commands answer to the chat screen, so they are not offered on a settings page.

## How it matches

Letters only have to appear in order, so `nwin` finds "New window". Upper and lower case and accents do not count, and `ı` finds `i`. A match at the start of a name or a word comes first.

Arrow keys move, Enter runs, Escape closes, and `Ctrl+K` closes it again. It does not open over another dialog, and inside the terminal panel `Ctrl+K` stays the shell's.

## What changed

`Ctrl+K` used to put the keyboard in the rail's chat search. That search is now `Ctrl+Shift+K` (`⌘⇧K`), and the row in the rail shows its key. Both keys can be changed: see [Keyboard shortcuts you can change](../095-keyboard_shortcuts/en.md).

## What to keep in mind

The palette runs what the app can already do; it has no actions of its own. Chats of other environments are not listed, because the app loads a list of chats only for the environment on screen. Find those in the session rail.
