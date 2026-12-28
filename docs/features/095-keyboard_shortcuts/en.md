# Keyboard shortcuts you can change

Settings › Keyboard shortcuts lists the app's keys.

## Changing a key

Click the key on a row and press the new one. Escape cancels. A row whose key you changed has its own **Reset**, and **Reset all**, there while any key is changed, puts every key back.

These can be changed: command palette, new chat, new window, search chats, the sidebar, settings, find in the chat, the terminal panel, the subtasks, going to the message box, the Changes tab, the panels, the previous and the next chat in the sidebar, the chat that waits for you, the next and the previous tab, closing a tab, sending the terminal selection to the chat, mentioning a file, the message box's commands, switching model, the next model, and stopping and starting a new chat (`/clear`).

Hints on screen, such as the one on the sidebar's search row, follow your choice.

Two keys are set elsewhere and are listed here with a **Change** button that leads to their setting: the key that sends a message (`Enter` or `Ctrl+Enter`) and, on Windows, the one that opens voice control.

## What is refused

The binding stays as it was and the page says why, while it keeps waiting for another key:

- **A key another action holds.** The message names that action.
- **A key with a fixed meaning:** next mode (`Shift+Tab`), stopping the reply and sending (`Alt+Enter`), find next and previous (`F3`, `Shift+F3`), zoom, the review keys and, on Windows, dictating into any program (`Ctrl+Alt+Space`). These are listed read-only under **Fixed keys**, so the list is complete.
- **The editing keys:** `Ctrl+A`, `C`, `V`, `X`, `Y`, `Z`, `Ctrl+Shift+Z`, `Ctrl+Shift+V`, and the file picker's `Alt+S`.
- **A key that would fire while you type.** A binding needs `Ctrl`, `Cmd` or `Alt`, or has to be a function key.

## In a menu

The menus of the message box take the keyboard when they open; the mode, the model and the effort start on the choice that is in use. The arrow keys, `Home` and `End` move, `Enter` chooses, and once you chose or pressed `Escape` the keyboard is back in the message box, so you go on typing. An `Enter` or `Escape` you keep pressed counts once.

An approval or a question that arrives while a menu is open leaves the keyboard in the menu. Once the menu is closed the keyboard goes to it, so the number keys and `Enter` answer right away, unless a message is begun in the box. The same holds when you close the search in the chat.

## Where it is stored

Under `shortcuts` in the global `~/.ai-bridge/settings.js`, and only the keys that differ from the default. The keys are yours rather than a project's, so a project cannot set them and the page has no **This project** tab.

An entry edited by hand that names an unknown action or a key that cannot be bound or is taken is ignored, and that action keeps its default.

## What to keep in mind

**Stop and start a new chat (/clear)** (`Ctrl+Shift+C` by default) asks first while the chat is still working, whichever key you bind to it ([/clear asks before it stops a chat that is still working](../198-clear_asks_first/en.md)).

`Ctrl` and `Cmd` count as one. Inside the terminal panel, keys other than the panel's own go to the shell, so a binding you choose may not answer there.
