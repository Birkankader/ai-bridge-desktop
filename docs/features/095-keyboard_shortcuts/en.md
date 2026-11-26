# Keyboard shortcuts you can change

Settings › Keyboard shortcuts lists the app's keys.

## Changing a key

Click the key on a row and press the new one. Escape cancels. Each row has its own Reset, and Reset all puts every key back.

These can be changed: command palette, new chat, new window, search chats, the session rail, settings, find in the chat, the terminal panel, sending the terminal selection to the chat, mentioning a file, the composer's commands, switching model, the next model and clearing the conversation.

Hints on screen, such as the one on the rail's search row, follow your choice.

## What is refused

The binding stays as it was and the page says why, while it keeps waiting for another key:

- **A key another action holds.** The message names that action.
- **A key with a fixed meaning:** next mode (`Shift+Tab`), find next and previous (`F3`, `Shift+F3`), zoom, and the review keys. These are listed read-only under the others, so the list is complete.
- **The editing keys:** `Ctrl+A`, `C`, `V`, `X`, `Y`, `Z`, `Ctrl+Shift+Z`, `Ctrl+Shift+V`, and the file picker's `Alt+S`.
- **A key that would fire while you type.** A binding needs `Ctrl`, `Cmd` or `Alt`, or has to be a function key.

## Where it is stored

Under `shortcuts` in the global `~/.ai-bridge/settings.js`, and only the keys that differ from the default. The keys are yours rather than a project's, so a project cannot set them, and the panel writes the global value on either settings tab.

An entry edited by hand that names an unknown action or a key that cannot be bound or is taken is ignored, and that action keeps its default.

## What to keep in mind

Clearing the conversation (`Ctrl+Shift+C` by default) asks first while the chat is still working, whichever key you bind to it ([/clear asks before it stops a chat that is still working](../198-clear_asks_first/en.md)).

`Ctrl` and `Cmd` count as one. Inside the terminal panel, keys other than the panel's own go to the shell, so a binding you choose may not answer there.
