# A roomier layout, in the manner of Claude Desktop

The left side of the window felt cramped: small rows pressed against each other, headings smaller than the chats under
them, and a conversation column wide enough to make replies tiring to follow. This release gives the app more room and a
calmer hierarchy, following the layout of Claude Desktop. It follows Claude Desktop's layout, not its branding: AI Bridge
keeps its own name, mark, colours and fonts.

## What changed

### The session rail

- **Wider.** The rail opens at 288px (it was 264px). You can still drag its edge, or use the arrow keys on it, between
  240px and 400px (it stopped at 360px before), and a width you set is kept. Double-clicking the edge restores 288px.
- **Bigger rows.** Chats and environments are 32px tall with 14px text and more space between them, so the list no longer
  looks like a wall of text. Status dots are larger and easier to see.
- **New chat has its own button.** It is a little taller and carries a round accent button with a plus.
- **A folder icon on each environment.** An environment of several folders keeps its workspace mark. The section label
  ("Environments") is quiet, like "Recents" in Claude Desktop.
- **A softer selected row.** The chat you are in sits on a darker pill instead of a pale one.
- **A roomier user menu and menus.** The row at the foot has a larger avatar, and every menu of the rail has more padding
  and rounder corners.
- **Narrow windows and phones.** The rail is still a drawer; it is now never wider than the screen minus a small margin.

### The top bar

The bar above the conversation takes the colour of the page and has no rule under it. The chat title sits at the start
instead of the middle. Its height, its buttons and the window controls are unchanged.

### The conversation

- A calmer **880px column** (it was 1120px). The messages, the composer and the notices above it share the width so they
  line up.
- **15px replies** (they were 14px), and **rounder message bubbles** for your own messages.

### The composer

A rounder card with a softer edge and shadow, a taller input and rounder buttons inside it.

### The welcome screen

The mark and the app name sit on one line, and the starter suggestions are pill buttons.

### Settings

The settings navigation in the rail uses the same row sizes as the chat list, so the rail does not change density when you
open Settings.

## What did not change

- Every action, menu and shortcut: Ctrl+N, Ctrl+Shift+N, Ctrl+K and Ctrl+B work as before.
- The drawer on narrow windows and paired phones.
- Right-to-left layouts, the light and dark themes, and your colours.
- Your font size, line height and density choices; text still follows them.
