# Find things in Settings and the menus

Every new feature brought a row, a page or a menu entry with it, and together they hid each other. Settings had 16 pages, one of them almost four screens long, and typing what you wanted into its search put it first about one time in thirteen. This release does not take a setting away. It puts each one where people look for it, folds what few people change, and makes the search understand what you type.

## Search in your own words

The search in Settings, the command palette (Ctrl+K) and the Guide now share one matcher.

- It takes the words as you type them: any case, without accents, with Turkish endings, in Turkish or English whichever language the app is in. **yazıyı büyüt**, **font büyütme** and **bigger text** all find **Font size**.
- It knows the trouble as well as the name: **kasıyor** finds **Low resource mode**, **her seferinde sormasın** finds **Tool approvals**.
- When no setting has all your words, the nearest ones are listed, and the list says so.
- Ctrl+K finds single settings too, not only pages.
- A page that was renamed is still found by its old name: **Integrations**, **Devices & system**, **About & diagnostics**.
- The Guide lists every match in one list, the best first.

A result opens the page at that setting, opens the box it is folded in, and puts the keyboard on it.

## 14 pages, named for what is on them

Before the pages moved, AI agents playing three kinds of people were shown only the names and asked where they would click for each setting. The names and places below follow their answers.

| Page | What is there | What came or went |
|---|---|---|
| **Agents & models** | The agent for new chats, each agent's connection and models | What only Claude Code uses, its terminal, file checkpointing and `.gitignore` among them, is on Claude Code's own tab |
| **Permissions** | What an agent may do without asking, AI Bridge's own checks, saved rules | The diff of a question came from Editor & diff; computer use went to Computer & remote access |
| **Chat & notifications** | Reply language, sending, sounds, chats at once, how a chat looks | **Chat layout** (it was called Ledger view), **Message dots** and the auto-scroll distance came from Appearance |
| **Tools & MCP servers** | MCP servers, web search, the browser bridge, the formatter | Two pages before |
| **Commands & skills**, **Plugins & hooks**, **Memory**, **Usage** | As before | |
| **Appearance** | Language, theme, text size, density, low resource mode | |
| **Keyboard shortcuts**, **Voice control** | As before | Voice control's three long panels are now single rows |
| **Jira, Bitbucket & Office** | The servers your team uses | Was Integrations; the Office's switches came from Devices & system |
| **Computer & remote access** | Starting with Windows, staying awake, what opens a file, computer use, access from another device, the `aib` command | Was Devices & system |
| **Updates & about** | The version, updates, licence and privacy | Was About & diagnostics |

- **Related settings**, at the foot of a page, are links to settings people often look for there although they are on another page.
- Settings that few people change are in one closed box, **Advanced**, at the end of their page. A line under its name says what is inside.
- The two settings that are known by a key, `CLAUDE_CONFIG_DIR` and `fileSuggestion`, keep it as their name, and the line under it now says in plain words what they are for.
- **This project** shows only what a project can set for itself, with one line that leads back to the rest. It used to show every setting, most of them locked.
- There, a setting the project does not set itself names the value it follows (**Same as all projects: Dark**), and one it does set can go back to following. Before, a switch showed neither, and once set it stayed set.
- An old link, or a window that was left on a page that is gone, opens the page that has its settings now.

## Menus with less in them

| Menu | Before | Now |
|---|---|---|
| **⋮** of a chat | 16 entries without a heading, seven of them the side panel's own tabs | Nine under **This chat**, **Export and import** and **Diagnostics**. The panels are listed only while they are docked at the foot, where they have no tabs |
| Your name, at the foot of the rail | Seven entries, two of them grey on most pages | **Settings**, **Guide**, **What's new in this version** and, in a chat, its subtasks and any scheduled messages that wait. The cog beside your name opens Settings in one click |
| **/** in the message box | Actions such as attaching a file came first; the first `/` command was the tenth row | Your commands and skills come first |
| The filter beside the chat search | Order and agent | **Archived chats…** as well. Archiving a chat says so and offers **Undo** |

- When a chat search finds nothing in this project, **Search all projects** is under the message. The search inside chats goes on past the first thirty with **Show more** and opens a chat at the message it found; of the built-in agent's chats, the ones used last come first.
- Pinned chats have the same row and the same menu as every other chat ([Chat or Code, pinned chats on top](../159-chat_or_code_pinned_chats_and_the_side_panel/en.md)).
- While the list is filtered by agent, a line says so and takes the filter off, and an environment that lists nothing says why ([Archive chats, and sort and filter the rail](../151-chat_archive_and_rail_view/en.md)).
- Pressing the button of an open menu closes it, and the menus of the message box can be used with the arrow keys alone ([Keyboard shortcuts](../095-keyboard_shortcuts/en.md)).
- The subtasks button is at the top of a chat only when the chat has subtasks.
- In a window about 900 pixels wide the rail stays. It becomes a drawer when a panel beside the chat needs the room, and the open panel's tab is always in view.

## One word for one thing

| Before | Now |
|---|---|
| Agents (the helpers) | **Subagents**. An *agent* is what runs your chat |
| Teams, in the rail | **Subagents & skills**, which opens on the subagents. Teams is its third tab |
| Board | **Jira & PRs** |
| Task board | **Subtasks** |
| Resources & tasks | **Running chats & resources** |

## Where it applies

Everywhere the app is drawn, a paired device included. Nothing about saving changed: every setting keeps its key, its file and its scope, and commands typed with **/** keep their names.

For contributors, a test holds the settings to 14 pages, 13 rows in sight and three panels on a page, so a page that grows is split or folded instead of getting longer.

See also [Settings by subject, and less to read on each page](../138-settings_by_subject/en.md) and [Tools, Memory and Devices & system pages in Settings](../189-tools_memory_and_devices_pages/en.md).
