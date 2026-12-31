# AI Bridge Desktop — architecture

**Runtime amendment, accepted by the user 2026-10-28:** AI Bridge includes an in-process Rust coding harness with a configured model gateway/API key; external Claude Code, OpenCode and DeepSeek agents are optional adapters. [NATIVE_RUNTIME.md](./NATIVE_RUNTIME.md) defines its event/storage/provider/tool contracts, first-delivery limits and checkpoint/compaction/MCP/delegation roadmap. This amendment supersedes the older CLI-only runtime descriptions below; the Tauri/Host/Rust architecture remains in force.

Native delegation is owned by `ai-bridge-core::native::delegation`: one root run owns independent child contexts, exact permissions, durable reports and cleanup. The existing limiter separates session ownership from execution permits for cooperative native waits; native effects share a lease across overlapping canonical roots. Root IPC/events and the parent task panel expose children without adding a Tauri business-logic layer or external-agent dependency. Native child worktrees keep execution files separate while session journals retain their original project ownership. Native forks are non-destructive journal prefixes in a new root session, written and validated by `native::fork`. [Native delegation](./NATIVE_RUNTIME.md#native-delegation) records bounds and recovery; [worktree isolation](./NATIVE_RUNTIME.md#native-delegated-task-worktrees) records baseline preservation, retained changes and the limits of file separation; [native fork](./NATIVE_RUNTIME.md#native-conversation-fork) records branch identity, saved-output relocation and checkpoint scope.

Status: accepted 2026-10-27. R6 (retirement, documentation, installer and updates) is done as of 2026-10-28; the final validation of section 9.5 is still to come. Decisions taken by the user:

- AI Bridge becomes a standalone **Tauri** desktop app; the UI follows the **Odak** design on the Design canvas (boards
  2A–2G), including workspaces.
- The **JetBrains plugin and the standalone browser mode are retired.** The desktop app is the only product.
- The backend is written **in Rust from the start**. No Node.js, no local HTTP/WebSocket server.
- Roles: architecture decisions and validation by Opus 5.5, implementation by Sonnet 5.5 agents.

The Node and Kotlin sources this document cites (`backend/...`, `src/...`) were removed in R6a. The last commit that has them is `e74c71a`: read one with `git show e74c71a:backend/src/core/claude-process.ts`.

The principles in [CLAUDE.md](../../CLAUDE.md) that are not about the plugin or Node carry over unchanged and bind the
Rust code too: **CLI equivalence and independence from undocumented protocols** (with the two recorded exceptions),
**original data preservation** (CLI JSONL entries reach the UI unedited), **one word per action** with the
`MessageType` enum as the single source of message names, and **`~/.ai-bridge` is user data**.

## 1. Shape

```
┌──────────────────────────── AI Bridge (one process) ─────────────────────────────┐
│                                                                                  │
│  WebView (WebView2 / WebKit)            Rust                                     │
│  ┌───────────────────────────┐   IPC   ┌────────────────────────────────────┐    │
│  │ React UI (webview/)       │ ──────▶ │ app crate (src-tauri)              │    │
│  │ same MessageType protocol │ ◀────── │  • IPC transport, windows          │    │
│  │ TauriConnector transport  │ events  │  • DesktopHost: implements Host    │    │
│  └───────────────────────────┘         │ core crate (ai-bridge-core)        │    │
│                                        │  • router: MessageType → handler   │    │
│                                        │  • claude CLI driver, sessions,    │    │
│                                        │    settings, MCP, files, …         │    │
│                                        └───────────────┬────────────────────┘    │
└────────────────────────────────────────────────────────┼─────────────────────────┘
                                                         │ spawn, stdin/stdout stream-json
                                                         ▼
                                                 `claude` (official CLI)
```

- **The UI stays React.** Tauri always renders through the OS webview; there is no non-web Tauri UI. The existing
  webview code (≈59k lines) is kept, re-skinned to Odak, and its transport is swapped from WebSocket to Tauri IPC.
- **The message protocol stays.** Every request, response and push keeps its `MessageType` name and payload shape, so
  the UI's request/response code does not change. Rust implements the same handlers the Node backend has today.
- **No server** for a window (a paired device is the one exception: §3). The bundled UI is served by Tauri's asset protocol; IPC is available only to that origin. The pairing
  code, auth token, `/pair`, `/logs`, `/rpc` and the port all disappear.

## 2. Crates and folders

```
desktop/
  Cargo.toml                 workspace; rust-version = "1.88"; resolver = "2"
  .cargo/config.toml         [resolver] incompatible-rust-versions = "fallback"
  package.json               @tauri-apps/cli 2.11.5 (exact), scripts only
  crates/
    ai-bridge-core/          library, no Tauri dependency, fully unit-tested
      src/protocol/          MessageType mirror, envelope, payload helpers
      src/host.rs            the Host trait (the Bridge)
      src/router.rs          MessageType → handler dispatch, push Sink
      src/cli/               locate, argv, spawn, stream-json, control requests, registry, kill
      src/engine/            fixed runtime resolution before any CLI launch
      src/native/            model protocol, private profile, journal, supervised loop and tools
      src/sessions/          transcripts, list, history, active chain, titles, fork, rewind
      src/settings/          settings.js, project settings, Claude settings files, atomic JSON
      src/<domain>/          mcp, files, review, scheduler, recovery, context, workspaces, …
  src-tauri/                 the app crate: IPC commands, DesktopHost, windows, single instance
    tauri.conf.json          productName "AI Bridge", identifier com.birkankader.ai-bridge.desktop
    capabilities/            core IPC for the app origin only
webview/                     the React UI (unchanged location); Vite builds it into Tauri's frontendDist
```

Versions: Tauri `~2.11` (2.12 needs Rust 1.90; the machine has 1.88 — do not change the toolchain), Tauri plugins at
releases compatible with it, tokio for async, serde/serde_json for every payload. **Payloads that come from the CLI
are carried as `serde_json::Value`**, never re-modelled into structs that drop fields (original data preservation).

## 3. Transport

- UI → Rust: one command, `ipc_message(message)`, carrying exactly the envelope the WebSocket carried (`type`,
  correlation id, `payload`). Rust answers by emitting the response envelope; the UI's existing correlation logic
  matches it.
- Rust → UI: one event, `ipc-push`, carrying the push envelope. Pushes that were broadcast to every WebSocket go to
  every window; pushes that went to one connection go to that window only (each window = one former connection, and
  the window label plays the role of `panelId`).
- The UI picks `TauriConnector` when `window.__TAURI_INTERNALS__` exists. `ClientEnv.DESKTOP = 'desktop'`.

A paired device is the one thing that is not a window, and the one thing with a server, off until the user turns it on. `desktop/src-tauri/src/remote` serves the same bundled page over HTTP and carries the same envelopes over one WebSocket per page; `RemoteSink` sends what is addressed to a `remote-` connection there and everything else to the windows, and the rules (who is paired, what a device is refused) are in `ai_bridge_core::remote`. See [the feature's note](../features/116-access_from_another_device/en.md).

## 4. The Bridge becomes the Host trait

CLAUDE.md's Bridge rule holds: the core never touches the windowing system directly; everything environmental goes
through `trait Host` in `ai-bridge-core`, implemented by `DesktopHost` in the app crate (and by a recording fake in
tests). Its methods are the current Bridge's, with desktop meaning:

| Host method | Desktop |
|---|---|
| `open_file(path, line, column, working_dir)` | open-files-with setting → detected editor (VS Code family gets `--goto file:line:col`) → OS default |
| `open_diff_window(tool_use_id, working_dir)` / `close_diff_window` | window `diff-<id>` at `/diff/<id>` |
| `watch_file(path) -> WatchHandle` | `notify` crate watcher on the parent folder (review-base-changed, #359) |
| `open_new_window(working_dir)` / `open_session(id, working_dir)` | new window, or focus the one showing that session |
| `set_window_title(panel_id, name)` | the window's title |
| `window_chrome(panel_id)` | whether the OS draws the frame and whether the window is maximized (`GET_WINDOW_CHROME`) |
| `window_minimize` / `window_toggle_maximize` / `window_close` / `window_start_dragging` / `window_ready` | the app's own title bar: the three buttons, the drag, and the "page has painted, show the hidden window" signal. Close goes through `window.close()`, the same path as the OS close button |
| `set_window_theme(panel_id, theme)` | the native frame and background follow the UI palette; the two background colours are the page's `--surface-base` in light and dark (`desktop/src-tauri/src/host.rs`) |
| `set_taskbar_state(panel_id, { running, attention })` | indeterminate taskbar progress while a turn runs; `request_user_attention` only when that window is not focused |
| `reveal_path(path)` | show a file selected in Explorer (`/select,`), Finder (`open -R`) or the file manager; the handler checked the path against the project first |
| `open_settings(working_dir, path)` | in-page settings (no separate window needed); host method kept for the shortcut |
| `open_terminal(working_dir)` | OS terminal at the folder (the `BrowserBridge` logic, ported) |
| `open_devtools(panel_id)` | that window's DevTools (the focused one when absent) |
| `save_window_state()` | reads every window and writes `desktop-state.json` at once (R7a). The core asks for it just before the installer of an update, which ends the process without the exit path; the app writes the file itself while it runs. This save also writes the `updateRestart` mark, so the next start brings minimized windows back minimized. Default does nothing (the hosts of tests have no windows) |
| `open_url(url)` | OS browser |
| `pick_files(mode, multiple)` | native dialog |
| `show_notification(title, body, session_id)` | OS notification + taskbar attention when unfocused |
| `updates_configured()`, `check_update()`, `download_update(progress)`, `install_update()` | `tauri-plugin-updater`, registered only in a build that has `tauri.updater.conf.json` (R6c). Defaults answer "not configured", which is what a host without an updater says |
| `refresh_files`, `notify_review_base_changed`, `redraw_review` | genuine no-ops: no editor buffers and no host-drawn review in desktop |

**One title bar (feature 064).** On Windows every window is undecorated (`decorations(false)` in `windows.rs`, and in `tauri.conf.json` for the `main` window) and the app header is the title bar: its empty space (and the rail's top row) drags, a double click maximizes or restores, and `WindowControls` draws minimize/maximize/close at the physical right. Linux and macOS keep the OS frame and draw no controls. The webview learns which through `GET_WINDOW_CHROME` (a `Host` method), never by sniffing the user agent, and the app crate pushes `WINDOW_STATE_CHANGED` when a snap or the keyboard changes the maximize state. Windows are opened hidden and shown by `WINDOW_READY` (five-second fallback), and the theme reaches the native frame through `SET_WINDOW_THEME`.

IDE-only capabilities (IDE diff viewer, IDE root cap, selection chip, send-selection action, tool-window host mode) are
dropped with the plugin; their settings rows go away.

## 5. Porting rules (for every implementing agent)

1. **Port, don't reinvent.** Each Rust module states in its header comment which TypeScript files it ports. Read the
   TS source and its tests before writing Rust; port the tests too (vitest cases become `#[test]`/`#[tokio::test]`).
   The fixes encoded in that code (Windows quoting, orphan sweeps, review-base gate, settings preservation) are the
   reason to port instead of rewrite.
2. **Same names.** `MessageType` members, payload field names and on-disk formats stay byte-compatible: the app reads
   and writes the same `~/.ai-bridge` files and Claude's own files as the plugin did, so a user's data carries over.
3. **Do not port the bugs we know about.** `writeLiveOauthAccount` rewrites `.claude.json` after a lenient read; the
   Rust side uses strict atomic JSON everywhere (refuse to write a file it could not parse).
4. **Windows first, POSIX correct.** The dev machine is Windows 11; code paths for macOS/Linux are ported and compile,
   with `cfg` tests where behaviour differs.
5. **Tests are the contract.** `cargo test` for the core runs without Tauri, without a network and without a real
   `claude` (a fake CLI script that replays recorded stream-json is part of the test fixtures).
6. **A project cannot name a program for AI Bridge to run.** Settings whose value is a program to launch (`cliPath`,
   `terminalApp`, `openFilesWith`, `openFilesWithCustom`, and any later key of that kind) are honoured from the global
   `~/.ai-bridge/settings.js` only; the same keys in `<project>/.ai-bridge/settings.json` are ignored and the Settings
   UI offers them in global scope only. In the plugin a cloned repository's settings file could make an "Open file"
   or "Open terminal" click start any executable. Decided 2026-10-27 (found while porting R2a). Claude's own
   `fileSuggestion` command (the `@` index) is the same kind: it is read from the global Claude folder only, the one
   no project `env.CLAUDE_CONFIG_DIR` can move, never from `<project>/.claude/settings*.json`, and never run for a
   project the chat has not linked (2026-11-03). The one way a project's own command runs is the user's explicit
   trust of that exact text for that folder (`files/suggestion_trust.rs`, `~/.ai-bridge/file-suggestion-trust.json`,
   bound to the folder and the SHA-256 of the command; asked on a line above the input and in Settings, 2026-11-04);
   an edited command is untrusted again.
7. **A click or a project folder never runs a program that was not chosen.** Two more places where the plugin handed
   control to the system. (a) `OPEN_FILE` with no editor chosen goes to the OS opener **only for an extension on an
   allowlist of documents** (text, source that no system runs, pictures, audio and video, PDF and Office files); every
   other name - a program, a script, a shortcut, a folder, no extension, an NTFS stream (`a.txt:run.bat`), a name that
   ends in a dot or a space - is revealed in the file manager (`explorer /select,`, `open -R`, the folder on Linux)
   instead. One function and one table (`apps::open::default_open_action`, `OPENED_BY_THE_OS`). It is an allowlist
   because a list of what runs is never complete: `.pyc` ran through `py.exe` after the first list was written. An
   editor the user chose (`openFilesWith`) opens any file as text. (b) A process started with a project as its working
   directory never finds its program by searching that directory: a bare name is resolved against PATH in process
   (`cli::command::resolve_bare_command`, and `acp::agent::resolve_program` for a harness), a PATH entry that is not
   absolute is not searched (`cli::locator::path_dirs`), and every `cmd.exe` we start gets
   `NoDefaultCurrentDirectoryInExePath=1` (`cli::win_exec::cwd_search_guard`), because `cmd /c git` looks in the
   current directory first. The one `cmd.exe` the user keeps is the terminal that "Open terminal" opens: there the
   variable is set for the `claude` it runs and removed when that ends (`cmd /k "set X=1&& claude & set X="`,
   `win_exec::build_guarded_cmd_k_line`), so the shell they type into is theirs and unchanged. The PowerShell route
   does the same in its own syntax (`$env:NoDefaultCurrentDirectoryInExePath='1'` before `& '<claude>'` and
   `Remove-Item Env:...` after it, `apps::open::powershell_command`), because the `cmd.exe` it starts for an npm shim
   inherits the variable. Every `git` goes through one hardened builder, `vcs::safe_git` (section 9.4), which also
   keeps the repository's own config from naming a program. `OPEN_FILE` judges a link by the file it leads to
   (`Link` in `PathFacts`): the extension of the resolved target must be on the allowlist as well, and a link that
   cannot be followed, or a Windows reparse point that is not a plain symlink (an app execution alias), is revealed.
   Found by the R2 and R3 validations, 2026-10-27.

## 6. CLI driver (summary of what is ported)

Source of truth: `backend/src/core/claude-process.ts`, `claude.ts`, `win-exec.ts`, `win-job.ts`, `augmented-path.ts`,
`claude-bin-paths.ts`, `cli-registry.ts`, `features/loadCliConfig.ts`, `features/cli-launch-settings.ts`.

- Binary: `cliPath` setting, else `claude` resolved on the augmented PATH (PATHEXT launcher choice on Windows).
- argv: `-p --output-format stream-json --input-format stream-json --verbose --include-partial-messages
  --replay-user-messages --permission-prompt-tool stdio <--session-id|--resume> <id> [--permission-mode] [--model]
  --settings <file> [--effort] [--mcp-config] [--add-dir …]` (workspaces).
- One process per session, kept alive between turns, restarted when its fingerprint changes; idle budget of 2 warm
  processes; CLI registry under `~/.ai-bridge/cli-registry/` with the startup orphan sweep.
- Windows: the process runs in a Job Object with kill-on-close, created directly from Rust (`windows` crate) — the
  `ai-bridge-job.exe` helper and the PowerShell wrapper are no longer needed because the host itself is native.
  `.cmd`/`.bat` launchers keep the cmd quoting rules of `win-exec.ts`.
- stdin/stdout: the exact JSON lines, `control_request` subtypes (`interrupt`, `set_model`, `set_permission_mode`,
  `initialize`, `mcp_status`, `reload_plugins`, `side_question`) and the `can_use_tool` → `control_response` permission
  flow, including partial approval and the review-base gate.
- pty: `claude mcp login` needs a pseudo-terminal; `portable-pty` replaces `node-pty`.

### 6.1 R1 module map

R1 is split four ways. R1a1, R1b and R1c own disjoint folders and run in parallel; R1a2 builds on all three.

| Part | Folder (core crate) | Ports | Owns |
|---|---|---|---|
| R1a1 process infrastructure | `src/cli/`, `src/bin/fake-claude.rs`, `tests/cli_*.rs`, `handlers/cli_config.rs` | `claude-bin-paths`, `which-launcher`, `run-launcher`, `augmented-path`, `win-exec`, `win-job` (+ `backend/native/win-job`), `windows-processes`, `command`, `console-encoding`, `cli-registry`, `cli-jsonl-stream`/`-reader`, `control-response-waiter`, `cli-diagnostics`, `features/{loadCliConfig, model-list, reasoning-effort, cli-launch-settings, idle-process-budget, env-sources}` | `CliChild` (spawn into a job / process group, stdin writer, stdout line stream, kill tree), the locator, the registry and its startup sweep, the fake CLI used by every later test; `GET_CLI_CONFIG`, `GET_DETECTED_CLI_PATH`, `GET_VERSION` on the real locator |
| R1b sessions and history | `src/sessions/`, `handlers/sessions.rs` | `features/{getSessionsList, getNestedSessionsList, extractSessionInfo, readJsonlEntries, loadSessionMessages, activeChain, sessionHistoryCache, sessionTitleOverrides, loadPromptHistory, generateSessionId}`, the session half of `ws/connection-manager.ts` | `LiveSessions` (session records, subscribers, the 30 s cleanup, session-scoped sends, pending control requests, the spawned set), the `LiveProcess` trait R1a2 implements; `GET_SESSIONS`, `LOAD_SESSION`, `LOAD_OLDER_MESSAGES`, `LOAD_PROMPT_HISTORY`, `DELETE_SESSION`, `RENAME_SESSION`, `SESSIONS_UPDATED` |
| R1c task queue and workflows | `src/tasks/`, `handlers/tasks.rs` | `features/{task-limiter, runtime-tasks, runtime-resources, workflow-tracker}`, `windows-resource-samples`, handler `runtimeResources` | `TaskLimiter`, `TASK_QUEUE_CHANGED`, the queue handlers, `WorkflowProgressTracker` and the workflow reconstruction in `LOAD_SESSION` |
| R1a2 session driver | `src/chat/`, `handlers/chat.rs` | `claude-process`, `claude`, `features/{afterTurn, lastRecordedSend, context-budget, auth-diagnosis, text-only-models}`, handlers `sendMessage`, `stopSession`, `prewarmSession`, `setModel`, `setPermissionMode`, `sendControlRequest`, `toolResponse`, `createSession`, `reclaimSession` | one `claude` per session on `CliChild`, stream-json in and out, `CLI_EVENT` unedited, the permission flow; implements `LiveProcess`; calls R1c's limiter and tracker. R2/R3 call sites (diff preview, review base, API recovery, scheduled messages, harnesses, agent MCP, image proxy) are left as `PORT(R2)`/`PORT(R3)` markers naming the TS function |

Dropped, not ported: `parent-watchdog` and `host-liveness` (they watched the IDE; the app is now the parent and its
job objects take the CLIs down with it), the PowerShell job wrapper and the `ai-bridge-job.exe` helper (the job is
created in-process).

## 7. Plugin features and their desktop form

| Plugin | Desktop |
|---|---|
| Open/focus (Ctrl+Shift+C) | single instance; a second launch focuses the main window |
| New tab (Ctrl+N), Settings (Ctrl+,) | in-page shortcuts |
| Send selection/file, IDE selection chip | dropped (no editor); files come by drag and drop, the attach button and `@` |
| Chat tabs, unread dot, restore tabs | the session rail, extra windows, `~/.ai-bridge/desktop-state.json` restores windows and geometry; unread = rail dot + taskbar attention |
| IDE diff viewer | the in-app review sheet (2B/2E) |
| Status bar widget | dropped: it showed the separate Node backend's liveness; the core now runs inside the app, and Restart backend is in the `/` panel |
| Theme sync with the IDE | OS theme (`prefers-color-scheme`) or the user's Appearance choice |
| Native drop | The dropped paths → the `NATIVE_DROP_ENTRIES` push the UI handles (`NATIVE_DROP` and `NATIVE_DROP_FLUSH` left with the plugin). On Linux and macOS the paths come from Tauri's drag-drop event; on Windows Tauri's handler is off (it cannot take a drop from today's WebView2, whose windows belong to its own process) and the page hands the dropped files to the host with `chrome.webview.postMessageWithAdditionalObjects`, which gives their paths (`src-tauri/src/native_drop.rs`). An image the model takes is attached as an image by the page |
| JCEF DevTools | Host `open_devtools` |

## 8. Workspaces

Unchanged from the design decisions (canvas, 2026-10-27): a workspace = main project (`claude`'s cwd, where its
sessions live) + linked projects passed as `--add-dir`; `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1` when "read
linked CLAUDE.md" is on (default). Stored in `~/.ai-bridge/workspaces.json`
(`{version:1, workspaces:[{id,name,mainProject,linkedProjects,readLinkedClaudeMd,createdAt,hidden}], sessions:{<sessionId>:<workspaceId>}}`),
atomic writes, unknown keys kept. A project may be in several workspaces; workspace sessions are listed only under the
workspace; workspaces sit above projects in the picker, and since
[feature 073](../features/073-environments/en.md) the rail lists both in one list and the word on screen for either is
**environment**; linking a project mid-chat (2F) restarts the CLI
with `--resume` and the new `--add-dir`. New `MessageType` members: `GET_WORKSPACES`, `CREATE_WORKSPACE`,
`UPDATE_WORKSPACE`, `DELETE_WORKSPACE`, `LINK_PROJECT`, `WORKSPACES_UPDATED`.

## 9. Milestones

Each milestone is implemented by Sonnet agents (in parallel only where file ownership is disjoint) and closed by an
Opus validation pass; findings go back to the implementers until the validator passes it.

| # | Scope | Done when |
|---|---|---|
| R0 | Workspace + app crate + core crate skeleton, `MessageType` mirror with a parity test against `webview/src/shared/message-type.ts`, router + push sink, Host trait + DesktopHost skeleton, IPC transport and `TauriConnector`, logging to `~/.ai-bridge/logs/`, settings (settings.js, project settings, Claude settings files, atomic JSON), build.sh commands | the app opens the project selector with real settings; `desktop-test` green |
| R1 | Chat core: CLI locate/spawn/stream, send, interrupt, model/effort/permission mode, permissions, sessions list/history/resume/titles, new chat, prompt history, CLI config probe (models, commands) | a real conversation with a permission prompt works end to end |
| R2 | Files and review: mentions and file search, attachments/images/drop, diff preview, edit approval gate, review-base watch, partial approval, open file/terminal/URL, pick files, notifications | an edit can be reviewed, partly approved and applied |
| R3 | Everything else the plugin had: MCP (list/add/remove/status/login pty/enable), CLI version/update, context budget, API recovery and auto-resume, scheduled messages, background tasks, annotations, rewind/fork, slash commands, image proxy, agent tools (computer-use, web MCP), harnesses (ACP), diagnostics | the parity checklist built from the protocol inventory is fully ticked |
| R4 | Odak UI: tokens and bundled fonts, shell and rail, chat column, composer dock, ask card, review sheet, settings in the new shell | screens match boards 2A/2B/2D at 1440×900 |
| R5 | Workspaces end to end (2C–2G) | create, chat across two projects, review grouped by project, link mid-chat |
| R6 | Retire: remove the Kotlin plugin, the Node backend, the `ai-bridge` launcher, Gradle and plugin packaging; rewrite CLAUDE.md/AGENTS.md/README/docs/CI for the desktop app; installer and updates | one product, one build, CI green |

### 9.1 R4 decisions (Odak UI)

The boards are in [design/](./design/README.md). R4 re-skins and re-arranges the existing React UI; it does not
rewrite it.

1. **Tokens, not a new component kit.** The UI already styles everything through semantic RGB tokens
   (`--surface-*-rgb`, `--text-*-rgb`, `--border-*-rgb`, … in `webview/src/theme/` and `index.css`) that Tailwind reads.
   Odak is a new theme that maps its palette onto those tokens, light by default plus a dark variant with the same
   roles (pine stays the accent, contrast at least WCAG AA). Components keep their Tailwind classes.
2. **Bundled fonts.** Literata (Claude's prose), Instrument Sans (UI), DM Mono (code) from `@fontsource` packages, no
   CDN: the CSP allows no remote origins. Their OFL licences go into the third-party notices.
3. **Native window frame, replaced in feature 064.** R4 kept the OS title bar (snap layouts, accessibility, no
   hand-made window buttons) and made the boards' title row the in-app header. Feature 064 reverses that on Windows
   only: the window is undecorated and `ShellHeader` is the title bar, because two title rows did not feel like a
   desktop app. Edge resizing, the window shadow, snap layouts and the taskbar and Alt+Tab title are kept; Linux and
   macOS keep the OS frame.
4. **One shell.** An app shell wraps the chat routes: the collapsible rail (288px at first, resizable; new chat, the current project's
   sessions from `GET_SESSIONS`, the project switcher from `GET_PROJECTS`, settings at the bottom) and the 880px
   column (the gutters included). The project selector becomes the shell's empty state. Workspaces in the rail and picker are R5.
5. **Switching sessions stays in the window.** A rail click does what the session dropdown does today (load that
   session in this window); "open in a new window" stays available.
6. **The permission request is an inline card** at the end of the stream (board 2A), using the same approval logic
   and keyboard shortcuts as the current panels; only placement and skin change.
7. **Review is a sheet.** The changes bar above the composer opens the review sheet (board 2B): the diff review
   content rendered in a right-hand sheet over 72% of the window, conversation dimmed. `/diff/:id` stays routable
   until R6 decides whether separate diff windows survive.
8. **Settings** are the existing ten pages, restyled and opened inside the shell.
9. **Strings** go through i18n in every shipped locale; nothing from the boards' Turkish demo text is hard-coded.

Order: R4a (theme, fonts, shell, rail, header) first; then R4b (chat column: prose, steps, ask card, composer dock,
changes bar) and R4c (review sheet, settings) in parallel, since they own different page folders.

### 9.2 R2 split

- **R2a, files and host actions** (independent of the session driver, so it runs alongside R1a2): `src/files/`,
  `src/apps/`, `handlers/files.rs`; `LIST_PROJECT_FILES`, `OPEN_FILE`, `OPEN_TERMINAL`, `GET_AVAILABLE_EDITORS`,
  `GET_AVAILABLE_TERMINALS`, `PICK_FILES`, `OPEN_FOLDER_DIALOG`, `SHOW_NOTIFICATION`, `LIST_SYSTEM_SOUNDS`,
  `PLAY_SYSTEM_SOUND`, the Tauri drop event → `NATIVE_DROP_ENTRIES`, and the real `DesktopHost` methods (dialog and
  notification plugins, `notify` watcher).
- **R2b, review** (after R1a2, because it fills the driver's `PORT(R2)` markers): `diffPreview`, `resolveDiff`,
  `hunks`, `partialApproval`, `proposedEdit`, `declinedHunks`, `carryEditAcrossRefresh`, `refreshReview`,
  `refreshOutcomeNotice`, `editedProposalNotice`, `editedFileTracker`, `reviewBase`, `reviewBaseWatch`; `OPEN_DIFF`,
  `GET_DIFF_PREVIEW`, `RESOLVE_DIFF`, `REFRESH_DIFF_PREVIEW`, `REVIEW_BASE_CHANGED`.

### 9.3 R3 split

- **R3a, MCP**: `src/mcp/`, every `*_MCP_*` type, the login PTY, `mcp-container-reclaimer`.
- **R3b, search, notes, background tasks**: `src/search/`, `src/annotations/`, `src/background/`.
- **R3c, CLI update, Windows user environment, account watch**: `src/cli_update/`, `src/user_env/`,
  `src/account_watch/`, `TEST_CONNECTION`.
- **R3d, recovery and timing** (after R1-fix, because it fills the driver's `PORT(R3)` markers): API recovery and
  auto-resume, scheduled messages, rewind and fork (the hidden flags of exception #356), `RESTART_BACKEND`.
- **R3e1, images and agent tools** (independent of the driver, so it runs alongside R1-fix):
  - `src/images/` in the core: `image-summary` (PNG/JPEG/GIF decode, pixel analysis, the text description) and
    `image-ocr` with the engine each OS already has (Windows: `Windows.Media.Ocr` called natively, no PowerShell;
    macOS: Vision through `osascript`; Linux: `tesseract`).
  - A new crate `crates/ai-bridge-agent-tools`, binary `ai-bridge-agent-tools`, replacing `agent-tools.mjs` with the
    same subcommands and flags: `computer-use-mcp [--text-screenshots]` and `web-mcp [--text-screenshots]`
    (`acp-bridge` follows in R3e2). Each is a stdio MCP server, hand-written (JSON-RPC 2.0, one message per line;
    `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`), with the tool names, schemas and
    result texts of the Node servers. The Windows input and capture driver calls user32/gdi32 directly instead of a
    long-lived PowerShell; the window tree uses UI Automation through the `windows` crate. The web tools keep driving
    the installed Chrome or Edge over the DevTools Protocol.
  - The binary sits next to the app executable (`current_exe()`'s folder) in development and is bundled as a Tauri
    sidecar (`bundle.externalBin`) in R6.
- **R3e2, harnesses and the chat side of images** (after R3d, because it also edits `src/chat/`): the ACP bridge as
  `ai-bridge-agent-tools acp-bridge`, `harness-locator`, `harness-sessions`, `harness-launch`, `GET_HARNESS_STATUS`,
  `INSTALL_HARNESS`, the harness catalogues in `GET_CLI_CONFIG`, `agent-mcp-launch` (which agent-tools servers a chat
  gets), the chat-completions image proxy and image summaries for text-only models in the send path.

### 9.4 R5 workspaces: protocol and split

Decided 2026-10-27 (Opus), on top of §8. The two halves meet only through this protocol, so they run in parallel.

**Store** `~/.ai-bridge/workspaces.json`, exactly the §8 shape. Paths are normalised the way `projects.json` normalises
them. Writes are atomic and keep unknown keys. A file that can't be read is never overwritten (porting rule 3).
`hidden: true` marks a workspace made by linking a project from a single-project chat without "save as workspace".
The UI never lists it as a workspace, and its sessions stay in the main project's list. It exists so `--resume` keeps
the link and the chat can still show its project tags when reopened.

**Messages** (add each `MessageType` member to both TS copies and to the Kotlin mirror until R6, with English
comments; done 2026-10-27):

| Type | Payload → answer |
|---|---|
| `GET_WORKSPACES` | `{}` → `ACK {status:'ok', workspaces, sessions}`. Every workspace as stored, hidden ones included (the UI filters them out of lists). `sessions` is the whole `{sessionId: workspaceId}` map. |
| `CREATE_WORKSPACE` | `{name, mainProject, linkedProjects, readLinkedClaudeMd?}` → `ACK {status:'ok', workspace}` or `ACK {status:'error', error}`. The name is trimmed and non-empty. Every path must be an existing folder. The main project may not be among the linked ones. Duplicates are dropped. `readLinkedClaudeMd` defaults to true. |
| `UPDATE_WORKSPACE` | `{id, name?, linkedProjects?, readLinkedClaudeMd?}` → as above. `mainProject` cannot change (the sessions live there), so a different one is an error. |
| `DELETE_WORKSPACE` | `{id}` → `ACK {status:'ok'}`. Its entries leave the `sessions` map, so its chats are listed under the main project again; nothing on disk is deleted. |
| `LINK_PROJECT` | `{sessionId, workingDir, project, saveAsWorkspace?, name?}` → `ACK {status:'ok', workspace}`. A session already in a workspace gets the project added to that workspace. Otherwise a new workspace is made with main `workingDir` and linked `[project]`: visible when `saveAsWorkspace` (named `name`, else "<main> + <project>"), hidden otherwise. The session is mapped to it. `saveAsWorkspace` on a session whose workspace is hidden makes that workspace visible under `name`. The next `SEND_MESSAGE` restarts that session's CLI with `--resume` and the new `--add-dir` list, the same re-check path a changed permission mode uses. |
| `GET_GIT_STATE` | `{workingDir}` → `ACK {status:'ok', branch, changedFiles}`. `branch` is `git rev-parse --abbrev-ref HEAD` or null; `changedFiles` is the line count of `git status --porcelain --ignore-submodules=all`, run with the guards of "Settled during R5a" below. Not a repository → `{branch:null, changedFiles:0}`; a repository whose filter drivers cannot be listed or blanked → `{branch, changedFiles:0}`. `git` is started by the hardened builder of "Settled during R5a" below (rule 7). Used by the review sheet's project headers (2E). |
| `WORKSPACES_UPDATED` (push, all windows) | `{workspaces, sessions}`, the same shape as `GET_WORKSPACES`, after every change. |

**Changed messages:**
- `SEND_MESSAGE`, `CREATE_SESSION` and `PREWARM_SESSION` take an optional `workspaceId`. When a session first sends, the
  core maps it to that workspace. From then on the session's mapping decides, not the payload.
- When the CLI starts for a mapped session, `ensure` passes `--add-dir <path>` for each linked project, and
  `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1` when `readLinkedClaudeMd` is on. The cwd stays the main project.
- `GET_SESSIONS` takes an optional `workspaceId`:
  - With it, the answer is only that workspace's sessions, and `workingDir` must be its main project.
  - Without it, sessions mapped to a visible workspace are left out (sessions of a hidden one stay). That is the user's rule: workspace chats are
    listed only under the workspace.
  - Entries are never edited. This is the "view" exception of the data-preservation rule, and every session stays
    reachable under its workspace.
- `LIST_PROJECT_FILES` is unchanged. The UI asks once per project of the workspace and tags each result.

**R5a, backend.** `src/workspaces/` (store, service, the `ensure` hook, `GET_SESSIONS` filter, git state), the handlers,
the push, and the `ensure.rs` / argv change. Tests run on the fake CLI: it checks the argv (`--add-dir`), the env var, the
restart on `LINK_PROJECT`, the session filter and round trips of a file with unknown keys.

**R5b, UI** (boards 2C–2G, `docs/desktop/design/`):
- the create dialog (the board's "Komut satırı karşılığı" line was dropped later; the main project is a field of its own,
  started from the project the dialog was opened on and never guessed);
- workspace rows above projects in the rail and the picker, with the glyph;
- the workspace chip in the header;
- project tags on steps and paths (`[project] relative/path`, colours from the brief, assigned per project in a stable
  order);
- the place on the permission card (the project that contains the file path, or the leading `cd "<path>" &&` of a Bash
  command), with the full command;
- "N projede M dosya" on the changes bar;
- the review sheet grouped by project with branch and state (`GET_GIT_STATE`);
- the `@` menu: a group per linked project, a group for unlinked known projects with "Bağla ve ekle" (`LINK_PROJECT`),
  and the "Çalışma alanı olarak kaydet" checkbox.

All new strings go in the nine locales.

**Settled during R5a** (Opus, 2026-10-27):
- `CREATE_SESSION` carries no session id, so its `workspaceId` is accepted and ignored. The first `SEND_MESSAGE` maps
  the session. `PREWARM_SESSION` starts the CLI with the named workspace's list but maps nothing.
- An unknown `workspaceId`, or one whose main project is not the chat's `workingDir`, is ignored with a warning: the chat
  runs as a plain project chat. An unreadable `workspaces.json` fails the send.
- `saveAsWorkspace` without `name` names the workspace "<main> + <a>, <b>", using folder names.
- A linked folder that no longer exists is skipped at launch with a warning and kept in the store. When it comes back,
  the launch fingerprint changes and the CLI restarts with it.
- `REWIND_CODE` and fork pass the same `--add-dir` list and env var, so a rewind covers every project of the workspace
  (board 2E). A fork copies the source session's mapping. `DELETE_PROJECT` and `DELETE_SESSION` drop the mappings of the
  sessions they delete.
- Every `git` the core starts goes through one hardened builder (`vcs::safe_git::SafeGit`; callers today are
  `GET_GIT_STATE` and the `@` file index's `git ls-files`), because a project's own git config and hooks can name
  programs for `git` to start (rule 7), and patching it option by option was an arms race (the filter, submodule, LFS
  and lazy-fetch holes each came from the validations). The builder turns the repository's say off as a whole:
  - `git` is resolved on PATH in process and never looked for in the project (rule 7b);
  - env `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL` = an empty file the app owns (a random-named, private folder
    under the system temp folder, made on first use and removed at shutdown; the user's real global config is never
    read, written or copied), so only the repository's own config is read;
  - env `GIT_NO_LAZY_FETCH=1`, `GIT_ALLOW_PROTOCOL=` (set and empty: no transport at all, and it outranks every
    config-level protocol setting, a repository's own `protocol.file.allow=always` included, so a lazy fetch that a
    git older than 2.44 still tries fails closed instead of starting the repository's `uploadpack`),
    `GIT_OPTIONAL_LOCKS=0` (no index lock, no rewrite of the index, so no `post-index-change` hook),
    `GIT_TERMINAL_PROMPT=0`, empty `GIT_ASKPASS` and `SSH_ASKPASS`;
  - removed from the inherited env: `GIT_CONFIG_PARAMETERS`, `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_*`,
    `GIT_CONFIG_VALUE_*`, `GIT_DIR`, `GIT_WORK_TREE`, `GIT_EXTERNAL_DIFF`, `GIT_EXEC_PATH`, and `GIT_CONFIG`,
    `GIT_CONFIG_SYSTEM`, `GIT_COMMON_DIR`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
    `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_SSH`, `GIT_SSH_COMMAND`, `GIT_PROXY_COMMAND`, `GIT_PAGER`;
  - the global option `--no-pager` (not `core.pager=cat`, which needs a `cat`) and `-c core.fsmonitor=false`,
    `core.hooksPath=<an empty folder the app owns>`, `protocol.allow=never` (a second line behind
    `GIT_ALLOW_PROTOCOL=`), `core.sshCommand=`, `credential.helper=`, `diff.external=`;
  - every filter driver (`filter.<name>.clean|smudge|process|required`) that `git config -z --show-scope
    --get-regexp` lists is blanked with `-c`, **whatever its scope** (a driver the system config defines, git-lfs,
    runs `lfs.extension.<n>.clean` out of the repository's config). The listing runs with the same env and flags, so
    only the repository's drivers appear. If the listing fails, or a driver name cannot be written as `-c key=value`
    (it holds an `=`), the real command is not run and the answer is "unknown" (`GET_GIT_STATE`: `{branch,
    changedFiles: 0}`); the branch is read by `rev-parse`, which reads no file through a filter;
  - `status` keeps `--ignore-submodules=all`, so a submodule's own config and filters are never consulted;
    `ls-files` gets the same env and flags; each command is bounded in time and output.

  Accepted costs: an LFS file whose timestamp changed may be counted as changed (git-lfs is not asked); a partial
  clone with missing blobs gives an unknown count; a repository owned by another account that needs `safe.directory`
  from the user's global config gives an unknown state, or no `git ls-files` (the `@` menu then falls back to the
  directory walk); and the user's global ignore file no longer hides files in the `@` menu. Tests
  (`tests/safe_git.rs`, `tests/workspaces.rs`, `tests/files_host.rs`) prove each trap fires for a plain `git` and
  does not for the builder: an fsmonitor command (status and ls-files), a filter driver, a submodule's filter, an LFS
  extension (driver in the repository's config and in a system-style config), a partial clone's `uploadpack`, a hook
  in `.git/hooks` and one under `core.hooksPath`, the user's global config, and a planted `git.cmd`.
- No ACP harness takes extra roots, so a harness chat gets no linked projects: the ACP bridge's `parse_bridge_args`
  drops `--add-dir` and logs a warning naming the directories. The webview says so: when the chat's runtime is a
  harness, the `@` menu hides the "not linked" group, and the footer (and, in a workspace window, an input banner) say
  that linked projects are used only with Claude Code and the built-in agent. If a harness gains a real extra-roots
  option, map the list there.
- Store hygiene, once per run at app start (`workspaces::tidy_at_start`, spawned by `Services::start` so the core's
  tests cover it): a mapping whose session has no transcript in the main project's Claude folder and no harness session
  file is dropped, and then a hidden workspace with no mapped session left is deleted. A visible workspace is never
  deleted automatically. The tidy only drops what it can be sure of: it does nothing when the global settings file has
  a problem (unreadable or invalid, so the lookup of the Claude folder fell back to the defaults), skips a project
  whose own settings file has a problem, and judges a session only when its main project's sessions folder exists under
  the Claude folder the lookup found (an unplugged drive is not "no chats"). An unreadable `workspaces.json` is left
  alone, and unknown keys are kept.
- A new chat that is linked and saved moves its window into the workspace (`workspace=` in the URL). The chat's
  reserved session id (the one `PREWARM_SESSION` started a CLI for, and the one `LINK_PROJECT` mapped) goes with it in
  the router state (`keepPendingSession`), so the first send uses it: one CLI, no orphan mapping.
- To check against the real CLI (the user runs it): a rewind of a linked-project edit, and `--add-dir` with
  `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1` loading the linked `CLAUDE.md`.

### 9.5 R6 split: retirement, docs, installer and updates

Decided 2026-10-27 (Opus). Validators work on snapshot copies that still hold the Node backend, so R6a and R6a-ui run
while the R3/R5 fix re-validation runs; any further fix round lands on top of R6a. After R6 the reference is the last commit that still has it (`git show
HEAD:backend/...`); nothing on this branch is committed before R6 lands.

**What stays a public contract.** `~/.ai-bridge` and every file in CLAUDE.md's table keep their names (the desktop
app reads them). The plugin's
update feed and the standalone runtime archives stop getting new versions. Plugin users keep the last plugin version,
and `ai-bridge` launcher users keep their installed runtime (`ai-bridge uninstall` still works from the installed
copy). The final plugin release note, which the user publishes, points to the desktop app.

**R6a: retire the code** (one Sonnet agent; owns everything outside `webview/src` and the docs):
- Delete:
  - `src/` (Kotlin plugin), `backend/` (Node), `cli/` (the `ai-bridge` launcher and its bats suite);
  - `build.gradle.kts`, `settings.gradle.kts`, `gradle/`, `gradlew`, `gradlew.bat`, `build/`;
  - `distribution/` (plugin update repository);
  - the IDE/JCEF scripts in `scripts/` (`all-build-run-ide.sh`, `benchmark-jcef.mjs`, `benchmark-startup.mjs`,
    `ide-performance-launch.mjs`, `jcef-*`).
  - Keep `scripts/zombies.sh` if it still applies to desktop processes; otherwise delete it.
- Keep `scripts/resolve-python.sh` while `source-zip` needs Python, and move its bats test under `scripts/test/` with a
  vendored bats (or drop bats if nothing else needs it). Rework `clear-cache.sh` for the new outputs.
- `scripts/build.sh` keeps:
  - `wv-*`, `desktop-*` and `source-zip` (AGPL corresponding source, now of the desktop app);
  - a new `release-desktop` (R6c);
  - `clear-cache`.
  The Gradle, plugin, backend, launcher and standalone commands go, and `-h` lists only what remains.
- Version: the single source becomes `[workspace.package] version` in `desktop/Cargo.toml` (0.13.0).
  - `tauri.conf.json` omits `version`, so Tauri reads the app crate's Cargo version.
  - `desktop-version` writes it to `webview/package.json`.
  - `gradle.properties` goes.
- Sidecar: add `externalBin` only in a `src-tauri/tauri.bundle.conf.json` that `desktop-build` merges with
  `tauri build --config`. `desktop-build` first builds `ai-bridge-agent-tools` in release and copies it to
  `src-tauri/binaries/ai-bridge-agent-tools-<target-triple>[.exe]`. Dev, test and clippy builds never list a sidecar.
- MessageType:
  - `backend/src/shared` goes with Node, so `webview/src/shared/message-type.ts` is the only copy (the generated Rust
    enum reads it).
  - Remove members that no remaining code sends or handles (Node↔Kotlin JSON-RPC, IDE-only).
  - Grep the webview and `desktop/` for each member before removing it.
  - `MessageTypeParityTest` goes with Kotlin.
- CI (`.github/workflows/ci.yml`):
  - Windows and Ubuntu: `wv-lint`, `wv-test`, `desktop-lint`, `desktop-test`.
  - Node 24 with the `packageManager` pnpm; Rust 1.88.0 with rustfmt and clippy.
  - The Ubuntu Tauri build dependencies (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`,
    `libssl-dev`, `patchelf`).
  - Actions stay pinned by commit SHA like today.
- `.gitignore` and `.gitattributes` follow the new tree.

**R6a-ui: retire the webview's other transports** (a parallel Sonnet agent; owns `webview/src` only):
- Remove:
  - the WebSocket connector, pairing and auth token;
  - the JetBrains and browser adapters and `ClientEnv` branches;
  - IDE-only settings rows and UI (IDE diff viewer, IDE root, selection chip, tool-window host mode, JCEF DevTools
    wording).
- The desktop path through `TauriConnector` / `DesktopAdapter` must stay byte-for-byte the same in behaviour; the tests
  of removed code go with it. It coordinates MessageType removals with R6a through the coordinator, not by editing
  `desktop/`.

**R6b: documentation** (Sonnet, after R6a and R6c):
- CLAUDE.md and AGENTS.md: rewritten for the desktop app, still identical below `## Project Overview`.
  - Keep the core principles, recorded exceptions, data preservation, naming and the `~/.ai-bridge` rules.
  - The Bridge section becomes the Host trait (§4).
  - The build table lists the remaining commands.
  - The Marketplace and Plugin Verifier sections go.
- README, CONTRIBUTING and COMMUNITY_NOTICE (keep the fork history).
- `logging.md` (`desktop.log`).
- `docs/README.md` index, adding `docs/desktop`.
- The `.claude/skills/*` that name plugin commands (build, precheck, deploy, release-monitor, pr-checklist).
- The WSL notice wording.
- `docs/reports/` and the principle-exception records are history and stay as written.

**R6c: installer and updates** (Sonnet, after R6a):
- Installer: the NSIS setup from `desktop-build`, installed per user (no admin prompt), with Start-menu entry and
  uninstaller; WebView2 bootstrapper as Tauri configures it. macOS and Linux bundles are not in R6; the code builds on
  them, and CI tests them.
- Updates:
  - Use `tauri-plugin-updater` at a release compatible with Tauri 2.11 and Rust 1.88, with signed update archives.
  - Feed: `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json` (Tauri's static JSON
    format), the `latest.json` of the GitHub release marked Latest (since 2026-11-03; see CLAUDE.md).
  - The public key lives in `desktop/src-tauri/tauri.updater.conf.json`, merged like the bundle config.
  - The private key is the user's: they create it with `tauri signer generate` and keep it outside the repository.
    `release-desktop` reads it from `TAURI_SIGNING_PRIVATE_KEY`.
  - Without a public key the app builds and runs with updates switched off. Settings › Updates & about then says so;
    there is no error.
- Update UI:
  - A global-only setting (check on start, default on), plus "Check for updates" in Settings, beside the version. Under
    it stands how the last check ended and when, whoever asked for it.
  - When an update is found, a card above the user's name in the session rail offers "Install and restart"; a top banner
    does while the rail is away. After the update the card leads to the release notes.
  - Nothing downloads or installs without that click, unless `autoInstallUpdates` (global, default on) is on:
    then the core installs it by itself once the app is idle (below, and
    [the feature doc](../features/210-install_updates_when_idle/en.md)).
- `release-desktop --notes <file>` and `release-desktop --publish`, the counterpart of the old `release-site`:
  - The first builds the setup and its `.sig` and writes the link to the source and the feed (`latest.json`) into `dist/` only.
  - Only `--publish` uploads them, as GitHub release `v<ver>` of `Birkankader/ai-bridge-releases`, and the user gives that
    go-ahead.
- Not in R6:
  - Windows code signing (Authenticode; SmartScreen will warn until the user has a certificate).
  - A store listing.

**R6c as built** (2026-10-28; where it differs from the decisions above, and why):
- `tauri-plugin-updater` 2.12.0, the newest that builds with Tauri 2.11 on Rust 1.88 (2.13 needs Tauri 2.12). Used
  from Rust only; the capability file grants the webview none of its commands. `requireSignedVersion` is **on** (changed
  in R7a). R6c left it off on the belief that the Tauri CLI 2.11.5 records no version in a signature; that was wrong.
  A setup signed by `tauri build` carries `version:<ver>` in the signed trusted comment (checked in R7a on a real signed
  build with a throwaway key: `timestamp:...<TAB>file:AI Bridge_0.13.0_x64-setup.exe<TAB>version:0.13.0`), and the plugin
  (`updater.rs`, `verify_signed_version`) compares it with the version the feed announces. The feed is unsigned, so a
  response that paired a new version with an older release's valid signature would otherwise be a downgrade; with the flag
  on, a signature that carries no version is refused too (one made by hand with `tauri signer sign`, which records none).
  `tauri.updater.conf.json.example` sets it, and `updater_conf_check` in `release-desktop.sh` refuses a config without it.
- The Host has `download_update(progress)` and `install_update()` instead of one `install_update(progress)`. On Windows
  the installer ends the process without the exit path, so the CLIs must be gone first, and the order matters: look for
  running work (`busy`); download and verify while the app is untouched; **raise the installing gate and then** look for
  work that started meanwhile (`busy` again, the gate is lowered, the download is kept); then end the CLIs with
  `Services::restart_core` (not `shutdown_all`, which closes the queue for the rest of the run, and an installer that cannot
  start would leave a dead app); then save the windows and install. `UPDATE_PROGRESS` also carries `{ phase: 'busy', reason,
  count? }` and `{ phase: 'failed', error }`, so a stop after the ACK reaches the windows.
- **The installing gate** (R7c, extended in R7d, R7e and R7f; `app_update::InstallGate`, `Services::install_gate`). R7a made `is_busy` look
  at a CLI update, a harness install and an MCP sign-in, but the look was a moment: a `SEND_MESSAGE`, `UPDATE_CLI`,
  `INSTALL_HARNESS` or sign-in that began while `restart_core` and the save ran could be cut off by the installer (a
  half-written global `claude`, a lost reply). So the gate goes up before the second look and is lowered only when the install
  does not go ahead (work turned up after all, or the installer could not start); on a hand-over it stays up. While it is up
  these are refused with an ordinary error ACK, `{ status: 'error', error: 'An update is being installed.', reason:
  'updateInstalling' }`, and change nothing:
  - `SEND_MESSAGE` (the webview shows "An update is being installed. Your message was not sent." and keeps the draft),
    `PREWARM_SESSION`, `CREATE_SESSION`, `UPDATE_CLI`, `INSTALL_HARNESS`, `AUTHENTICATE_MCP_SERVER`, `REWIND_CODE` and (R7e)
    `ADD_MCP_SERVER`, `REMOVE_MCP_SERVER` and `CLEAR_MCP_SERVER_AUTH`, which run `claude mcp add-json`, `remove` and `logout` and so
    write the CLI's configuration;
  - `SEND_CONTROL_REQUEST`, in two cases only: a request that would **start a CLI** (a chat with no session yet, where a
    first-act `/btw` or `/reload-plugins` would spawn one) and, on a live session, **any subtype that is not on an explicit
    allowlist of state-only subtypes** (R7e; R7d refused only `side_question`). The allowlist,
    `handlers::chat::STATE_ONLY_SUBTYPES`, is what only changes or reads the state of a session, and what the installer can cut
    off at no cost: `interrupt`, `stop_task`, `set_model`, `set_permission_mode`, `set_max_thinking_tokens`, `mcp_status` and
    `get_context_usage`. The app sends `stop_task` here (`SET_MODEL`, `SET_PERMISSION_MODE` and the interrupt are other
    messages); `set_max_thinking_tokens` is the CLI's own. As the CLI (2.1.300) does them: `mcp_status` only reads, from the
    CLI's list of connections; `get_context_usage` defaults to `detail: 'full'`, which makes one read-only call to the token-count
    API, writes nothing, starts no tool and generates nothing, so cutting it off costs one figure. (R7f: `reload_plugins` was on
    the R7e list and is off it. It can install the plugins forwarded to the session and applies the difference in MCP servers, so
    it writes files and starts and stops child processes, which an installer must not cut off halfway.) Refused with the
    `updateInstalling` answer: `side_question` (a model call; the busy check does not count it as a `reply`, because it is
    written to the CLI's stdin outside the task queue and never sets `streaming`), `reload_plugins` (`/reload-plugins`),
    `rewind_files` (writes files), `mcp_message` (may run a tool), and every subtype this list does not name, the ones the CLI
    learns later included. The webview treats the refusal like a request that was not sent (`ack.sent` is not `true`) and falls
    back to the text path (`runControlRequestCommand` sends the command with `SEND_MESSAGE`), which the gate refuses in its turn
    with the same `updateInstalling` answer, so the banner explains it: "An update is being installed. Your message was not
    sent." (pinned in `ChatStreamContext.updateInstalling.test.tsx`);
  - a due scheduled message is not handed to a window (it waits and is looked at again every 2 s, so it goes out if the install
    is given up and stays in its file if not).

  The handlers look first, so that nothing has been changed when they answer; the guarantee is the look in the same critical
  section that registers the work, under the lock the busy check reads it through: the task queue (`TaskLimiter::admit`), the CLI
  updater (after it holds `update_lock`, which `is_updating` tries), the harness installer and the MCP sign-in (where they add
  their run to the registry), a file rewind (`RewindRuns::begin`, called just before `claude --rewind-files` starts, which
  checks the gate and counts the run under the lock `in_flight` reads) and (R7e) a write to the CLI's MCP configuration
  (`McpServices::config_writes`, the same `GatedRuns` type that `RewindRuns` now is an alias of; the handler calls `begin` just
  before `claude mcp add-json`, `remove` or `logout` starts and holds the run until the CLI has ended). A start either registered
  before the gate went up, and the busy check sees it, or it sees the gate. **Two starts are not covered by that guarantee**, because they register nothing
  the busy check reads: `PREWARM_SESSION` and the CLI start of `SEND_CONTROL_REQUEST` look at the gate only at the door of their
  handler. A prewarm that passed the door just before the gate went up may therefore start an idle CLI after `restart_core` has
  run; the installer stops it when it replaces the app. It has no turn and has written nothing, so nothing is lost. (The same
  holds for a side question that was written to a live CLI just before the gate went up: it costs one answer, no file.)
  **Read-only probes stay as they are** (R7e): `claude --version` (`cli_version`), the `initialize` request of `GET_CLI_CONFIG` and
  the `mcp list` / `mcp get` of `GET_MCP_SERVERS` are neither refused by the gate nor counted by the busy check. They are short,
  write nothing, and an install that cuts one off costs the answer, not a file.
  **Child processes that still start while the gate is up** (R7f lists them so that no one has to find them again; none writes the
  CLI's configuration, and the installer cutting any of them off is harmless):
  - `GET_MCP_SERVER_TOOLS`, when no live CLI answers for the workspace, opens the app's own MCP connection
    (`mcp::tools::connect_and_list_tools`), which spawns a stdio server or connects to a remote one, runs `tools/list` and closes.
    The child is tracked in `LiveChildren` (so the app's exit ends it) and each step ends at `TOOLS_TIMEOUT` (15 s). It reads a
    list; what the server itself does while it runs is what it does whenever the CLI connects to it.
  - `RECONNECT_MCP_SERVER` (the "reconnect" button) runs `claude mcp get <name>` (12 s limit), which connects to the server to
    report on it, and for a failed remote server one plain GET to its URL (5 s limit) to name the cause. Neither writes anything.
    The `mcp get` of the server list is the one counted as read-only above; reconnect is the same command started by a click
    instead of a list refresh.
  - The Docker reclaimer (`mcp::reclaimer`) runs `docker` when a CLI exits, `restart_core` included, to remove the containers the
    CLI left behind. The containers are noted on the CLI's registry entry while it runs, so a call that is cut off leaves them
    noted, and the next start's sweep (`remove_containers_by_id`) removes them; a container is removed only when its image and
    arguments match a configured server. It does nothing at all when no `docker` MCP server is configured.
  - `cli_version` (`claude --version`) and the `initialize` probe of `GET_CLI_CONFIG` are the two probes named above: short,
    read-only, and an install that cuts one off costs the answer.

  `SET_MCP_SERVER_ENABLED` is the one write to `~/.claude.json` that is not a child process: the app does it itself, as an atomic
  write (a temporary file that replaces the old one), so an install cannot leave a half-written file; it is not gated.
  A panic anywhere in the install's task (`restart_core`, the host's `save_window_state`, a broadcast) is caught by tokio
  there, so an `InstallGuard` lowers the gate, clears `installing` and pushes `{ phase: 'failed', error }`; it is disarmed as
  soon as the steps return, whatever they return, because the hand-over keeps the gate up on purpose and `busy` and `failed`
  have their own push. R7e: the guard is built in `start_install`, where `installing` is set and before the task is spawned, and
  moved into the task (it owns an `Arc<Services>`), so a task that is dropped before its first poll (the runtime shutting down
  with it queued) clears `installing` too; R7d built it inside the task, which such a task never ran. Pinned by
  `app_update/tests.rs` (the order, each refusal, each lock, the guard: a panic in `restart_core` through the test-only
  `Services::restart_core_hook`, in `save_window_state`, in the download, and a task dropped unpolled),
  `tests/update_gate_control_requests.rs` (each allowed subtype goes through; `side_question`, `reload_plugins`, `rewind_files`,
  `mcp_message`, an unknown subtype and a request without a subtype are refused; a first-act request is refused for starting a CLI), `tests/update_gate_mcp_config.rs` and `tests/rewind_fork.rs`.
- **`busy` always says why** (R7c). `INSTALL_UPDATE` answers `{ status: 'busy', reason, count? }`, and the `busy` push has the
  same fields; `reason` is `'reply'` (streaming or queued), `'cliUpdate'`, `'harnessInstall'`, `'mcpSignIn'`, `'rewind'`
  (R7d: a `REWIND_CODE` is restoring files, "Files are being restored"), `'mcpConfig'` (R7e: an `ADD_MCP_SERVER`,
  `REMOVE_MCP_SERVER` or `CLEAR_MCP_SERVER_AUTH` is writing the CLI's configuration, "An MCP server setting is being saved") or
  `'backgroundTasks'` with `count`. Background
  tasks are what `WorkflowProgressTracker` counts as running: `run_in_background` commands, backgrounded agents and workflows,
  in every session; a CLI that closed has none. They **do not block an install by themselves**, because a dev server can run
  for ever: the banner says "N background tasks will be stopped" and offers "Install anyway", which sends
  `INSTALL_UPDATE { allowBackgroundTasks: true }`, and the install then ends them with the CLIs.
  The flag changes nothing for the other six reasons: a reply, a CLI update, a harness install, an MCP sign-in, a rewind and an
  MCP configuration write are never forced. The copy names the reason in all nine locales (`aibridge:updates.busy*`, `installAnyway`, `refusedSend`).
- Every check that asked the feed ends with `UPDATE_CHECKED { checkedAt, checkError? }` to every window, after the
  `UPDATE_AVAILABLE` of what it found: most checks (at start-up, every 4 hours, after a change of channel) are asked for by
  no window, and Settings still says how the last one ended.
- `CHECK_FOR_UPDATE { cached: true }` answers from what the last check found, without asking the feed, with the fields of
  `UPDATE_CHECKED` once a check was made: a window opened or reloaded after the pushes learns of the update and of the check
  that way. `GET_VERSION` also says `updatesConfigured`.
- `checkForUpdatesOnStart` and `autoInstallUpdates` are global-only like a program setting but are not one:
  `settings::APP_WIDE_KEYS` beside `LAUNCH_KEYS`, and `GLOBAL_ONLY_SETTING_KEYS` in the webview lists both.
- **The automatic install** (`app_update/auto.rs`, 2026-12-10). A task of the core ticks every minute while a feed is
  configured. With `autoInstallUpdates` on it checks the feed again every 4 hours, and it starts the same install as the
  click (`app_update::start` with `Mode::Automatic`) once an update is announced and the app has been idle for 15
  minutes. Idle means two clocks are both 15 minutes old:
  - `used`: the last `REPORT_USER_ACTIVITY`, which a window sends at most once a minute on a key, pointer or wheel
    (`useReportUserActivity` in `AppUpdateProvider`, a paired device's page included).
  - `worked`: the last tick that found work. Work is any `busy_reason` (background tasks counted, never given up), a
    Board review that is reading a pull request, or a program other than a shell under a shell of the terminal panel, or a project's command running there
    (`terminal::programs`: a Toolhelp snapshot on Windows, `ps` elsewhere; a list that cannot be read counts as busy).
  The last look before the installer, after the download, refuses an automatic install when the person came back after
  it started or work is in the way. It then pushes `{ phase: 'postponed' }`, which puts the window's banner back to its
  offer without a message, and lowers the gate. An automatic install that failed is not tried again by itself for an
  hour. A click during an automatic install is answered `ok` and follows it, as during a clicked one. Native
  background processes (`native.processes`) now count as `backgroundTasks` for the click too.
- `desktop-build` merges `tauri.updater.conf.json` (public key and feed, committed) whenever it exists, and adds
  `bundle.createUpdaterArtifacts` through a generated `desktop/target/tauri.updater-artifacts.conf.json` only when
  `TAURI_SIGNING_PRIVATE_KEY` (the key text, or the path of its file; `tauri build` ignores `..._PATH`) is set, so a clone
  of the repository builds without the private key. `tauri build` takes `--config` more than once, merged in order.
- `release-desktop` writes the feed into `dist/` only (`dist/release-<ver>.feed.json`, or `.beta.feed.json` for a beta),
  refuses before building, and never runs `--publish` on its own; `--publish` makes GitHub release `v<ver>` of
  `Birkankader/ai-bridge-releases` (until 2026-11-03 the runs staged into, and pushed, the website checkout instead). Its logic
  is `scripts/release-desktop.sh`, tested by `scripts/test/release-desktop.test.sh` (`build.sh script-test`) against a
  stand-in for GitHub (a fake `gh` and a fake download) and temporary git repositories, so nothing reaches the network.
- The installer: `bundle.licenseFile` shows the AGPL text on the interactive install page (the passive update skips it),
  `installerIcon` is the app icon, and a test pins `installMode: currentUser`, no custom NSIS script and the identifier,
  which is all the uninstaller can delete (`%APPDATA%` and `%LOCALAPPDATA%` of the identifier, never `~/.ai-bridge`).

**R6b as built** (2026-10-28):
- CLAUDE.md and AGENTS.md describe the desktop app and stay identical below `## Project Overview`. The Bridge section is now
  "The Host Trait Is the Only Two-Way Path Between Environment and Core" and names its old title, because code comments
  still cite that one.
- README (English), CONTRIBUTING, COMMUNITY_NOTICE, `logging.md` (`desktop.log` and `webview.log`), `docs/README.md`, both
  issue templates and the seven project skills were rewritten for the desktop app. `docs/build-env-injection.md` was
  deleted: the `_`-prefix bake-in went with the Node backend, and `.env.example` says what is left.
- Copy: the About page's version rows ("App Version", "Web View"), its independence text, the command palette ("Copy UI
  log", "Restart backend"), the quick requests and the review starter (they work on a file the user mentions, since there is
  no editor selection), and the WSL notice in the webview and the core, which no longer sends the user to the retired
  launcher.

**Final validation** (Opus, after R6): the whole PARITY checklist against the last commit that has Node and Kotlin.
- A clean clone builds and tests with only `build.sh`.
- CI is green on both systems.
- The installer installs, runs, updates from a local test feed, and uninstalls without touching `~/.ai-bridge`.

### 9.6 R7a: window restore, window titles, the tray, the release flow

Decided 2026-10-28 (Opus), built by Sonnet. Where the code is: `ai-bridge-core/src/desktop_state/` (the rules) and
`desktop/src-tauri/src/window_state.rs` (what is read from Tauri, and the windows opened from the file).

**Window restore** (`~/.ai-bridge/desktop-state.json`, `{ "version": 1, "windows": [{ route, x, y, width, height,
maximized, minimized? }], "updateRestart"? }`, physical pixels):
- `minimized` is written only when true. `updateRestart` is the time in milliseconds of the save the core asks for just
  before an update's installer. It stays on every later write of that run, and a start up to 5 minutes later shows the
  windows that were minimized minimized (`windows::minimize_when_shown`). Any other start shows every window.
- The core owns the format and its leniency (`desktop_state::load`: a missing or empty file is "nothing to restore", an
  unreadable one, a version it does not know or `windows` that is not a list is moved to `desktop-state.json.bad` and read as
  nothing, one bad entry drops that window only, at most 16 windows), the allowlist of pages (`restorable_route`: `sessions/new`,
  `sessions/<id>`, `settings`, `settings/<x>`, with a query of `workingDir`, `workspace` and `rootUp` only, and **`workingDir`
  required** (R7c: the page sends a window without a project to the project selector, so such a route used to be restored,
  moved away and dropped from the file; `row` is gone, the webview never wrote it); a segment that is `.` or `..` is refused
  **however it is written** (`%2e%2E`, in any mix); never `diff/...`, never the project selector), the merge and the closing
  rule (`WindowTracker`), the debounce and the monitor fit (`place`). The app crate reads facts and opens windows. Writes are
  atomic and keep unknown keys.
- **The page.** `WebviewWindow::url()` follows the page's `history.pushState` on WebView2 (found with a real run: a route
  pushed by the page was in the file after the next window event, without a reload), and the route of a new chat becomes
  `sessions/<id>?workingDir=...` after its first send (the page navigates). So no `MessageType` and no change in the page. The
  route lags until the next window event (a focus change, a move, a resize), which is what the file is written on.
- **Closing rule** (the browser's): closing a window while other restorable windows are open removes it; closing the last one,
  quitting and the updater's install keep what was open. Only `CloseRequested` closes: a page's own `window.close()` makes wry
  destroy the window without tao's event, and the app never does that.
  **The grace period** (R7c, `CLOSE_GRACE` = 2 s). A log-off or a shutdown may close the windows one by one, and each of those
  closes looks like the user closing a window; if each removed its window, only the last would come back. So a close that
  leaves other windows open writes the file at once (with the window still in it) and removes the window only after 2 s. If
  another close, the exit of the app or the updater's save comes within that time, the removals that waited are cancelled and
  every window stays, and so does each close that follows as long as they keep coming within 2 s of the one before. If the
  process dies inside the 2 s the file still holds the window, which is the same outcome. At the end of the period the rule is
  applied again: the last window stays. The cost: closing two windows within 2 s brings both back.
- **When it is written.** `Moved`, `Resized` and `Focused` only tell the tracker (`touch`); the timer reads every window
  500 ms after the last report. Reading at the moment of the event is wrong: a window being maximized reports the screen's
  place a moment before it reports that it is maximized, so the normal place was overwritten (seen in the first E2E run). While
  a window is maximized or minimized the file keeps its last normal place. `CloseRequested` reads every window, applies the
  rule and writes at once; the exit path flushes; the install path calls `Host::save_window_state`.
- **Writes that overtake each other** (R7c, `desktop_state/tracker.rs`). A write is a snapshot of the list taken under the same
  lock as the decision it follows (the timer's generation check, a close, a save), tagged with the generation it was taken at,
  and the file asks inside its own turn (`file::save_if`) whether a newer snapshot was written meanwhile: a timer that was slow
  cannot put its older list over a close. The removal of a window and the move of the generation are one lock, so a timer cannot
  merge its facts in between. Pinned with injected interleavings (a pause between the snapshot and the file; no sleeps).
  R7d: the end of a grace period takes a snapshot of its own, which also makes a waiting debounce timer obsolete without
  having read the windows. A move reported in the last 500 ms of the period was then never written (until the next window
  event, so not at all if the process was killed first). `grace_elapsed` therefore armed a new timer after its write when a
  change was waiting; that timer reads only the windows that are open, so the closed one cannot come back. R7e: a timer that
  had already fired and was reading the windows (it has cleared `waiting`) was not seen that way, and its facts were dropped by
  the generation check: a race one read wide. `grace_elapsed` now always arms the timer after a removal that wrote, whether or
  not one waited; it costs one extra read and write. Pinned by `a_move_whose_timer_is_reading_the_windows_when_the_period_ends_reaches_the_file`.
- **Placement.** A window comes back where it was when 100 x 100 px of its title area (the top 100 px strip) lie on a monitor
  that exists now; else it is centred on the primary monitor at its saved size, within that monitor and above the minimum
  size (the minimum is raised to physical pixels with the monitor's scale). A window that comes back where it was is **fitted**
  (R7c): its size is cut to the work area of the monitor that holds most of its title area (not below the minimum) and its
  place is pulled back so that it lies on it. Without that a size saved on a 4K screen opened beyond a 1080p one (a saved
  32767 x 32767 window opened at 32785 x 32814). The monitors are work areas (the screen without the taskbar). The saved size is
  the inner one and the place the outer one, so the fit counts the window's frame (title bar and borders: 18 x 47 px on Windows
  11 at 125 %, measured as `outer_size - inner_size` of the hidden window once it is built; `Defaults::frame`): the first E2E run
  of the fit cut the page to the work area and left the bottom 47 px of the window under the taskbar. A window that spanned two
  monitors comes back inside one of them. It is built hidden, put in place (position first) and shown, maximized when it was.
- **Labels.** The first restored window takes `main`, the others get fresh panel ids; the first window on the settings takes the
  label `settings` (the settings window is a singleton found by its label), and the next window takes `main`.
- **A conversation that is gone.** The page already handles it: `SESSION_LOADED { notFound }` moves the window to a new chat of the
  same project (pinned by a `SessionLoader` test, seen in the E2E).

**Window titles.** WebView2 does not copy `document.title` to the native window, and the only caller of `set_window_title` went
with SET_TAB_NAME, so every window read "AI Bridge". Every window builder in `windows.rs` now has `on_document_title_changed`,
which sets the native title (`native_title`: a blank title, or the address a browser engine shows for a page without one, is
"AI Bridge"). The chat page names its window after the conversation, the settings and review pages after themselves, and the
project selector after the app. A test pins that every builder has the hook.

**The tray is dropped.** The status bar widget showed whether the separate Node backend was alive; the core runs inside the app
now, "Restart backend" is in the `/` panel, and a tray that keeps the app alive with no window is not Cursor-like.

**The release has two runs** (GitHub Releases of `Birkankader/ai-bridge-releases` since 2026-11-03; before that the runs
staged into and pushed the website checkout). `release-desktop --notes <file>` refuses before building when the releases
repository is missing, not public or empty or already has a release `v<ver>`, then builds and writes the feed into `dist/`
only; `release-desktop --publish` publishes exactly that (no build, no `--notes`), after checking that `dist/` holds one
installer of the version in `desktop/Cargo.toml`, its `.sig` carrying that version, the link to its source and the feed a prepare run
writes for them. It creates release `v<ver>` as a draft, downloads every asset back and compares it byte for byte with
`dist/`, and only then publishes it: a stable release marked Latest, a beta a prerelease whose feed is the `latest.json` of
the `beta` release. Last it reads the public feed and the installer back. See CLAUDE.md and the `/deploy` skill.

**Installing an update waits for more work** (`app_update::busy_reason`): a CLI update (`npm install -g`), a harness install, an
MCP sign-in, (R7d) a file rewind and (R7e) a write to the CLI's MCP configuration count besides a streaming reply and a queued
turn, because the installer ends the process and its children. R7c: the look is backed by the installing gate, which keeps the
work the installer would cut off from starting between the last look and the installer (the turn queue, the CLI update, the
harness install, the MCP sign-in, the rewind and the MCP configuration write register under the lock the look reads; a prewarm that passed the gate just before it went up can still start an idle CLI, which
the installer stops), the `busy` answer names its reason, and running background tasks of the CLIs do not block the install but
are counted, announced ("N background tasks will be stopped") and given up with "Install anyway" (`allowBackgroundTasks`). See
section 9.5.

**E2E.** Over CDP alone the E2E cannot move or close a window: `Browser.setWindowBounds` only changes WebView2's idea of its
window, and `window.close()` does not reach tao's `CloseRequested`. So the run moves, maximizes and closes the sandboxed app's own
windows with `SetWindowPos`, `ShowWindow` and `WM_CLOSE` on the handles of that one process, and reads native titles and
rectangles with `GetWindowTextW` and `GetWindowRect`. Not exercised: the install path itself (no update feed in the sandbox;
the core test pins that the host is asked just before the installer, and a source test that `DesktopHost` implements it) and
screens with a scale other than 125 %.

R7c's E2E (the same harness, port 9770) ran against the sandboxed release build: one of three windows closed keeps its entry for
2.4 s and then drops it, two of three closed within a second keep all three entries and all three come back after a kill, a
saved 32767 x 32767 window opens on the work area, a window 1.5 times the screen is cut to it and one hanging over a corner
is pulled back onto it, and the window shows the background task that a fake CLI reported. The build has no update feed in the
sandbox, so the busy answer of `INSTALL_UPDATE` is pinned instead by `tests/update_background_tasks.rs` (the real CLI driver and
the fake CLI: the count, "Install anyway", the CLI process gone, the windows saved, the installer called, new work refused);
the install itself is still only pinned by the core test and the source test.

## 10. Build

`scripts/build.sh` is the only entry point (`bash ./scripts/build.sh -h` lists every command):

- `desktop-dev`: the Vite dev server and `tauri dev`;
- `desktop-build`: the webview build, the helper program as a sidecar and `tauri build`, giving
  `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe` (and its `.sig` when a signing key is set);
- `desktop-test`: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`;
- `desktop-lint`: the rustfmt check and clippy;
- `desktop-version`: copies the version into the two `package.json` files;
- `source-zip`, `release-desktop`, `script-test` and `clear-cache`, and the `wv-*` commands for the webview.

**Three things about the tests** (R7e; the first was taken further in R7f and again in R7g):

- **A retry that outran the exit** (found by a flaky test in R7e, fixed in the code in R7f).
  `tests/api_recovery_chat.rs` `a_scheduled_retry_survives_the_cli_exiting_after_its_error_result` failed in 10 of 60 runs
  while `wv-test` ran beside it ("left: 1, right: 2" records). The test shortens the retry wait to 40 ms; its fake CLI exits
  right after its error result. When the machine was busy the retry timer fired before the app had handled that exit: the
  continue prompt went to the CLI that was dying (the status said `continuing`), and the exit, handled after it, ended the
  turn (`STREAM_END`, slot released) with one CLI start and the prompt never read. R7e left the code as it was, on the
  belief that real waits are seconds. That is true of network, server and rate failures, but not of one kind: an
  output-limit failure waits **0 ms** (`ApiFailureKind::Output`, `recover_output`), so for it the retry fires at once and
  whether it comes before the exit is a matter of timing. R7f measured it: a fake CLI that exits right after an output-limit
  result lost its turn in 26 of 60 runs.
  - **The fix** (`recovery/api_recovery.rs`, `recovery/driver.rs`, `chat/stream.rs`). A prompt the recovery dispatches stays
    *in flight* until an event from the CLI shows that it began on a turn (`assistant`, `user`, `stream_event`, `result`,
    `compact_boundary`, `api_retry`; not the `init` of a fresh start or the CLI's bookkeeping, `session_state_changed` and the
    like). When the CLI exits with a prompt in flight, its close handler asks the recovery to schedule that prompt again
    (`ApiRecovery::exit_before_read`, a 0 ms timer) and counts the turn as still recovering, so there is no error banner and the
    slot is kept; the timer then starts the CLI with `--resume` and sends the same prompt. A write that fails because the CLI is
    gone does the same (`dispatch_lost`); whichever of the two comes first schedules, the other finds it done. Each dispatch has a
    number and the sender asks `dispatch_current` just before it writes, so a dispatch that the exit overtook never writes the
    prompt a second time. A CLI that the app ended itself, to start it again, is left to whoever restarts it.
  - **Four rules R7g added to it** (the findings of the R7f validation):
    - *The chat is told about a retry once per armed prompt* (`ApiRecovery::claim_echo`, asked by the sender in the same step as
      `dispatch_current`). A resend is the same prompt, so it echoes nothing: `/compact` shows once, and so does the
      "Resumed where the reply was interrupted" notice of a resent continue prompt. (Each dispatch used to echo, so a prompt the
      CLI took and then lost with its exit showed twice until the session was reloaded. A prompt that is a new attempt of the
      cycle is a new armed prompt and is shown.) The webview needed nothing: it adds a row for every echo it is sent.
    - *Only the main thread's events show that the CLI read the prompt.* A sub-agent's event (`parent_tool_use_id`) is checked
      before `shows_a_turn`, because a background task can speak after its turn, between the dispatch and the read, and a CLI
      that then died would have ended the turn with an error instead of being sent the prompt again.
    - *The resends are bounded, and the end of them ends the cycle.* A cycle sends a prompt again at most `MAX_UNREAD_RESENDS` (3)
      times. When `exit_before_read` declines because of that cap, it ends the cycle itself, whatever the CLI's exit code was:
      the failure "Automatic recovery stopped: Claude kept exiting before it read the automatic message" is told to the
      window, the status is `failed` and the slot is released. A non-zero exit is still reported as the usual exit error on top
      of it. (Only a non-zero exit used to end the cycle, so a CLI that kept exiting cleanly left "Compacting the conversation"
      showing for ever.)
    - *The close handler looks at the exit once.* `finish_close` asks the recovery whether a retry is waiting or whether the
      prompt in flight must be sent again; if so, it does not ask again (`recovery_observe_exit` would end a cycle whose 0 ms
      timer fired between the two looks, with an error banner and a released slot).
  - **Pinned by** the machine's unit tests in `api_recovery.rs` (the in-flight prompt, what counts as read, the bound, both orders of
    the write failure and the exit) and by `tests/api_recovery_chat.rs`: `an_output_limit_retry_that_went_to_a_cli_that_then_exited_is_sent_again_to_a_resumed_one`
    (the CLI reads the retry and exits: certain, and it fails without the fix) and
    `a_cli_that_exits_right_after_its_output_limit_result_never_ends_the_turn` (no read; twelve runs, each with whichever order the
    timing gives; without the fix about one run in three fails, so it fails nearly every time).
  - **The R7g pins**, each of which fails without its rule (checked by taking the rule out):
    `claim_echo` by the unit tests `a_prompt_is_shown_in_the_chat_once_however_often_it_is_sent` and two like it, and in
    `tests/api_recovery_chat.rs` by the count of `/compact` echoes (one) in the two resend tests above;
    the sub-agent rule by `a_sub_agent_event_between_the_dispatch_and_the_exit_does_not_stop_the_resend` and
    `a_sub_agent_that_speaks_after_the_retry_was_sent_does_not_stop_the_resend`;
    the cap by `a_cli_that_exits_after_reading_every_retry_ends_the_cycle_with_a_failure_whatever_its_exit_code` (exit codes 0
    and 1);
    the single look by `the_exit_is_not_looked_at_a_second_time_when_the_resend_fires_between_the_two_looks`. The window it
    guards is a few microseconds wide, so no timing reaches it (a timer task spawned from a worker waits in that worker's
    own slot until the worker is free). The test uses `ChatDriver::set_exit_gap_hook`, a hook the close handler runs right after
    its first look, like `set_spawn_gap_hook`, and on a multi-thread runtime the hook waits (inside `block_in_place`) until
    the 0 ms timer has fired; it fails if the timer did not;
    and the `!restarting` guard (a restart the app makes itself, here for the limits a failure taught, spends no resend and
    sends no prompt twice) by `a_restart_the_app_makes_for_new_limits_neither_spends_a_resend_nor_sends_the_prompt_twice`,
    which checks that the retry shows as `waiting` once.
  - **The older test** keeps its 3 s wait: it is about an exit *during* a long wait, which is what network, server and rate
    failures do. It waits until the exit has been handled while the status is still `waiting`, and says "the wait is too short
    for this machine" if it was not; after that it checks the same things as before (a second start with `--resume`, the
    continue prompt, no error banner) and that two results arrived. Mutation: an exit handler that ignores a pending retry fails it.
    Run 55 times in R7e (40 of them with `wv-test` running in a loop beside it): no failure.
- **`desktop-test` leaves no temp folders.** A run left about nine `.tmp*` and three `ai-bridge-git-*` folders (counted with
  `TMP` and `TEMP` pointed at an empty folder; none are left now, apart from the `chrome_chrome_url_fetcher_*` folders of
  the Chromium browsers the `web_browser` tests start and kill, which are not ours). What kept them: a `TempDir` in a static
  (`cli_handlers.rs`, never dropped; it is a lease held by each rig now, so the folder goes with the last one); rigs whose
  `TempDir` was dropped while the fake CLIs they started still had a folder of it as their working directory, where Windows
  refuses the removal and `TempDir` ignores that (the rigs now end their CLIs and retry the removal for up to 3 s:
  `remove_dir_retrying` in `chat_support` and `cli_support`, and the rigs of `review_round_trip` and `harness_chat`); the
  git support folder (one per process, see section 9.4), which only `Services::shutdown` removes (the rigs that run git and the
  sandbox of `safe_git.rs` do it, and the core's own unit tests register a C `atexit` handler under `#[cfg(test)]` in
  `vcs::safe_git`); and a test that dropped a rig inside a loop (`harness_launch.rs`), where the exit of the CLI, handled
  while the test went on, read the settings to diagnose it and made `settings.js` again in a folder that was gone. The rig of
  `tests/cli_update_handlers.rs` had been missed (R7g): its `TempDir` was the first field, dropped before the fake CLIs it had
  started were ended, so a run under load left `home/.claude/local/claude.exe` and `home/account/.fake-claude/*` behind. It now
  has a `Drop` that ends its CLIs and retries the removal like the others (`a_rig_leaves_no_folder_behind_when_a_cli_it_started_is_still_going_down`).
- **A record that came late.** `tests/chat_process.rs` `a_different_requested_mode_is_rechecked_after_the_first_start_and_claims_the_id_again`
  once failed (`left: 27644, right: 55080`) because it took the last record of the fake CLI after `wait_for_starts(1)`, which the
  first CLI's record can satisfy before the survivor has written its own. It now waits for the record that has the survivor's pid.

The version is `[workspace.package] version` in `desktop/Cargo.toml` (0.114.0 today).
