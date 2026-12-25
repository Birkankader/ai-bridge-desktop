# Keys for the message box, the panels and the next chat

Five more actions have a key of their own. Like the other keys of the app, each one is listed in Settings › Keyboard shortcuts, where it can be changed or reset, and it is shown wherever the action is offered.

## The new keys

| Action | Key | What it does |
|------|------|------|
| Go to the message box | `Ctrl+L` | Puts the cursor in the chat's message box, from anywhere in the chat |
| Changes tab | `Ctrl+Shift+D` | Opens the side dock on what the conversation changed, or closes it again |
| Show or hide the panels | `Ctrl+J` | Closes the open panel, or opens the one that was open last |
| Previous chat in the sidebar | `Ctrl+PageUp` | Opens the chat above the open one in the session rail |
| Next chat in the sidebar | `Ctrl+PageDown` | Opens the chat below it |

On a Mac, `Ctrl` is `Cmd`.

## Good to know

- The previous and next chat keys follow the rail as you see it: the pinned chats first, then each open environment's chats. With no chat open they start at the first or the last row, and at either end they stay where they are. They open the chat in the same window, though `Ctrl` is held.
- The terminal panel keeps its keys: in a shell `Ctrl+L` clears the screen and `Ctrl+J` is a new line, so none of these five keys is taken from it.
- If you had already given one of these keys to another action, that action is back on its own default key, because one key cannot do two things. Give the new action another key in Settings, then give yours back.

## Where it lives

`webview/src/shortcuts/registry.ts`, the chat page (`pages/ChatPage/index.tsx`) and the session rail (`components/AppShell/SessionRail.tsx`); see also [Keyboard shortcuts you can change](../095-keyboard_shortcuts/en.md).
