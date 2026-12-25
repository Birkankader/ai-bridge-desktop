# Settings by subject, and less to read on each page

> The page list below was replaced by [Find things in Settings and the menus](../231-find_things_in_settings/en.md), which has today's pages.

## What's new

**Settings has a page per subject.** Behaviour & permissions had grown into ten screens of boxes: permissions,
command rules, your commands, skills, every agent, team templates, twenty keyboard shortcuts, hooks with their form,
plugins, the chat rows, agent tools and notifications. It is now five pages, and the built-in agent's token usage and
monitor have a page of their own, so Agents & models is about the agent and its connection only.

| Page | What's on it |
|------|--------------|
| **Agents & models** | Default agent for new chats, then one agent at a time: profiles, connection, model capabilities, execution, advanced request options (formatter and web search left for **Tools** in [189](../189-tools_memory_and_devices_pages/en.md), today **Tools & MCP servers**) |
| **Chat** | Response language, send key, file checkpointing, `.gitignore` in the @ list, `fileSuggestion`, history pages, generated chat titles, and the notification sound |
| **Permissions** | Default mode, command sandbox (Windows), computer use and full control, web page tools, and command rules with denied commands |
| **Commands & skills** | Your commands, skills and agents, and an **Open Teams** link to the [Teams page](../133-team_templates/en.md), where team templates are made and edited |
| **Plugins & hooks** | Plugins and hooks |
| **MCP servers** | The MCP server list |
| **Keyboard shortcuts** | Every key the app has, to rebind or reset |
| **Appearance** | Unchanged |
| **Editor & diff** | Unchanged |
| **Usage** | The built-in agent's token usage and its live monitor, whichever agent new chats use |
| **About & diagnostics** | Unchanged |

**Less text on each page.**

- The descriptions at the top of Your commands, Skills, Agents, Hooks and Command rules are two short sentences, in
  every language. What matters for safety stays: a skill never approves anything, hooks run as you outside the
  sandbox and can never approve an action, and a command rule holds only for the shell, project and environment it
  was made in.
- In the Skills and Agents lists each description shows at most two lines; hover over it for the whole text. An
  agent that comes with the app and is read-only says both on one line.
- The Hooks panel shows your hooks first. The form that adds one opens with **Add a hook** and folds again once the
  hook is added.

Nothing about saving changed: every setting keeps its key, its file and its scope, and search finds each one on
the page that now holds it.

## Also fixed: Scroll to bottom no longer lifts the window

Clicking **Scroll to bottom** in a long chat could move the whole window's content up: the composer ended up at the
top, the session rail was cut off at its user menu, and the rest of the window was empty until the app was
reloaded. The button now scrolls only the conversation, and the app's frame can no longer be scrolled by anything
inside it.

## Good to know

- A restored window or an old link still lands somewhere sensible: `/settings/behaviour` opens **Permissions** (its
  first box), `/settings/notifications` opens **Chat & notifications**, and `/settings/chat` and
  `/settings/permissions` are pages again.
- The command palette (Ctrl+K) lists every page, and today every single setting too.
- Messages in a chat that send you to a page now name the new one: a hooks file or a plugin that needs enabling
  points to **Plugins & hooks**, and the command sandbox note points to **Permissions**.
- This replaces the page list of [Every setting has a page you can name](../061-findable_settings/en.md); its
  search, scope tabs and rail navigation work as before.
