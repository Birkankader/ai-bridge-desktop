# Plugins that come with the built-in agent

The built-in agent now comes with a set of plugins that work right after installation. Nothing is
downloaded when a chat first uses one. They are on until you turn them off in
**Settings › Plugins & hooks › Plugins**, where each one says whether it is ready on this computer.

Last updated 2026-11-27.

## What you get

| Plugin | What it does | When it is used |
|---|---|---|
| **Ponytail** | Asks the agent for the smallest change that fully solves the task. Its rules are in every built-in chat once, at the level you pick on its row: Off, Lite, Full (the default) or Ultra. Its review, audit, debt and help skills are in the `/` menu. | Every built-in chat |
| **Context Mode** | Keeps large command output, logs and file contents out of the chat: they are indexed on this computer and the agent searches them. | Every built-in chat, while Node.js 24.15 or later is installed |
| **Serena** | Finds symbols and their references and edits them through language servers. | A folder with a Java (`pom.xml`, Gradle) or JavaScript/TypeScript (`package.json`, `tsconfig.json`, `jsconfig.json`) project |
| **Context7** | Current documentation of libraries and APIs from Context7's online service. Works without a key at a lower limit; you can add a key on its row. | Every built-in chat, while online |
| **ast-grep** | Structural code search and rewrites, and an outline of a file or folder. | When the agent runs `ast-grep` |
| **Playwright CLI** | Opens a web app in a test browser (the computer's own Edge), clicks through it, takes snapshots and screenshots. | When the agent runs `playwright-cli`, while Node.js 20 or later is installed |
| **Superpowers** | Four skills: systematic debugging, checking before saying work is done, asking for a code review and taking one. | When a task calls for them |
| **frontend-design** | A design skill for UI work. Your project's own design system and instructions come first. | UI tasks |
| **GitHub** | Repositories, issues, pull requests and Actions through GitHub's remote MCP server. | Once you save a GitHub personal access token on its row |
| **IntelliJ** | IntelliJ IDEA's own MCP server: the IDE's problems, build, run configurations, rename and reformat. | While IntelliJ IDEA runs with **Settings › Tools › MCP Server** (Settings › AI › MCP Server in newer versions) on |

## What each row tells you

A plugin is never shown as ready when it cannot work. Its row says one of:

- **Ready**: everything it needs is here.
- **Running**: it is in use in a chat now.
- **Waiting**: it needs your account or your IDE. GitHub waits for its token and IntelliJ for the IDE.
- **Installing**: Serena installs itself the first time the app starts after installation. The row
  follows it.
- **Missing a requirement**: something it needs is not on this computer, such as Node.js or a newer
  Node.js, with what to do.
- **Not on this system**: it cannot run on this operating system.
- **Failed to start**: it was started and failed, with the reason. It clears the next time it starts.

Under that a closed line says what else the plugin holds, such as **2 skills · 6 hooks · 1 MCP
server**. Open it for their names, the source and licence, a key the plugin can do without, and
Ponytail's level. What needs you stays in sight: the state, a key it cannot work without, an error.

**Check again** looks for Node.js and the browser again after you install them. **Install again**
reinstalls Serena; it is offered while an install is missing or went wrong. A key you type is saved when you leave the field, in Windows Credential Manager
on Windows. The row only says that a key is saved and never shows it.

## Good to know

- Node.js is not installed by AI Bridge. Without it, Context Mode and Playwright CLI say they are
  missing a requirement, and the rest still work.
- Everything the plugins write stays in `~/.ai-bridge/plugin-data/`. Nothing goes into `~/.claude`,
  your own MCP servers, hooks or skills. Serena keeps its project data there and not in the
  repository.
- The exception is Playwright CLI: like under Claude Code, it saves its page snapshots and screenshots
  in a `.playwright-cli/` folder of your project. Add `.playwright-cli/` to the project's `.gitignore`.
- Turning a plugin off stops its server. Deleting a chat closes the test browsers it opened, and
  quitting the app closes them all.
- A folder of the same name in `~/.ai-bridge/plugins/` replaces one of these, as before.
- Not tested yet: IntelliJ against a running IDE, and GitHub with a real token.

How the pack is built and updated: [PLUGIN_PACK.md](../../desktop/PLUGIN_PACK.md).
