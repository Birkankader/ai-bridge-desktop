# The default plugin pack of the built-in agent

AI Bridge's built-in agent comes with a set of plugins that are ready after installation. Nothing
of them is downloaded when a chat first uses one. The one exception is Serena: its own `uv` installs it
from PyPI when the app starts for the first time after installation (see `serena` under [Components](#components)).

The pack has two halves:

- **What the app compiles in.** Each folder of
  `desktop/crates/ai-bridge-core/src/native/bundled/plugins/<name>/` holds `plugin.json`, its skills,
  `hooks.json`, `mcp.json` and the seed files. `build.rs` generates `$OUT_DIR/bundled_plugins.rs` from
  these folders, so the app always carries them and an update brings new texts.
- **What those plugins run.** `scripts/plugin-pack.sh` (`bash ./scripts/build.sh plugin-pack`) fills
  `desktop/src-tauri/plugin-pack/` and `desktop-build` runs it before `tauri build`. The installer
  puts that folder next to the app (`tauri.bundle.conf.json` `resources`). It holds
  `node_modules/` (`npm ci` of `scripts/plugin-pack/package-lock.json`, no install scripts) and `bin/`
  (uv, ast-grep, and the playwright-cli shims). It also holds `pack.json`, the record of what was
  installed. Node.js and the browser are not in it: the computer's own are used.

The core finds the pack at `AI_BRIDGE_PLUGIN_PACK`, else `plugin-pack` next to the app or one folder up
(for `aib` in `bin/`). A debug build of the app or its helper also looks in
`desktop/src-tauri/plugin-pack`. A test program never does, so no test starts an install. Code:
`native/pack.rs` (runtime, readiness, credentials, Serena's install, Ponytail's level, the test
browsers), `native/plugins/mod.rs` (reading a bundled plugin, its hooks and its servers, the
Settings row), `native/mcp/app_servers.rs` (the servers as MCP connections) and `native/hooks/claude.rs`
(Claude Code's hook payload and answers).

## Components

| id | Source (pinned) | Integration | Platforms | Runtime needs | Starts when | Network / credential | License | Health check |
|---|---|---|---|---|---|---|---|---|
| `ponytail` | DietrichGebert/ponytail @ `ebd8654` (5.3.3) | Rules in the prompt prefix at the level `ponytailMode` (off, lite, full, ultra; default full); skills `ponytail-review`, `ponytail-audit`, `ponytail-debt`, `ponytail-help` | all | none | every built-in chat, once per context | none | MIT | always ready |
| `context-mode` | mksglu/context-mode @ `ab4fdc5` (npm 2.2.4) | MCP server (`ctx_*` tools) plus Claude-shape hooks (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, …) whose `updatedToolOutput` replaces what the model reads of an MCP tool's or `web_fetch`'s result; the app's own `read_file`, `search_files` and `run_command` results are bounded by the app and are not given to them; the ones that only record (a message, a file edit, the start of a chat) are `"async": true` in our `hooks.json`, so no turn waits for them | Windows x64/arm64, Linux | Node.js 24.15.0+ | every built-in chat | none; its data in `~/.ai-bridge/plugin-data/context-mode` | Elastic-2.0 | `server.mjs` and `hook.mjs` in the pack, Node version |
| `serena` | oraios/serena (PyPI `serena-agent==2.1.0`) | MCP server (`serena_*`), LSP backend, a custom context that leaves out the tools the agent already has and Serena's memories | Windows, Linux | the pack's `uv` 0.13.10, Python 3.12 (uv downloads it), Node.js for the TypeScript server | a chat folder with `pom.xml`, `build.gradle(.kts)`, `settings.gradle(.kts)`, `package.json`, `tsconfig.json` or `jsconfig.json` at its top or one folder down | PyPI and the language servers' downloads at the first start only | GPL-3.0-or-later (SolidLSP: MIT) | install record in `plugin-data/serena`, program path |
| `context7` | upstash/context7 @ `1783909` (server 4.0.3, hosted) | MCP over HTTP, `https://mcp.context7.com/mcp` | all | none | every built-in chat | online; optional key (Bearer) in the credential store | MIT | always ready; a failed connection is shown as failed and tried again after 10 minutes |
| `ast-grep` | ast-grep/agent-skill @ `0613dc7`, npm `@ast-grep/cli` 0.51.3 | `ast-grep` on the commands' PATH, skills `ast-grep` and `ast-grep-outline` | Windows, Linux, macOS (npm's platform binary) | the pack's binary | a command or skill uses it | none | MIT | binary in `bin/` |
| `playwright-cli` | microsoft/playwright-cli @ `dc5f4d5`, npm `@playwright/cli` 0.1.25 | `playwright-cli` on the commands' PATH, its skill and references | Windows, Linux | Node.js 20+, Microsoft Edge (or Chrome) of the computer | a command uses it | whatever page it opens | Apache-2.0 | `playwright-cli.js`, Node version, the browser |
| `superpowers` | obra/superpowers @ `22f0b46` | four skills: `systematic-debugging`, `verification-before-completion`, `requesting-code-review`, `receiving-code-review`, rewritten for AI Bridge's tools | all | none | the model reads one | none | MIT | always ready |
| `frontend-design` | anthropics/claude-plugins-official @ `0fbfda5` | skill `frontend-design` | all | none | a UI task | none | Apache-2.0 | always ready |
| `github` | github/github-mcp-server (remote, v2.3.0 when added) | MCP over HTTP, `https://api.githubcopilot.com/mcp/`, toolsets `context,repos,issues,pull_requests,actions` | all | none | every built-in chat once its token is saved | online; a personal access token (required, Bearer) in the credential store | MIT | **waiting** until the token is saved |
| `intellij` | IntelliJ IDEA's built-in MCP server (2025.2+, checked against 2026.2.2's plugin) | MCP over HTTP, `http://127.0.0.1:64342/stream`; the IDE's file, search and terminal tools are left out (the agent has them), its problems, build, run configurations, rename and reformat stay | where IntelliJ IDEA runs | the IDE with its MCP server on | port 64342 answers | local; optional `IJ_MCP_AUTH_TOKEN` header in the credential store | the IDE's | **waiting** until the port answers |

The `git` plugin (four skills) predates the pack and is listed with the others.

Every tool of an app server reaches the model as `mcp_<prefix><tool>` (`mcp_serena_find_symbol`,
`mcp_ctx_execute`, `mcp_context7_query_docs`, `mcp_github_…`, `mcp_intellij_…`), at most 64
characters, with a description that names the plugin. Hooks match a server's tools as Claude Code
does, `mcp__<server name>__<tool>`; that is why Context Mode's server is named
`plugin_context-mode_context-mode`.

## States in Settings

Settings › Plugins & hooks › Plugins shows each of the app's plugins with one state from the core
(`pack::Readiness`). It is never shown as ready while something it needs is missing:

- **ready**: everything it needs is here, nothing of it runs now.
- **active**: one of its servers is connected in a chat right now (`pack::Running`).
- **waiting**: an account or an IDE: a required key that is not saved (GitHub), a port that does not
  answer (IntelliJ). No chat tries the server until then.
- **preparing**: being installed (Serena at the first start); the row asks again every 3 s.
- **missing**: something it needs is not here: the pack, a file of it, Node.js or a new enough
  Node.js, the browser, or a failed install (with uv's reason).
- **unsupported**: not on this operating system.
- **failed**: it was started and failed; the last reason is shown, and a later success clears it.

What the plugin holds (skills, hooks, servers, source, licence, an optional key, Ponytail's level) is
behind one closed line that counts it (`ItemFold`); the state, a required key and errors stay in sight.
A plugin the user installed keeps its hook commands and servers in sight until they are agreed to.

Off (its switch) it has no state and nothing of it is offered. **Check again** looks for Node.js and
the browser again, starts an install that has not run and answers the list. **Install again**
(Serena) removes the install record and installs again. The key field saves on blur into the
credential store (Windows Credential Manager `ai-bridge/plugin/<plugin>/<id>`; elsewhere
`~/.ai-bridge/plugin-data/<plugin>/<id>.key`, mode 0600). The row says only whether a key is saved.

## Lifecycle and what stays the user's

- The app's servers are virtual. They are never written to `native-mcp.json`, have fixed ids
  (`00000000-0000-4000-8001-…` from the plugin and server name) and a revision of the plugin's
  version and definition, so an "allow in every chat" grant holds across chats and an update asks
  again.
- A server starts with the first turn that uses it and is pooled like any other. Turning the plugin off,
  deleting a chat and quitting stop what is running. `retire_removed` drops a server of a plugin
  that went off; deleting a chat closes its test browsers (`playwright-cli … close` per session);
  `stop_all` closes them all.
- Everything a plugin writes is under `~/.ai-bridge/plugin-data/<plugin>/`. Serena's
  `serena_config.yml` and context are written there from the seed, its project folders are kept there
  rather than in the repository (`project_serena_folder_location`), and it trusts no project path.
  Context Mode keeps its index there (`CONTEXT_MODE_DATA_DIR`, `CLAUDE_CONFIG_DIR`). Nothing is
  written to `~/.claude` or to the user's own settings, MCP servers, hooks or skills.
- The one thing that lands in a project is Playwright CLI's own output: as under Claude Code, it saves
  the page snapshots and screenshots it takes in `.playwright-cli/` of the folder the command runs
  in. That is the tool's design and is left as it is; a project adds the folder to its `.gitignore`.
- A folder of the same name in `~/.ai-bridge/plugins/` replaces an app plugin, as it always did.
  Turning one off only adds its name to `appOff` in `native-plugins.json`.
- Ponytail's level is `ponytailMode` in the global `settings.js` only; a project never sets it.

## Updating a version

1. **npm packages** (Context Mode, Playwright CLI, ast-grep): change the exact version in
   `scripts/plugin-pack/package.json`, then run `npm install --package-lock-only --ignore-scripts`
   in `scripts/plugin-pack/` to rewrite the lock with its integrity hashes. Run
   `bash ./scripts/build.sh plugin-pack`. Update `version` and `source.package` in the plugin's
   `plugin.json`, and the `commit` of the repository its skill texts came from. Copy any changed
   skill text from the tagged repository and keep AI Bridge's edits (tool names `mcp_*`, the
   `<plugin>-` skill names).
2. **uv**: change `UV_VERSION` and the SHA-256 of each asset in `scripts/plugin-pack.sh`, from the
   release's `*.sha256` files.
3. **Serena**: change `runtime.python.version` in `serena/plugin.json`. The next start installs it
   (the install record names the version). Check the seed's `ai-bridge.yml` against the new
   version's tool list (`serena tools list` or `serena/resources/config/contexts/`) so no new tool
   duplicates one of the agent's.
4. **Skills only** (Ponytail, Superpowers, frontend-design, the Context7 skill): copy the texts from
   the new commit and update `source.commit` and `version`.
5. **Hosted servers** (Context7, GitHub): nothing to pin. Check the URL and the header names in the
   service's docs, and record the version seen in `plugin.json`.
6. **IntelliJ**: check the port and the endpoint against the IDE's MCP settings (`/stream`, `/sse`)
   and the tool names under Settings › AI › MCP Server › Exposed tools, then update `exclude`.

Then run `bash ./scripts/build.sh desktop-test -p ai-bridge-core --lib -- native::plugins native::pack app_servers`
and check the plugin rows in the app.

## What was checked

On 2026-11-27, on Windows 11 x64 only, against the installer `desktop-build` made, unpacked to a
folder of its own and run with a home that held only seeded user files. Node.js and Edge were the
computer's own, as a user's would be; uv, Serena, ast-grep and Playwright CLI came only from the pack:

- Settings showed each plugin's state: GitHub waiting for a token, IntelliJ waiting for the IDE, and
  the rest ready. Serena installed itself at the first start (Installing, then Ready). The
  off-switch, the Ponytail level and the Serena install held across a restart.
- `aib` (the installed one) read a pack skill, ran `ast-grep` and `playwright-cli` from the pack,
  had Context Mode replace a large output and find it again, called Context7 and Serena's language
  server, and closed its test browser at the end.
- A chat in the app sent the pack's tools and Ponytail's rules once, as a system message, at the
  level set in Settings; side requests had none. Turning Context Mode and Serena off in Settings
  stopped their processes and Serena's language servers within seconds.
- That installer sent Ponytail's skill descriptions, written over several YAML lines, as `>`. The
  fix in `skills.rs` came after it; a debug `aib` against the same home and gateway then sent them
  whole, with Serena's, Context Mode's and Context7's tools in the same request.
- The Settings texts changed after that installer as well (an optional key, Remove only for a saved
  key, the GitHub and IntelliJ waiting texts in both languages); the webview tests cover them, the
  installed app has not shown them yet.
- A wrong GitHub token: the server is left out with the reason and the chat goes on. Offline:
  Context7 is left out after about three seconds and the local tools work.
- The user's own `native-mcp.json`, `native-hooks.json`, skill and project `AGENTS.md` were
  unchanged byte for byte, `settings.js` kept the user's values, and Credential Manager got
  nothing new.

Not checked: Linux and macOS, IntelliJ against a running IDE, GitHub with a real token.

## Not bundled

- **RTK** (Rust Token Killer) rewrites shell commands so their output is shorter. Context Mode already keeps large output out of the
  chat, and two layers rewriting the same output would hide which one changed what the model read.
  Not bundled. Reconsider if Context Mode is turned off by most users.
- **Memory and task tools**: the built-in agent has its own memory (`native-memory.json`,
  `memory/`), plan (`write_plan`) and subtasks, so no plugin was added for them. Serena's memory
  tools are left out for the same reason.
