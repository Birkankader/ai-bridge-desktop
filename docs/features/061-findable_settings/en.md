# Every setting has a page you can name, and search finds it

## What's new

**Settings are now split into ten pages named after what they change, and the search box finds every one of them.** Before, most settings shared one long General page with folded sections, and search knew only nine entries, so "where is the terminal setting?" usually ended with someone showing you. Now you can say "Settings → Editor → Terminal App", or just type `terminal`.

## Details

### Ten pages, no folded sections

| Page | What's on it |
|------|--------------|
| **Model** | Default model, keeping the default in sync, models that can't see images, agent harnesses |
| **Chat** | Response language, the send key, auto-resume on usage limit, file checkpointing, `.gitignore` for editor context, `fileSuggestion`, experimental tools, chat history pages |
| **Permissions** | Default input mode, disabling bypass mode |
| **Editor** | Open files with, terminal app, attaching the editor file, focusing the input after Alt+K, and the **Diff View** box |
| **Appearance** | Interface language, theme, density, font size, line spacing, soft wrap, message colors and dots, auto-scroll, right-to-left, how Settings opens |
| **MCP servers** | The MCP server list |
| **Notifications** | Desktop notifications and sound (in a browser) |
| **Claude Code** | `CLAUDE_CONFIG_DIR`, the CLI version and update, CLI path, Node path, the API connection |
| **Advanced** | Low resource mode and the **Debugging** box (debug mode, log level, developer tools) |
| **About** | Version information, license, privacy |

Every setting is on the page from the start; nothing is hidden behind a section you have to unfold.

### Search finds every setting, and you can change it right there

Type in the box under the header:

- It matches a setting's **name**, its **description**, the **page and box** it sits in, and its **key** — `fileSuggestion`, `CLAUDE_CONFIG_DIR` and `lowResourceMode` all work.
- It matches **English and Turkish** words whichever interface language is on, so `günlük` finds Log Level in English and `theme` finds Tema in Turkish. Accents don't matter: `yogunluk` finds Yoğunluk.
- The setting named after what you typed comes first: `model` puts Default Model on top.
- Each result shows **where it lives** above it, e.g. **Advanced › Debugging**, and the setting itself, ready to change. You don't have to leave the results to flip a switch.
- Click the **Advanced › Debugging** line to open that page. The setting is outlined and its control has focus.
- **Esc** clears the search.

### All projects / This project

The scope tabs are now called **All projects** and **This project**, and they appear only on pages where a setting can differ per project. MCP servers, Notifications and About don't show them.

### Tidier rows, and a strip in a narrow panel

- Each row keeps its name and description on the left and its control on the right. In a narrow tool window a switch or a short dropdown stays beside its name; only a wide control, such as a path box, moves below.
- When the panel is narrow, the page list becomes a **strip above the page** that scrolls sideways, instead of a menu behind a button. The page you are on stays in view.

### Where some settings moved

| Setting | Before | Now |
|---------|--------|-----|
| Respect .gitignore for editor context, File checkpointing, `fileSuggestion`, Auto-resume on usage limit | General | **Chat** |
| Interface Language, Enable RTL, Open Settings as | General | **Appearance** |
| Diff View (open automatically, review edits in, open the built-in viewer as) | General / IDE | **Editor** |
| Open files with | CLI | **Editor** |
| Claude Code Version and Update | About | **Claude Code** |
| Developer tools | IDE integration | **Advanced** |

## Good to know

- A link to an old settings page, such as `/settings/cli`, opens the **Model** page. Search for the setting from there.
- Nothing about how a setting is saved changed: switches and dropdowns save as you change them, text boxes when you leave them, in the same files as before.
