# AGENTS.md

This file provides guidance to AI coding agents when working with code in this repository.

> Everything from `## Project Overview` down is identical to [CLAUDE.md](./CLAUDE.md), the same guide for Claude Code. Change both files together: `diff <(sed -n '/^## Project Overview/,$p' CLAUDE.md) <(sed -n '/^## Project Overview/,$p' AGENTS.md)` must print nothing.

## Definition of the Term "Agent"

In this document, **"Agent"** means a general-purpose AI coding agent that is not tied to any specific tool.
Representative examples include Claude Code (Anthropic), Codex (OpenAI), Gemini CLI (Google), Cline, and others.
This document is written so that it can be used as a reference from any agent tool.

## Project Overview

**AI Bridge** is a desktop app (Tauri 2: a Rust backend and a React WebView in one process) with a built-in coding agent and optional Claude Code, OpenCode and DeepSeek CLI adapters. The built-in runtime connects directly to a configured model gateway and works without an external agent installed, and it is the default runtime for new chats, also under a settings file that names no runtime; a settings file that names one keeps it, and a chat that already recorded a runtime keeps it. The goal is Cursor-style coding UX in an independent app. Application identifier `com.birkankader.ai-bridge.desktop`; the version has one source, `[workspace.package] version` in `desktop/Cargo.toml`.

It is an independent fork of Swttch v0.30.1 (formerly "Claude Code with GUI", `claude-code-gui`). Until the move to the desktop app it was a JetBrains plugin with the plugin ID `com.birkankader.ai-bridge`, and releases up to 0.39 used another plugin ID and the `claude-code-for-acme` data directory. See [COMMUNITY_NOTICE.md](./COMMUNITY_NOTICE.md). The repository is `github.com/Birkankader/ai-bridge-desktop`; older names remain in historical reports ([docs/reports/](./docs/reports/)) and in upstream issue links (`github.com/Swttch/swttch`).

The desktop app is maintained independently in this private repository. The JetBrains plugin and standalone browser sources remain in `Birkankader/ai-bridge`; they are not part of this working tree. The last tree that has their source is commit `e74c71a`: read an old file with `git show e74c71a:<path>`. The shape of the desktop app is decided in [docs/desktop/ARCHITECTURE.md](./docs/desktop/ARCHITECTURE.md), the checklist of what moved is [docs/desktop/PARITY.md](./docs/desktop/PARITY.md), and the Odak design boards are in [docs/desktop/design/](./docs/desktop/design/README.md).

## ★ Core Principles — CLI Equivalence & Independence from Official Support (top priority, must not be violated)

**User decision, 2026-10-28:** a built-in Rust harness using documented model APIs and app-owned tools is the primary independent runtime; existing external-agent adapters remain optional. This supersedes the earlier requirement that the Claude CLI be the only agent runtime. [Native runtime architecture and roadmap](./docs/desktop/NATIVE_RUNTIME.md) records the rationale, delivered capabilities and explicit follow-ups. CLI equivalence and official-command fallbacks below apply to the CLI adapters. Native provider payloads follow the same original-data preservation rule; they are never disguised as Claude events.

This project exists because **the official JetBrains Claude Code plugin is cruder than the official Cursor extension and is not being updated, so we build a better one ourselves** (today as a desktop app). Therefore the following are **the baseline for every feature design**. (New contributors and agents must internalize these before working on any feature.)

1. **CLI equivalence**: "Anything an existing user can do in the CLI (`claude ...`) must also be possible in the GUI." When designing a feature, **first ask "Which command does a CLI user run to do this?"**, and make that official command the reference interface.

2. **Independence from official support**: **Do not depend on Claude's official SDK libraries or on undocumented internal protocols.** Depending on them creates a lock-in where "it works in the CLI, but only the GUI is blocked because of policy or a not-yet-released feature", and at that moment the reason this project exists collapses. If we were going to rely on official support, there would have been no reason to start this project in the first place.

3. **Imitate only the UX of reference products**: What we follow from reference products such as Cursor is **the screens and features (UX)**, not **the internal implementation means** used to build them. Example: even if Cursor uses the undocumented internal protocol `control_request{subtype:"mcp_status"}` to query MCP status, we implement that screen with the official `claude mcp list` command.

4. **Communication we control directly is our own asset**: Our direct control of claude over stdin/stdout (`control_request` interrupt/set_model etc., in `desktop/crates/ai-bridge-core/src/cli/` and `chat/`) is **not** a "dependency on the official SDK library" — **it is communication we implemented ourselves**. Improving its completeness is the right thing to do — but **do not depend on undocumented subtypes; use them only as auxiliary optimizations, and always guarantee the official CLI command fallback as the first priority**.

> Stability criterion: **the output contract of official commands that users run directly in the terminal** (e.g. the text output of `claude mcp list`) > **undocumented inter-program internal protocols**. Even if the latter looks more convenient because it is more "structured", the former takes precedence, both for stability and for our philosophy.

### Recorded Exceptions

A principle is a principle, not an inviolable law. It may be violated only in special cases that fall under one of the following, and in that case you must **obtain the user's direct decision and record the rationale for that decision in a document.**

- When it is unavoidable because there is no other alternative
- When the exception's approach yields an overwhelmingly greater benefit than the approach that keeps the principle (a human makes that judgment)
- When the exception's approach is the most fundamentally correct way to implement the feature, compared with the approach that keeps the principle

The procedure is described in [docs/principle-exceptions/README.md](./docs/principle-exceptions/README.md).

The exceptions recorded so far are:

- [Use the undocumented `control_request{subtype:"mcp_status"}` to query the MCP server list](./docs/principle-exceptions/363-mcp-status-control-request.md) — violates items 2 and 3 above. Adopted on the condition that the official `claude mcp list` path is always kept alive as a fallback ([#363](https://github.com/Swttch/swttch/issues/363))
- [Implement rewind and fork with CLI flags that are not listed in `--help`](./docs/principle-exceptions/356-rewind-and-fork-hidden-cli-flags.md) — violates item 2 above. There is no alternative, because `/rewind` does not support non-interactive mode. Since there is no fallback, if the flags disappear, do not try to revive the feature — hide the menu instead ([#356](https://github.com/Swttch/swttch/issues/356))
- [Read the model and command lists from the undocumented `control_request{subtype:"initialize"}`](./docs/principle-exceptions/25-initialize-control-request.md) — violates item 2 above. There is no alternative: no CLI command lists models or commands for a program. If it stops working the pickers show empty lists while chat keeps working; there is no made-up catalogue ([#25](https://github.com/Swttch/swttch/pull/25))
- [Run `/reload-plugins` and `/btw` through the undocumented `reload_plugins` and `side_question` control requests](./docs/principle-exceptions/270-reload-plugins-side-question-control-requests.md) — violates item 2 above. There is no alternative, because the CLI refuses both commands over stream-json. When the request cannot be delivered the command still goes out as text, so the CLI's own refusal is shown ([#270](https://github.com/Swttch/swttch/issues/270))

## Architecture

One process, three layers (the full picture is [docs/desktop/ARCHITECTURE.md](./docs/desktop/ARCHITECTURE.md) §1–§3):

1. **Rust core (`ai-bridge-core`, the only backend)** - Runs the built-in model/tool loop and optional CLI adapters, session/settings/file I/O, MCP, and the router that turns a `MessageType` into a handler. No Tauri dependency, so it is unit-tested without a window.
2. **WebView UI (`webview/`)** - Chat/session/diff card UI, a faithful implementation of the Cursor UX. It talks to the core over Tauri IPC: one command, `ipc_message`, carries every request, and one event, `ipc-push`, carries every response and push (`TauriConnector`). A window has no server, port, pairing code or auth token. The one server another device can reach is **access from another device**, off until the user turns it on in Settings; with it on, the app crate also serves the same page over HTTP and carries the same envelopes to the same router over one WebSocket per page (`desktop/src-tauri/src/remote`, `RemoteConnector`), for a device that has exchanged a one-time pairing code for a key. With it off the app still opens a port of its own in two cases, each on `127.0.0.1` only, on a random port: the Claude image-compatibility proxy (`ai-bridge-core/src/image_proxy`), from the first Claude Code launch of a model listed in `chatCompletionsImageModels` until the app quits, and the OAuth redirect listener while a native MCP or provider sign-in waits for its redirect (`native/mcp/oauth.rs`).
3. **Host (per-environment adapter)** - `trait Host` in the core, implemented by `DesktopHost` in the app crate (`desktop/src-tauri`): windows, dialogs, notifications, the OS opener, file watching, the updater.

| Path | What lives there |
|------|------|
| `desktop/crates/ai-bridge-core/` | The core: protocol, router, `Host` trait, CLI driver, sessions, settings, MCP, files, review, scheduler, workspaces, logging handlers |
| `desktop/src-tauri/` | The app crate: IPC commands, the transport for a paired device (`src/remote`), `DesktopHost`, windows and their restore, single instance, `desktop.log`, the updater plugin, `tauri.conf.json` |
| `desktop/crates/ai-bridge-agent-tools/` | The helper program `ai-bridge-agent-tools` (computer-use and web MCP servers, the ACP bridge, and `run`: the built-in agent from a console with the options of `claude -p`, or with `--simulate` a scripted provider for many turns and faults, never reachable from the app), and the launcher `aib` that runs `run`; bundled by `desktop-build`, the helper as a Tauri sidecar and `aib` as the install folder's `bin/aib.exe`, the one folder Settings puts on the user's PATH |
| `webview/` | The React UI, built by Vite into Tauri's `frontendDist`; shared names and types in `webview/src/shared/` |
| `scripts/` | `build.sh` (the only entry point), `release-desktop.sh`, `resolve-python.sh`, `test/` |
| `docs/` | Documentation; `docs/desktop/` is the design of the desktop app |
| `ignore/` | Local-only files (not tracked by git), including the plan file |

## Implementation Criteria

When implementation options diverge, Cursor UX is the primary criterion. Priority: Cursor UX > the operating system's conventions

## Technical Constraints

- The WebView is the operating system's web view (WebView2 on Windows, WebKit on macOS and Linux), driven by Tauri. No UI is built from native widgets; the exceptions are the operating system's own dialogs (file pickers, notifications)
- The built-in `native` agent runtime runs in Rust and uses an explicitly configured model protocol. Optional CLI adapters run as separate supervised processes; no external agent is linked into the app or required for native chats
- Event-driven, streaming-first design

## One-Process Architecture

A window always communicates with the Rust core over Tauri IPC, in the same process. There is one environment where the real product runs: the desktop app. (The browser mode and the JetBrains mode are retired; a page opened in a plain browser has no host to talk to and shows a notice.)

A page the app itself serves to a paired device is the one exception, and it changes where the page is drawn, not where anything runs: it talks to the same core in the same process, over a WebSocket instead of IPC, and adds no business logic. It is off by default and no socket exists until the user turns it on (Settings › About & diagnostics › Access from another device). It binds `127.0.0.1` unless the user picks another address, and refuses `0.0.0.0` and `::` outright. Every request must name this machine in `Host`, and a pairing or a socket must come from this page's `Origin`. A key is shown once, kept as a hash, sent in a header or the subprotocol list and never in a URL. It is plain HTTP on purpose, with a warning, and a private network such as Tailscale is the advice ([why](./docs/features/116-access_from_another_device/en.md)). What would open on the computer's desktop unseen (window controls, dialogs, the OS opener) and managing this access are refused from a device by `MessageType` (`ai_bridge_core::remote::refusal`, and a test fails when a handler that reaches the Host is neither listed nor named there); approval cards work. A socket that drops never disconnects its connection, so a phone going to sleep does not end a turn: the connection stays parked and subscribed until no turn runs behind it.

### Division of Labour

- **The Rust core is the only backend**: All business logic (sessions, settings, Claude CLI, file I/O) is handled in `ai-bridge-core`
- **The Host is an adapter**: Only features that must differ per environment (windows, dialogs, notifications, file watching, the updater) are abstracted behind the `Host` trait
- **The app crate is thin**: It owns the IPC transport, the windows, the single-instance rule and `DesktopHost`. The WebView does not call operating-system APIs; it sends a message, and when the core needs the environment it calls the Host

### ★ The Host Trait Is the Only Two-Way Path Between Environment and Core (must not be violated)

(While the plugin existed this section was "The Bridge Is the Only Two-Way Path Between Environment and Backend", and some code comments still cite that title. `trait Host` is the Bridge, renamed.)

The Host is the mechanism that **mediates between the runtime environment and the core by normalizing the formats of both sides**. The core never touches the windowing system, the OS opener, a dialog, a notification or the updater directly: it asks `trait Host` (`desktop/crates/ai-bridge-core/src/host.rs`). The two sides do not know each other directly and talk only through it. `DesktopHost` (`desktop/src-tauri/src/host.rs`) implements it for Tauri, and a recording fake (`ai-bridge-core::testing::RecordingHost`) implements it in tests.

**Direction is not part of the Host's definition. Everything the core does to the environment, and everything the environment tells the core, passes through the Host**, with the one exception below: file watches the core makes itself.

| Direction | Rule |
|------|------|
| Environment → Core | **The only path** by which the environment (the window system, the updater, a file a review watches) delivers anything to the core **is the Host** (for example `watch_file`'s callback), except the core's own file watches below |
| Core → Environment | **The only way** the core controls the environment **is the Host** |

**The exception: the core's own file watches.** The core takes file-system events from the OS directly (the `notify` crate), not through the Host, for files it watches for itself: the settings files (`settings/watcher.rs`: `~/.ai-bridge/settings.js`, the Claude settings files and a project's), the Claude CLI's `.claude.json` for a change of account (`account_watch`), and a background task's output file (`background/watcher.rs`). `DesktopHost::watch_file` is built on the core's `files::watch` too. These are the same in every environment the core runs in; a watch that another environment would have to deliver differently belongs on the Host.

(The WebView's own messages are not the environment: they are the product's protocol and reach the core through the IPC transport and the router.)

#### Every Host Implements the Same Capabilities

The capabilities declared in the `Host` trait must be **achieved by every implementation, without exception**. A host opting out with "this environment can't do that" is a violation of the principle. Finding **by what means that capability can be achieved** in that environment is the job of the Host implementation, so the core **does not need to know which environment it is attached to**.

> **Why this principle was created**: In #359, file change detection was wired directly into the JetBrains path only, and was not added to the Bridge interface. As a result, **the feature was entirely missing for standalone users**, and nobody noticed until it was reviewed in the browser. Had it been put on the interface, `BrowserBridge` could not have gotten away without implementing it — the interface is a mechanism that exposes missing pieces, and we did not use it.

**Only genuine no-ops stay no-ops.** Something whose very concept exists only in another environment (the Host's `refresh_files`, `notify_review_base_changed` and `redraw_review`: the desktop has no editor buffers and no host-drawn review) is correctly a no-op. In contrast, **a capability that is meaningful in every environment, such as "knowing that a file changed" (`watch_file`), cannot be left as a no-op.** Deciding question: *"Does a user of that environment lose out if this capability is missing?"* If so, it is not a no-op — it is unimplemented. The update methods (`updates_configured`, `check_update`, `download_update`, `install_update`) default to "not configured": that is the answer of a host without an updater, and it is the one thing they may not do differently. The `aib` methods (`aib_command`, `install_aib_command`, `uninstall_aib_command`) likewise default to "this build has none", the answer of a host with no installed app; `DesktopHost` implements them (a test pins it).

### No Code Duplication

Since the Rust core is the only backend, business logic is written once, in `ai-bridge-core`. Do not implement business logic in the app crate (`desktop/src-tauri`) or in the WebView: the app crate maps the core's `Host` calls onto Tauri, and the WebView filters, sorts and formats what the core sends.

## Original Data Preservation Principle

Original data structures from every provider and CLI (JSONL entries, model response frames, session metadata, etc.) must **keep the structure of each entry, unedited, all the way to the WebView end**. Native `ENGINE_EVENT` owns presentation/lifecycle fields and preserves complete provider JSON separately under `provider.raw`; `CLI_EVENT` and existing histories keep their formats.

> **Why this principle was created**: The backend **repeatedly tended to edit what it forwarded down to only what was needed**, picking out the useful fields that Claude Code streams to us on the grounds that "the UI only needs this much right now". As a result, it later cost us effort to re-learn and trust the original structure. The core of this principle is therefore **"Do not edit data structures in the backend; send them to the frontend as they are."** It is enforced and will continue to be upheld.

### Rules

1. **No renaming of keys/values**: Do not rename original field names in intermediate layers. (e.g. `title` → ~~`firstPrompt`~~, `createdAt` → ~~`created`~~)
2. **No editing of entry structure**: The intermediate forwarding layer (the Rust core) must not edit the structure of individual entries or pick out fields and drop the rest. Edits that send only a subset of the original fields "because they aren't needed right now" are exactly what this principle targets.
3. **No information loss**: Do not remove fields from the forwarding path, even if the current UI does not use them. Preserve their potential for future use.
4. **Data type conversion is allowed**: Type mapping between languages (e.g. JSON → a Rust value → JSON) is allowed, but key names and structure must not change in the process. Payloads that come from the CLI are carried as `serde_json::Value`, never re-modelled into structs that drop fields.

### Exception for Range Splitting (Pagination / Views)

For performance, it is allowed to **send data in split ranges instead of all at once (pagination), or to send only the current conversation chain (active-chain filter)**. What this principle forbids is *editing or distorting the structure*, not *splitting the amount (range)*. However, all of the following must be satisfied.

1. **Per-entry structure stays intact**: Even when sent in parts, each entry that is forwarded keeps its original structure unedited (rules 1–4 above apply to individual entries as they are). Cutting a range is different from editing the inside of an entry.
2. **Guaranteed complete access with nothing missing**: Partial delivery means "not sent right now", not "can never be seen". When the frontend requests it, it must be able to receive the remaining range with nothing missing (e.g. the full history can be reached via "show earlier messages"; with pagination off, everything is loaded).
3. **Decision criterion**: "Leave the structure as it is, and deliver enough that everything is accessible with nothing missing" — then the compromise is justified. Conversely, "this field/entry isn't used, so strip it out of the structure entirely before sending" is still a violation.

### Rationale

- The project does not yet make full use of Claude Code's original data. If an intermediate layer edits the information, it later causes unnecessary cost to re-learn the original structure.
- **Looking at the data in any layer, you must be able to tell "what the Claude Code original looks like", and you must be able to trust that content.**

### Scope

| Layer | Role | Allowed | Not allowed |
|------|------|-------------|---------------|
| Rust core (`ai-bridge-core`) | Forward the original | Type conversion, serialization, range splitting (pagination) / narrowing to the current conversation view — provided entry structure is preserved + complete access is guaranteed | Field renaming, editing entry structure, omissions that make data inaccessible |
| WebView (React) | Final consumer | Filtering, sorting, processing for display | — |

## Consistent Naming Principle

Names that refer to the same purpose and the same action use **the same word** consistently, regardless of layer and language.

### Rules

1. **One word per action.** Use the same verb everywhere for the same operation — method names, IPC message types, variable names, handler names, and so on. When reading along a pipeline, a change of word leads readers to mistake it for a different operation. (e.g. ~~`create()` → `NEW_SESSION`~~ → `create()` → `CREATE_SESSION`)
2. **Different words for different actions.** Operations with different meanings, such as "reset the session in the current window" and "open a new window", must not share the same name.
3. **Use clear verbs.** Use CRUD verbs (`create`, `get`, `update`, `delete`) or clear action verbs (`load`, `clear`, `open`, `stop`). Avoid ambiguous words such as `new` and `change`.

### IPC Message Types Use the `MessageType` Enum (Single Source)

Every IPC message `type` passed between webview↔core uses the `MessageType` enum instead of plain string literals.

- **Where it is defined**: `webview/src/shared/message-type.ts` is the single source, and there is no other copy. The Rust enum `MessageType` (`desktop/crates/ai-bridge-core/src/protocol/`) is generated from that file at build time by `desktop/crates/ai-bridge-core/build.rs`, which fails the build when a member's value differs from its name or a name appears twice; a Rust test compares the generated enum with the file member for member. The webview imports from `@/shared`. See `webview/src/shared/CLAUDE.md`.
- **Member name = string value**: `MessageType.GET_SETTINGS === 'GET_SETTINGS'`, and `MessageType::GET_SETTINGS` in Rust. The wire format and the code read the same and can be grepped the same way. This is the mechanism that enforces the "one word per action" principle above at the IPC boundary.
- **Forbidden**: plain strings such as `send('GET_SETTINGS')` (and `"GET_SETTINGS"` in the core's production code). Always use `send(MessageType.GET_SETTINGS)`.
- **When adding a new message type**: add a member to `message-type.ts` and document **the meaning of each value in an English comment** (direction: inbound webview→host / outbound host→webview / fire-and-forget / logging channel); then register a handler for it in `desktop/crates/ai-bridge-core/src/handlers/` (or none, for a push the core only sends). Nothing else needs to be copied.
- **Scope**: everywhere a message `type` is used — `bridge.request`/`send`/`subscribe`/`waitFor`, the router's `register(MessageType::X, …)`, pushes, logging channels (`LOG_BATCH`), etc. However, sub-classifications inside the `payload` that are not the message envelope (`type`) (e.g. `CLI_ERROR` in a CLI_EVENT payload) are out of scope.

## User Data Directory (`~/.ai-bridge`) — Do Not Rename

User data is stored in `~/.ai-bridge` (the home directory plus `.ai-bridge`, `Paths::data_dir` in `desktop/crates/ai-bridge-core/src/paths.rs`; there is no override variable) and per project in `<project>/.ai-bridge/settings.json`. **These are not our files; they are the user's assets.**

| Path | Contents |
|------|------|
| `settings.js` | Global settings |
| `accounts.json`, `accounts/<id>.json` | Saved Claude accounts of plugin-era releases (credential snapshots, permission `600`). The legacy import copies them; the desktop app does not use them |
| `projects.json`, `workspaces.json`, `scheduled-messages.json`, `conversation-annotations.json` | Project list (pins, aliases, `addedProjects` the user opened by hand, `hiddenPaths` the user took off the list) and chat marks (`pinnedSessions`, `seenSessions`, `seenSince`, `archivedSessions`: the chats the user archived and when; never written into a transcript or journal), workspaces (a main project plus linked projects, and which sessions belong to them; `includesProjectChats` on a workspace a folder became), scheduled messages (one-off or repeating hourly, daily, on weekdays or weekly in a time zone, with their last run, pause and failure count, the chat's `workingDir` and `inputMode`, and while a run is being sent its `delivery`: the run and the message id it goes out with, so the core sends it once), message bookmarks and notes |
| `desktop-state.json` | The windows that were open when the app last quit (`version`, and per window its page `route`, `x`, `y`, `width`, `height` in physical pixels and `maximized`), brought back at the next start. Never a review window. A file the app cannot read is kept as `desktop-state.json.bad` and the app starts with one window |
| `profile.json` | Per-install pseudonymous id from older releases. Nothing reads or writes it now; it stays like the rest |
| `harnesses/`, `harness-sessions/` | Installed ACP harnesses and their conversations |
| `native-mcp.json`, `native-mcp-grants.json`, `native-mcp-oauth.json` | Global-only native MCP configuration and exact launch grants (each the HMAC of the server's id and authority under the install's grant key, so a grant written by anything else starts nothing); OAuth tokens bound to one server revision and endpoints, never rendered or exported: on Windows in Credential Manager under `ai-bridge/native-mcp-oauth/<server>/<generation>/<part>` with only where to find them in the file (a login an older release left in the file keeps working and moves at the next save), elsewhere in the file (mode 0600 on Unix); save is inert, Enable authorizes launch only; never read project/Claude config or copy into project settings |
| `native-permission-rules.json` | Global-only command rules and tool approval choices the user made: `rules` (allow prefixes from a command's approval card: shell, prefix, workspace roots and environment digest), `deny` (id and prefix, added in Settings, bound to no shell or project; refuse the command before any card, in full-access mode too), `tools` (per tool group: `ask`, `chat` or `always`; absent means the default card) and `grants` (exact MCP tool, MCP resource, web host or web-search setup approved "in every chat", each re-asked when its identity changes; never used by a delegated child), written atomically and listed/deletable in Settings › Permissions. Never read from a project; a file that cannot be read means no rules, default modes, no saved grants and a notice, never a relaxed policy |
| `native-system-prompt.md` | Global-only text the user edited in Settings › Agents & models › System prompt; it replaces the compiled-in policy message of the built-in agent on every model request. A missing file means the default; a file that cannot be read, is empty or is over 64 KiB means the default with a notice and is never rewritten until the user saves. Saving the default's own text or Restore default removes the file. Never read from a project |
| `native-memory.json` | Global-only memory of the built-in agent (`schemaVersion` 1, `enabled`, `entries`: `key`, `text`, `createdAt`, `updatedAt`, `source` `settings` or `chat`, `sessionId` for `chat`), set in Settings › Commands & skills › Memory or by the agent's `set_memory`/`delete_memory`, each of which shows an approval card that no mode, grant or rule skips. A missing file means off; while on, the entries go into a built-in chat's prompt prefix. A file that cannot be read or is not valid means off with a notice and is never rewritten until the user changes memory, which first keeps the old bytes as `native-memory.json.bad`. Never read from a project and never written to `~/.claude` |
| `remote-access.json` | Access from another device: `enabled` (absent means off), `address`, `port`, `hostName`, and the paired `devices` (`id`, `name`, `hash`: the SHA-256 of the key, never the key; `createdAt`, `lastUsedAt`). Written atomically (mode 0600 on Unix). A file that cannot be read means off with a notice and is never rewritten until the user changes something. The pairing code lives only in memory. Never read from a project |
| `native-web-search.json` | Global-only web search choices: `provider` (`serper`, `exa`, `tavily`, `searxng` or `off`) and, only when not the default, `fallback`, `scraper` (`builtin`, `firecrawl`, `tavily`, `serper`, `off`), `reranker` (`local`, `jina`, `cohere`, `off`) and `searxngUrl`; on a host with no credential store also the per-service keys under `keys` (mode 0600 on Unix). A missing file means Exa, no fallback, the built-in page reader and the local ranker; a file that cannot be read or names an unknown value means off with a notice and is never rewritten until the user chooses. Credentials otherwise live under `ai-bridge/web-search/<service>`, and each is sent only to its own service |
| `native-hooks.json`, `native-hooks-grant.json` | Global-only command hooks in Claude Code's shape (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`; `command` handlers only) and the SHA-256 of the exact bytes the user enabled with its HMAC under the install's grant key. A hook runs only while that digest matches and the signature holds, so a file edited outside Settings, or a grant written by anything else, runs nothing; Settings' own Add and Delete move the grant only when it matched before the edit. Never read from a project and never from `~/.claude`; a file that cannot be read or parsed means no hooks and one notice. Hooks run as the user, outside the sandbox |
| `native-provider.json`, `native-sessions/` | Global-only named native provider profiles (endpoint, protocol, model, budgets, reasoning effort, extra `headers` and `extraBody`, an optional `sideModel` and `summariesUseSideModel`, the `promptCacheKey` switch) and the active one; a chat's own model choice is in its session metadata. On Windows the credential is in Windows Credential Manager under `ai-bridge/native-provider/<profile id>` and the file holds none; elsewhere `apiKey` stays in this file (mode 0600 on Unix), and a key an older release left there keeps working until the user moves it. Also app-owned native journals/metadata/tool output, including owned child sessions and root task receipts, the page index of a long journal (`journal-pages.json`) and the marker of a goal that was working (`goal-working.json`), which brings it back at the next start; a chat's `queue.json` holds the messages waiting in its queue (`waiting`, as the window sent them, and a message whose turn's `turn_started` the disk has not taken yet) and, after a restart, the ones that were waiting then (`held`), which come back in the queue bar and are sent only when the user chooses (one that cannot be read is kept as `queue.json.bad`); a chat's `plan.md` holds the plan its model saved with `write_plan`; a chat's `merge.json` records its last merge of child results (`merge_task_results`: the merge worktree, what went in, the conflicts left and whether it was brought in); `journal.held.jsonl` holds records a closing journal could not save because the disk refused them, and the next open takes them back when they continue the journal and removes it only once every record in it is in the journal; one that cannot be read, holds a line that cannot be parsed or does not continue the journal is renamed to `journal.held.kept-<hash>.jsonl` (`journal.held.kept-unread-<ms>.jsonl`), never read again and never deleted, with a notice in the chat; a journal an older release wrote with a `seq` used twice is repaired at its next open for writing, those records left out and the old bytes kept as `journal.before-repair-<digest>.jsonl`; a chat's `checkpoints/` holds the file tools' ledger and, for a root inside a Git work tree, per-turn workspace snapshots (`snapshots/`, and private Git object stores under `workspace/` that borrow the repository's objects, never writing to it). Removed with the chat and bounded per chat, oldest pruned; never copy these into project settings. `journal.lock` next to a journal is held by the process writing that chat, so the app and `ai-bridge-agent-tools run` never write one journal at the same time |
| `native-formatter.json` | Global-only optional formatter after an edit (`enabled`, `extensions`, `command`), set in Settings › Agents & models. A missing file means off; a file that cannot be read or is not valid means off with a notice and is never rewritten until the user saves. It runs after a successful file edit through the same sandboxed path as `run_command`, for at most 60 seconds; a failure is a note in the tool result, never a failed edit. Never read from a project |
| `plugins/`, `native-plugins.json` | Plugins the user installed, one folder each (`plugin.json` plus optional `commands/`, `skills/`, `agents/`, `hooks.json`, `mcp.json`), and per plugin the SHA-256 of the exact contents the user enabled, the digest its hooks were allowed for and the MCP servers it added, signed with the install's grant key. A folder that no longer matches is off until enabled again, with one notice; its servers start disabled under the usual launch grant. A broken plugin is left out with a reason; a choices file that cannot be read means every plugin is off and is never rewritten. Global only: a project is never read and nothing in a plugin runs in-process |
| `native-provider-oauth.json` | Sign-ins of native provider profiles that use OAuth with the user's own issuer details, bound to the profile's endpoint and details, never rendered or exported: on Windows the tokens are in Credential Manager under `ai-bridge/native-provider-oauth/<profile>/<generation>/<part>` with only where to find them in the file, elsewhere in the file (mode 0600 on Unix). The issuer details are in `native-provider.json`, which never holds a client secret |
| `grant-key` | The key that signs the user's grants (hooks, plugins, MCP launches), on a host without Windows Credential Manager (mode 0600 on Unix); on Windows it is in Credential Manager under `ai-bridge/grant-key` and this file is absent. A grant it did not sign grants nothing, an older release's included; a key that cannot be read means no grant holds, and it is never replaced |
| `file-suggestion-trust.json` | The projects whose own `fileSuggestion` command the user trusted (`schemaVersion` 1, `trusted`: `project`, `sha256` of the command text, `command`, `trustedAt`). A project's command runs only while its text has that digest; a file that cannot be read trusts nothing and is never rewritten. Never read from a project |
| `native-seen-folders.json` | The folders whose rule files the built-in agent has named once (the first-time notice of a folder). A folder with no rule file is not listed. A file that cannot be read means no notice and is never rewritten |
| `commands/`, `skills/`, `native-skills.json` | The user's own `/commands` (one Markdown file each, `$ARGUMENTS` replaced) and installed skills (one `SKILL.md` per folder, read on demand by the read-only `read_skill` tool, which also reads a skill's own `references/` and `scripts/` files by the name it lists and never runs them; Claude Code's `disable-model-invocation`, `user-invocable` and `argument-hint` keys are honoured, `allowed-tools` is shown and never approves anything; a `/` command on every harness and passed to Claude Code through `claude-plugin/`), plus which skills are turned off. A skill is made, edited, renamed, imported or deleted on the Skills tab too: the editor writes only the keys it owns in `SKILL.md` and keeps every other line, writes atomically, refuses bytes that would not load and a file changed on disk since it was opened, and never follows a link in the folder. Global only: a project is never read, so repository text cannot become a command or a skill the user trusts. The app's own skills are compiled in and written nowhere here; a folder of the same name replaces one |
| `agents/`, `native-agents.json` | The user's own agents (one Markdown file each: frontmatter `description`, optional `tools` allow-list and `read_only`, optional `color` (Claude Code's colour names) and `icon` (an id of `webview/src/shared/identity.ts`; an unknown value is ignored, never a problem), body the instructions), made and edited by hand or on the Agents tab (which writes only the keys it owns, keeps every other line and the line endings, writes atomically, refuses bytes that would not load and a file changed on disk since it was opened, and on a rename also renames the agent in the team templates), offered by name on the built-in agent's `delegate_task`, and which of them are turned off. An allow-list only narrows what a child has; a file grants nothing. Global only: a project is never read. A broken file means that agent is left out, a reason in Settings and one notice per chat; a choice file that cannot be read means no agent and is never rewritten. The app's own agents for GIS work are compiled in, offered after the user's and the plugins' and written nowhere here; a file of the same name replaces one, and turning one off only adds its name to `native-agents.json` |
| `native-team-templates.json` | Global-only team templates of the built-in agent (`schemaVersion` 1, `templates`: `id`, `name`, `description`, `agents`, an optional `maxParallel`, `color` and `icon`, and a `plan` skeleton in the shape of `propose_task_plan` with no step locked, `createdAt`, `updatedAt`), made and edited on the Teams page (steps included) or with Save as team template on a plan card. A template names only enabled agents and grants nothing: picked with the composer's team picker or Start a chat on the Teams page, the message carries it as a snapshot in its `turn_started` record, and the plan it leads to still goes through its card. A missing file means none; a file that cannot be read means none with a notice and is never rewritten until the user saves a template, which first keeps the old bytes as `native-team-templates.json.bad`. Never read from a project |
| `claude-plugin/` | A generated Claude Code plugin holding every enabled skill, the user's and the app's, with their name, description, instructions, the `disable-model-invocation`, `user-invocable` and `argument-hint` keys and their `references/` and `scripts/` files, never `allowed-tools` (`.claude-plugin/plugin.json`, `skills/<name>/SKILL.md`), passed with `--plugin-dir` and rewritten only when its text changes. The app's own; the user's `~/.claude` is never written |
| `pastes/` | A very large paste the composer turned into an attachment chip, one `pasted-text-<id>.txt` each (mode 0600 on Unix), so an agent can read it from a path. The app's own scratch space: writing a new paste removes the ones older than 30 days |
| `native-worktrees/` | Retained native child worktrees and their exact baseline/result blobs and ownership records, and the merge worktrees `merge_task_results` makes the same way. Separate from session journals; deleting a chat does not delete these files. No automatic merge or cleanup; Settings → Advanced removes only packages the user selects after a preview |
| `context-limits/`, `task-limits/` | Budget caches |
| `edit-locks/` | 256 empty lock files (`00.lock` … `ff.lock`). A built-in file edit holds the one its path's hash falls into, with an operating-system lock, only for its final check and the rename that replaces the file, so the app and `aib` never both replace one file from the same version. The system lets go when the process ends; the files mean nothing and are never removed |
| `logs/` | Diagnostic logs ([logging.md](./logging.md)) |
| `cli-registry/`, `mcp/`, `bin/` | Process registry of the running `claude` processes, generated MCP configs, and the Windows bash environment script (`bin/win-bash-env.sh`; releases that had the tunnel also kept cloudflared there) |
| `cli-settings/` | Launch settings files (`claude --settings <file>`, one private `ai-bridge-cli-settings-*` folder per chat process, deleted when the process ends). Written here only on Windows, when the system temp path holds a `%` that `cmd.exe` would expand (`cli/launch_settings.rs`); otherwise they live in the temp folder and this one stays absent or empty |
| `win-job-cache/`, `auth-secret`, `runtimes/<ver>/` | Left by plugin-era releases and the retired `ai-bridge` launcher (the Windows job helper cache, the launcher's auth secret, standalone runtimes). The desktop app does not use them and does not delete them |
| `<Claude project dir>/.ai-bridge-session-titles.json` | Chat titles typed in the GUI, next to Claude's transcripts |

### Data carried over from the previous identity

Releases up to 0.39 stored their data under `claude-code-for-acme` names. `desktop/crates/ai-bridge-core/src/settings/legacy_data.rs` carries it over without touching the old files:

- `import_legacy_data_dir` copies `~/.claude-code-for-acme` into `~/.ai-bridge` once, before anything writes `~/.ai-bridge`, skipping `logs`, `cli-registry`, `win-job-cache`, `runtimes`, `bin`, `mcp` and `auth-secret`. The `.legacy-data-imported` marker stops it from running again; nothing is moved or deleted.
- The same file copies `<project>/.claude-code-for-acme/settings.json` to `<project>/.ai-bridge/settings.json` on first use, only when the new file is absent.
- The same file does the same for `.claude-code-for-acme-session-titles.json` → `.ai-bridge-session-titles.json`.

### Rules

- Do not rename or move `~/.ai-bridge`. If the path changes, every user loses their logins, settings and chat titles.
- The Windows uninstaller deletes at most the install folder and the `%APPDATA%` and `%LOCALAPPDATA%` folders of the application identifier; it never touches `~/.ai-bridge` (a test pins `installMode: currentUser`, no custom NSIS script and the identifier). Deleting `~/.ai-bridge` is the user's own act.
- If it ever has to be moved, do not mix it into other work — handle it in a **separate PR**. Start not with a move but with **copying and then reading from both locations in parallel**, keep the old-path fallback across several versions, and if migration fails, keep working silently with the old path. The legacy import above is the model.
- Upstream Swttch names (the `ccg` launcher, `CCG_*` variables, the `claude-code-gui` data directory) are not used. Leave the remaining `ccg` mentions in comments and fixtures alone — renaming them is not brand cleanup. User-facing text names AI Bridge.
- The retired `ai-bridge` launcher and its `AI_BRIDGE_*` install variables (`AI_BRIDGE_HOME`, `AI_BRIDGE_RELEASE_REPO`, …) no longer get new versions; a user who installed it keeps it, and its `uninstall` still works from the installed copy. The desktop app's console command is `aib` instead, so the two never shadow each other on PATH. The public contracts of the desktop app are the next section's.

## Distribution Artifacts and Public Contracts

All artifacts come from `scripts/build.sh`. `<ver>` is `[workspace.package] version` in `desktop/Cargo.toml` (`x.y.z`); `desktop-version` copies it into `desktop/package.json` and `webview/package.json`, and `desktop/src-tauri/tauri.conf.json` must not set a `version`.

| Artifact | Command | Purpose |
|------|------|------|
| `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe` | `desktop-build` | The Windows installer (NSIS, per user, no admin prompt; `<arch>` is `x64` or `arm64`). Built on Windows only |
| `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe.sig` | `desktop-build` | The updater signature of that installer. Written only by a build that has `desktop/src-tauri/tauri.updater.conf.json` and `TAURI_SIGNING_PRIVATE_KEY` |
| `dist/ai-bridge-desktop-<ver>-source.zip` | `source-zip` | Corresponding source (AGPL), published next to the installer |
| Release `v<ver>` of `Birkankader/ai-bridge-releases` | `release-desktop --publish` | The versioned GitHub release: title `AI Bridge <ver>`, the release notes as its body, the three `dist/` files above as assets, and for a stable release `latest.json`. A beta is a prerelease `v<ver>`, titled `AI Bridge <ver> (beta)`, with the three files only, never marked Latest |
| `latest.json` of the release marked Latest | `release-desktop --publish` | The update feed (Tauri's static JSON format), served at `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json` |
| `latest.json` of the release tagged `beta` | `release-desktop --publish --beta` | The beta feed, same format and key, read only by an app on the beta channel, served at `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json`. A prerelease the first beta creates; its `latest.json` is replaced at every beta |
| `dist/release-<ver>.feed.json`, `dist/release-<ver>.beta.feed.json` | `release-desktop` (prepare) | The feed of a stable or a beta release, written only here: the exact bytes the publish run uploads as `latest.json` (the record). Local |

Releases go to GitHub Releases of `Birkankader/ai-bridge-releases`, a public repository that holds only release assets: public because an app cannot carry a token, so every asset must download without one. This repository stays private; the AGPL corresponding source is the source zip attached to every release. The user creates that repository once, with a commit, because a release needs a tag on one: `gh repo create Birkankader/ai-bridge-releases --public --add-readme`. A release takes two runs, with the user's review between them. `release-desktop --notes <file>` prepares: before the long build it refuses while this repository has untracked files, without `TAURI_SIGNING_PRIVATE_KEY` or `tauri.updater.conf.json`, when the releases repository is missing, not public or empty, and when a release `v<ver>` already exists there (draft or published); it then builds (`desktop-build`, `source-zip`), refuses when the built `.sig` does not carry `version:<ver>` in its signed comment (installed apps would refuse that update), and writes the feed only locally, `dist/release-<ver>.feed.json` (with `--beta`, `dist/release-<ver>.beta.feed.json`): the exact bytes that will be uploaded as `latest.json`. It uploads nothing. `release-desktop --publish` then publishes exactly what that run left: no build, no `--notes`, and it refuses unless `dist/` holds exactly one installer of `<ver>` (the version of `desktop/Cargo.toml`), its `.sig` carrying the version (exactly one `version:` field), the source zip, and the record of this channel, which must be the feed a prepare run writes for these facts (exactly the keys `version`, `notes` a string, `pub_date` an RFC 3339 date-time and `platforms`; one platform; `url` and `signature` derived from the installer name and the `.sig`); a stable publish refuses while only a beta record exists for the version, and the other way round. It creates release `v<ver>` (title `AI Bridge <ver>`, `AI Bridge <ver> (beta)` for a beta, and the notes as its body) as a draft, which the public cannot see, with the assets, downloads every asset back and compares it byte for byte with `dist/`, and only then publishes it: a stable release is marked Latest, which moves the stable feed in one step; a beta is a prerelease, never Latest, and then the `latest.json` of the `beta` release is replaced (a delete and an upload, so for a moment the beta feed is missing and beta users get the stable answer). Last it reads the public feed address and the installer address back as installed apps do (with `curl`, a few tries a few seconds apart) and fails unless they are byte for byte the record and the built installer. A rerun after a failure continues where it stopped: a release `v<ver>` that holds exactly these files and has the right prerelease flag is reused, a draft is then published, and a published release is never edited again, so it is never made Latest over a newer one; a release `v<ver>` that holds anything else is refused, never replaced, and a draft the run created and could not verify is deleted by the run itself. A tag is never reused or replaced, so a beta reaches stable only as a new version. The runs need `gh` logged in as the owner (`repo` scope), `curl`, Node.js and Python 3. See [scripts/release-desktop.sh](./scripts/release-desktop.sh) and the `/deploy` skill.

> **The update feed URLs, the releases repository and the application identifier are public contracts. Never move or rename them.** Installed apps poll `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json` (on the beta channel also `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json`, which the app derives from the stable address), and the updater matches the identifier `com.birkankader.ai-bridge.desktop` (`desktop/src-tauri/tauri.conf.json`); changing an address or the identifier strands every installed copy. The same goes for the repository `Birkankader/ai-bridge-releases`, the release tagged `beta`, the tags `v<ver>` and the asset names above, which the feeds point into. Until 2026-11-03 the feed was planned at `https://birkankader.com/apps/ai-bridge/latest.json`; the user moved it to GitHub Releases that day, which stranded no installed copy, because no build ever had the updater configured (only `tauri.updater.conf.json.example` was committed) and that address was never published.

**Signing key.** The private key is the user's: they make it once with `pnpm -C desktop tauri signer generate -w <a path outside the repository>`, and it **never enters the repository**. `release-desktop` reads it from the environment variables `TAURI_SIGNING_PRIVATE_KEY` (the key text, or the path of its file) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; there is no `..._PATH` variant. The public key and the stable feed address (`endpoints`) live in `desktop/src-tauri/tauri.updater.conf.json`, which the user copies from `tauri.updater.conf.json.example`, pastes the public key into and commits. Without that file the build still works and the app has updates switched off.

The plugin's update repository (`https://birkankader.com/plugins/ai-bridge/`) and the standalone runtime archives stopped getting new versions with 0.13; plugin users keep the last plugin version. The installer is not code-signed with a certificate, so Windows SmartScreen warns until the user has one.

## State Machine

Idle → Streaming → Waiting Permission → Has Diff → Error

## UI Term Definitions

| Term | Description |
|------|------|
| **Top bar** | The row at the top of the conversation column. In the app shell (every chat screen) it is `ShellHeader`: the session title, a chip naming the project or workspace, and at its end only the task board button of a built-in chat and the ⋮ menu (`MoreMenu`: the bottom panels as switches, the conversation tools, export and import, Resources & tasks). The older two-row toolbar (`SessionHeader`, with the session dropdown and the new tab button) is drawn only where there is no shell. On Windows this row is also the window's title bar: empty space in it (and in the rail's top row) drags the window and a double click maximizes or restores it, and the window controls sit at its inline end, mirrored in right-to-left (close at the far left); Linux and macOS keep the OS title bar |
| **Window controls** | `WindowControls`: minimize, maximize/restore and close, drawn by the app at the inline end of the top bar (and of the Settings and review-window headers) when the OS draws no frame, on Windows only. They follow the window's direction, as Windows mirrors its caption buttons, so right-to-left puts close at the far left. 46px wide, the full height of the bar; the close button turns red on hover. They send `WINDOW_MINIMIZE`, `WINDOW_TOGGLE_MAXIMIZE` and `WINDOW_CLOSE`; there is exactly one component and one drag behaviour (`useWindowDrag`) for every route |
| **Session rail** | The collapsible rail on the left of the app shell (288px at first, resizable from 240 to 400px): "New chat", the search with a sort and filter button beside it, every **environment** one under another with its chats (archived chats are left out of it and listed in an environment's Archived chats dialog), and the user menu at its foot. Inside the shell it does the work of the session dropdown. On settings pages the same rail is the settings navigation: "Back to chat", the settings search and the page list, with the user menu still at its foot |
| **Environment** | What the session rail lists: a place to work with a name the user can change and one or more folders. Nothing is stored under this word: it is a listed workspace, or a known project on its own (`AppShell/environments.ts`). Adding a folder to a project makes a workspace that holds the project's chats (`includesProjectChats`) and takes its row, until **Open a folder…** opens that folder on its own again (the workspace keeps its folders and the chats sent in it); a chat runs on when the window moves to another environment, and the rail shows that |
| **User menu** | The one row at the foot of the session rail (`RailUserMenu`): a round avatar with the initials of the operating system's user name, the name, and a chevron. A click opens a menu above the row with Settings, MCP servers, Teams, Agents & skills, Scheduled messages and Background tasks. The first four open with no project; the last two are available only in a conversation. A dot on the avatar shows that a background task is running while the menu is closed |
| **Session dropdown toggle button** | The dropdown toggle on the left of the toolbar's second row that shows the current session's title (toolbar only) |
| **Session dropdown** | The dropdown menu that opens when the session dropdown toggle button is clicked (toolbar only) |
| **New tab button** | The plus button at the end of the toolbar's second row (`NewTabButton`). The name is historical: the desktop app has windows, not tabs. A click sends `OPEN_NEW_TAB`, and the host opens a new AI Bridge window on a new chat of the same project (`Host::open_new_window`). In the shell, `Ctrl+N` starts a new chat in the current window and `Ctrl+Shift+N` opens a new window |
| **Initialized session** | The state in which not even the first message has been started yet, so no session has been created |
| **Child chat** | A chat another chat started, whichever agent runs it: nested under its parent in the session rail (`RailChildRow`), opened and closed with the chevron on the parent's row. A built-in child opens as a chat of its own with `ChildChatBar` in place of the composer, which has a message box while the child runs (`STEER_NATIVE_TASK`, read at the child's next step); a subagent of an external agent opens read-only in `ChildChatDialog`. It has no rename or delete of its own |
| **Goal line** | `GoalStatusLine`: the line above the composer while a built-in chat has a goal (`/goal <condition>`), with its condition, turns, status, Pause or Resume, and Clear |
| **Setup wizard** | `NativeSetupWizard`: the card on the welcome screen of a chat on the built-in agent, on an install where no profile has an endpoint or a key: endpoint, key, a model from the gateway's list, an optional test request. Finished or skipped, `nativeSetupClosed` in `settings.js` keeps it closed |
| **Journal line** | `JournalStatusLine`: the line above the composer while a built-in chat's journal waits for the disk (`NATIVE_JOURNAL_STATUS`). The turn goes on and the records wait in memory in order; the core takes the line away when the disk works again |
| **Input banner** | The notice line that appears directly above the chat input (generic component `InputBanner`). Distinct from the top banner (`BannerArea`) at the very top of the screen. Composed of text on the left + actions on the right + an X close button at the far right. Used for notices such as the auto mode fallback |
| **Terminal panel** | The bottom panel of the user's own shells (`TerminalPanel`), opened from the top bar's ⋮ menu or with Ctrl+backtick. Real PTY shells in the project folder with one tab per shell, a per-window height and the app theme. Owned by its window and killed with it; the shells are not sandboxed and the agent neither sees nor controls them |
| **File panel** | The bottom panel with the project tree and its read-only viewer (`FilesPanel`), opened from the top bar's ⋮ menu. The tree lists one folder at a time through the `.gitignore`-aware walker and offers open in viewer, open file, reveal, copy path and mention; the viewer never edits and refuses a file over its stated limit. Its search box (`ProjectSearch`) finds text in the project's files and opens the viewer at the line |
| **Git panel** | The bottom panel of the working tree's changes (`GitPanel`), opened from the top bar's ⋮ menu: staged and unstaged files with a diff of the selected file, stage and unstage, a commit message the model can draft, commit, push and open a pull request. It acts only on what the user clicks; the agent does not drive it |
| **Preview panel** | The bottom panel with the controls of the browser preview (`PreviewPanel`), opened from the top bar's ⋮ menu: an address, Open, Pick element and Close. The page itself is in a **preview window** (`desktop/src-tauri/src/preview.rs`), label `preview-<chat window>`, one per chat window and closed with it, which no capability names and which is never restored. A picked element arrives in the composer as text for the user to send |
| **Paired device** | A browser on the user's phone or other computer that has exchanged a pairing code for a key (`RemotePairPage`, `RemoteConnector`, `RemoteAdapter`). It shows the same app as a window and can do what a window can, running commands through the agent included, except what would open on the computer unseen, which is refused with a reason in `RemoteConnectionBanner`. Listed and removable in Settings › About & diagnostics › Access from another device, on the computer only. When its socket returns the page loads again rather than replaying what it missed |
| **Teams page** | `TeamsPage`: one area with three tabs, **Teams** (`/teams`, a team's editor at `/teams/<id>`), **Agents** (`/agents`, `/agents/<name>`) and **Skills** (`/skills`, `/skills/<name>`). Teams: the team templates of the built-in agent as cards with Start a chat, Edit, Duplicate and Delete, and an editor of a team's name, description, agents, tasks at once, appearance and steps (`TaskPlanStepsEditor`, shared with the plan card). Agents and Skills: the user's, the plugins' and the app's as cards with their switch, and the **agent editor** (`AgentEditor`) and **skill editor**, which write only `~/.ai-bridge/agents/` and `~/.ai-bridge/skills/`. Opened from the user menu (Teams; Agents & skills), the command palette, Settings › Commands & skills and the team picker; it needs no project and a window left on any tab or editor is restored |
| **Identity mark** | `IdentityMark` (`AgentMark`, `TeamMark` in `components/Identity/`): the small coloured icon beside an agent's or a team's name, one of the eight colours and 24 icons of `webview/src/shared/identity.ts`, or a default from the agent's name or the team's id; the general agent has its own plain mark. Decoration only: the name is always drawn too |
| **Team picker** | `TeamPicker`: the Team button beside the model picker in a built-in chat's composer. It lists the teams with a preview of their steps, picks one for the next message (the same team attachment the send carries) and says on a line above the composer what the lead will do with it |
| **Command palette** | The app shell's search over what the app can already do (`ShellPalette`), opened by Ctrl+K. Not the composer's `/` panel, which the older code in `commandPalette/` is named for. It has no actions of its own |

## Build Commands

All builds are run through `bash ./scripts/build.sh <command>`. Do not compose `cd`, `pnpm`, `cargo` or `tauri` commands directly.

> **Important**: Run `bash ./scripts/build.sh -h` to see the full list of commands.

### Main Commands

| Command | Purpose |
|------|------|
| `bash ./scripts/build.sh wv-install` | `pnpm install` for the webview |
| `bash ./scripts/build.sh wv-update-browserslist` | Refresh the caniuse-lite (browserslist) DB in the webview lockfile |
| `bash ./scripts/build.sh wv-build` | Build the webview |
| `bash ./scripts/build.sh wv-lint` | WebView TypeScript check and ESLint |
| `bash ./scripts/build.sh wv-tsc` | WebView TypeScript check only |
| `bash ./scripts/build.sh wv-dev` | The Vite dev server |
| `bash ./scripts/build.sh wv-test [path]` | WebView tests (vitest); extra arguments go to vitest |
| `bash ./scripts/build.sh wv-test-watch` | WebView tests in watch mode |
| `bash ./scripts/build.sh wv-test-cov` | WebView tests with a coverage report |
| `bash ./scripts/build.sh wv-test-ui` | WebView tests, browser dashboard |
| `bash ./scripts/build.sh wv-bench-stream` | Replay 100/1000/10000-entry streaming fixtures |
| `bash ./scripts/build.sh desktop-dev` | Vite dev server in the background + `tauri dev` (also builds the helper program) |
| `bash ./scripts/build.sh desktop-build` | Webview build + helper program (sidecar) + `tauri build` → `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe` (and `.sig` when a signing key is set). The first build is slow |
| `bash ./scripts/build.sh desktop-test [args]` | `cargo test --workspace` + `cargo clippy --workspace --all-targets -D warnings`; extra arguments go to `cargo test` |
| `bash ./scripts/build.sh desktop-lint` | `cargo fmt --check` + `cargo clippy --workspace --all-targets -D warnings` |
| `bash ./scripts/build.sh desktop-clean` | `cargo clean -p` for the three workspace crates: their outputs in `desktop/target`, of every version and incremental included; the dependencies stay. Extra arguments go to `cargo clean` (`--dry-run`). CI runs it after restoring its cache |
| `bash ./scripts/build.sh desktop-version` | Write the app version from `desktop/Cargo.toml` into `desktop/package.json` and `webview/package.json` (`--check` only compares; the other `desktop-*` commands run that check) |
| `bash ./scripts/build.sh source-zip` | Corresponding-source archive `dist/ai-bridge-desktop-<ver>-source.zip` (Python 3). It then runs `source-zip-check` on the zip and deletes a zip that fails |
| `bash ./scripts/build.sh source-zip-check <zip>` | Check that a source zip holds exactly the files `source-zip` packs from this checkout (none missing, and no file entry that is not in that list; directory entries do not count; the scripts its `build.sh` sources or runs, `script-test`'s included, are among them) and that `bash ./scripts/build.sh -h` runs from the unpacked copy. An archive that fails is deleted: the check names what is missing or extra and exits 1 |
| `bash ./scripts/build.sh release-desktop --notes <file>` | Prepare a release: check the releases repository and that it has no `v<ver>` yet, build the signed installer and the source zip, and write the feed only into `dist/release-<ver>.feed.json` for review. Nothing is uploaded. See the `/deploy` skill |
| `bash ./scripts/build.sh release-desktop --publish` | Publish exactly what the prepare run left in `dist/` (no build, no `--notes`): create release `v<ver>` in `Birkankader/ai-bridge-releases` as a draft, download every asset back and compare it, publish it marked Latest, then read the public feed and installer back |
| `bash ./scripts/build.sh release-desktop --notes <file> --beta`, `--publish --beta` | The same two runs for a beta: every check holds, the record is `dist/release-<ver>.beta.feed.json`, release `v<ver>` is a prerelease never marked Latest, and the `latest.json` of the `beta` release is replaced; the stable feed stays as it is. A stable `--publish` refuses a version prepared only as a beta, and the other way round |
| `bash ./scripts/build.sh script-test` | Run every `scripts/test/*.test.sh`: `release-desktop`, the updater configuration, `source-zip` and the secret key scan of the `precheck` skill. Run it after any change to `scripts/` |
| `bash ./scripts/build.sh clear-cache` | Delete build outputs: `desktop/target`, `webview/dist`, `webview/node_modules/.vite`, `dist/` |

### Toolchain

- **Rust 1.88** (pinned). `rust-version = "1.88"` in `desktop/Cargo.toml` and `RUST_VERSION: 1.88.0` in CI; do not change the toolchain. `desktop/.cargo/config.toml` sets `incompatible-rust-versions = "fallback"` (and `build.sh` sets the same through the environment, because Cargo reads that file from the working directory), so Cargo picks the newest crate versions that still build on 1.88. On Windows it is the MSVC toolchain
- **Tauri 2.11** (`@tauri-apps/cli` 2.11.5, exact, in `desktop/package.json`). Tauri 2.12 needs Rust 1.90, so stay on 2.11; `tauri-plugin-updater` 2.12.0 is the newest that builds with it
- **pnpm** pinned in `packageManager` (`webview/package.json` and `desktop/package.json` name the same one); **Node.js** 22.13+ (pnpm 11 needs it; 24 in development and CI; `release-desktop` and the updater configuration check also read JSON with `node -e`)
- **Python 3** — `source-zip` and `release-desktop` (it writes `latest.json`). `scripts/resolve-python.sh` tries `python3`, `python`, `py -3` and skips candidates that are not a working Python 3 (e.g. the Windows Store `python3` alias)
- **Windows**: run `build.sh` from Git Bash (`bash` in PowerShell may start WSL). Shell scripts (`*.sh`) and `desktop/crates/ai-bridge-core/src/chat/win-bash-env.sh` are LF everywhere (`.gitattributes`): GNU bash on Linux and macOS rejects a CR at the end of a line. Some source files are CRLF in the working tree: `git ls-files --eol -co --exclude-standard | grep crlf` lists them (today for example `webview/src/types/settings.ts`, the two crate manifests `desktop/crates/ai-bridge-core/Cargo.toml` and `desktop/crates/ai-bridge-agent-tools/Cargo.toml`, `desktop/crates/ai-bridge-core/src/lib.rs`, `services.rs` and `handlers/mod.rs`). Edit them without changing line endings: `sed -i` and text-mode rewrites turn every line into LF and produce a whole-file diff, so check with `git diff --stat <file>`
- **Linux** builds need the packages `ci.yml` installs (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `patchelf`); there is no Linux or macOS installer yet, but the code builds and is tested there
- **CI** — `.github/workflows/ci.yml` runs `wv-install`, `wv-lint`, `wv-test`, `desktop-lint`, `desktop-test` and `script-test` through `build.sh` on Ubuntu and Windows (Node 24, the `packageManager` pnpm, Rust 1.88.0 with rustfmt and clippy). It caches `desktop/target` but runs `desktop-clean` after the restore and builds with `CARGO_INCREMENTAL=0`, and on Ubuntu it first deletes unused preinstalled toolchains: an old version's outputs beside the new ones once filled the Linux runner's disk. Actions are pinned by commit SHA

### Agent Behavior Guidelines

1. **When building/testing**: always use `bash ./scripts/build.sh`
2. **No `cd`**: the script handles paths internally with `pnpm -C` and `cargo --manifest-path`
3. **When a new command is needed**: propose adding a case to `scripts/build.sh`
4. **Prefix every shell command with `bash`**: e.g. `bash ./scripts/build.sh desktop-test`, `bash -c "ls -la"`, etc.

## Local Skills

Project-local skills live in `.claude/skills/`. Prefer **project-local skills** over oh-my-claudecode skills.

> **Structure rule**: each skill must have the form `.claude/skills/<name>/SKILL.md` (folder + SKILL.md), and SKILL.md must have `name` and `description` YAML frontmatter at the top in order to be triggered automatically by natural-language requests. Flat `.claude/skills/<name>.md` files are not recognized as skills by Claude Code.

| Skill | File path | Trigger keywords |
|------|-----------|--------------|
| `/build` | `.claude/skills/build/SKILL.md` | "build", "compile", "derle" |
| `/precheck` | `.claude/skills/precheck/SKILL.md` | "precheck", "pre-deploy check", "pre-release review", "ön kontrol" |
| `/deploy` | `.claude/skills/deploy/SKILL.md` | "deploy", "release", "publish", "ship a version", "yayınla", "sürüm çıkar" |
| `/release-monitor` | `.claude/skills/release-monitor/SKILL.md` | "release monitoring", "release-monitor", "is the release live", "update feed", "sürüm takibi" |
| `/cc-gui-reporter` | `.claude/skills/cc-gui-reporter/SKILL.md` | "status", "report", "triage", "unanswered", "unresolved bugs", "check issues", "rapor", "durum" |
| `/pr-checklist` | `.claude/skills/pr-checklist/SKILL.md` | "before opening a PR", "pre-PR review", "PR checklist", "PR öncesi kontrol" |
| `/add-locale` | `.claude/skills/add-locale/SKILL.md` | "add language", "add locale", "translate the UI", "dil ekle", "çeviri ekle" |

All seven are tracked (whitelisted in `.gitignore`). AI Bridge ships through its own update feed on GitHub Releases, so `/deploy` and `/release-monitor` work on `scripts/build.sh release-desktop` and the live feed at `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`; nothing is pushed, uploaded or published without the user's explicit go-ahead.

Data collection for `/cc-gui-reporter` is handled by `./ignore/cc-gui-report.sh` (the user can run it directly; read-only. Not tracked by git — `ignore/` folder).

## Logging System

See [logging.md](./logging.md).

## Work Plan

Before starting work, you must read `ignore/plan.md` and follow the agent instructions in it. When "the plan file" is mentioned in conversation, it means this file. If the user asks about the next task, answer first based on this plan file.
