# Seven settings pages, named for what they change, and a search that finds every row

> The page list below was replaced by [Settings by subject](../138-settings_by_subject/en.md): Behaviour & permissions is now
> Chat, Permissions, Commands & skills, Plugins & hooks and Keyboard shortcuts, and token usage and the monitor are on
> Usage. The search, the scope tabs and the rail work as described here.

## What's new

**Settings has six pages instead of ten.** Pages that only made sense as a filing cabinet were merged: the
permissions, chat, tool and notification rows now share **Behaviour & permissions**, and Claude Code joined the
other agents on **Agents & models**, one agent at a time. The rail on the left of the app is the settings navigation while a page is
open, so there is no second sidebar and nothing looks like a dialog.

## Details

### Seven pages

| Page | What's on it |
|------|--------------|
| **Agents & models** | Default agent for new chats, then one agent at a time. AI Bridge: the **AI Bridge connection** (endpoint, API key, model, test connection), **Model capabilities** (context window, images) and **Execution** (command environment, system prompt). Claude Code: availability, default model, model sync, image support, CLI version and path, `CLAUDE_CONFIG_DIR` and the API connection. OpenCode and DeepSeek Harness: availability, location, install or update |
| **Behaviour & permissions** | **Permissions** (default mode, disable bypass), **Chat** (response language, send key, auto-resume, file checkpointing, `.gitignore`, `fileSuggestion`, history pages), **Agent tools** (computer use, web tools) and **Notifications** (sound) |
| **Appearance** | **Language** (interface language, right-to-left), **Theme and text** (theme, density, font size, line spacing, soft wrap, low resource mode) and **Conversation** (message colors, dots, auto-scroll) |
| **Editor & diff** | Open files with, terminal app, and the **Diff View** box |
| **MCP servers** | The MCP server list |
| **About & diagnostics** | **Version** (the running version, check for updates, check on start), **Diagnostics** (environment, developer tools, retained task files), the app's own About text and Privacy |

Every setting is on its page from the start. Since [Advanced settings](../199-advanced_settings/en.md) the rows few
people change are folded into one **Advanced** box at the foot of their page; search still finds them, and opening such
a result opens the box.

### The rail is the settings navigation

- While a settings page is open, the app shell's rail changes its content: **Back to chat** at the top, the
  settings search under it, then the page list. The user menu stays at its foot.
- **Back to chat** returns to the chat the settings were opened from, in one step, whatever page you were on.
- `Ctrl+B` still shows and hides the rail, and a narrow window still turns it into a drawer.
- Opening settings does not stop a chat that is streaming. The session rail stays mounted behind the page, so
  coming back restores the same session and its scroll position.
- The content column has its own header row, as tall as the chat's, showing only the page name.
- **Escape no longer closes Settings.** It still clears the search and closes whatever is open on top (a
  dropdown, a confirmation). `Ctrl+,` opens Settings and, when Settings is already open, takes you back to the
  chat.

### Search finds every setting, and you can change it right there

Type in the settings search in the rail:

- It matches a setting's **name**, its **description**, the **page and box** it sits in, and its **key** —
  `fileSuggestion`, `CLAUDE_CONFIG_DIR` and `lowResourceMode` all work.
- It matches **English and Turkish** words whichever interface language is on, so `bellek` finds Low resource
  mode in English and `theme` finds Tema in Turkish. Accents don't matter: `yogunluk` finds Yoğunluk.
- The setting named after what you typed comes first.
- Each result shows **where it lives** above it, e.g. **Editor & diff › Diff View**, and the setting itself,
  ready to change. Click that line to open its page with the row outlined and its control focused.
- **Esc** clears the search.

### All projects / This project

The scope tabs are called **All projects** and **This project**, and appear only on pages holding at least one
setting that can differ per project. MCP servers and About & diagnostics show none.

## Good to know

- A link or restored window naming an old page still works: `/settings/chat`, `/settings/permissions` and
  `/settings/notifications` open **Behaviour & permissions**, `/settings/claude-code` and `/settings/agents` open **Agents & models**,
  `/settings/advanced` opens **About & diagnostics**, and `/settings/general` opens **Agents & models**.
- Nothing about how a setting is saved changed: switches and dropdowns save as you change them, text boxes when
  you leave them, in the same files as before.
- The setting keys did not change, so existing settings keep loading.
