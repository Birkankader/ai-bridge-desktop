# AI Bridge Desktop — parity checklist

Everything the Node backend answers today, and where it lands in the Rust port. Built from the protocol inventory of
2026-10-27 (router: `backend/src/core/handlers/index.ts`). A row is ticked only when the Rust handler is ported **with
its tests** and the Opus validation of that milestone has passed. Response shapes stay byte-compatible: success is
`ACK` with the payload (which echoes `requestId`), failure is `ERROR {error}`, and handlers that answer
`ACK {status:'error'}` keep doing so — the UI relies on the difference.

Milestones: see [ARCHITECTURE.md §9](./ARCHITECTURE.md#9-milestones).

## Inbound (UI → Rust)

| Domain | Types | Milestone | Done |
|---|---|---|---|
| Connection | CLIENT_INFO, CLIENT_ERROR, LOG_BATCH (was the `/logs` socket) | R0 | [x] |
| Settings | GET_SETTINGS (+ SETTINGS_FILE_STATUS push), SAVE_SETTINGS, GET_CLAUDE_CONFIG_DIR, SAVE_CLAUDE_CONFIG_DIR, GET_CLAUDE_SETTINGS, SAVE_CLAUDE_SETTINGS | R0 | [x] |
| Projects | GET_PROJECTS (+ PROJECTS_LIST push), SET_PROJECT_FAVORITE, SET_PROJECT_META, PREVIEW_DELETE_PROJECT, DELETE_PROJECT, OPEN_FOLDER_DIALOG | R0 (dialog: R2) | [x] |
| Host stubs | PANEL_FOCUSED | R0 | [x] |
| Chat | SEND_MESSAGE, STOP_SESSION, PREWARM_SESSION, SET_MODEL, SET_PERMISSION_MODE, SEND_CONTROL_REQUEST, CREATE_SESSION, RECLAIM_SESSION | R1 | [x] |
| Permissions | TOOL_RESPONSE | R1 | [x] (`status:'held'` with R2b) |
| Sessions | GET_SESSIONS, LOAD_SESSION, LOAD_OLDER_MESSAGES, LOAD_PROMPT_HISTORY, DELETE_SESSION, RENAME_SESSION | R1 | [x] |
| CLI config | GET_CLI_CONFIG, GET_VERSION, GET_DETECTED_CLI_PATH | R1 | [x] |
| Task queue | GET_RUNTIME_TASKS, GET_RUNTIME_RESOURCES, SET_TASK_CONCURRENCY, STEER_QUEUED_TASK, CANCEL_QUEUED_TASK, STOP_RUNTIME_TASK, REORDER_QUEUED_TASKS, MERGE_QUEUED_TASKS | R1 | [x] |
| Files | LIST_PROJECT_FILES, PICK_FILES, OPEN_FILE, OPEN_URL, OPEN_TERMINAL, GET_AVAILABLE_TERMINALS, GET_AVAILABLE_EDITORS | R2 | [x] |
| Review | OPEN_DIFF, GET_DIFF_PREVIEW, RESOLVE_DIFF, REFRESH_DIFF_PREVIEW | R2 | [x] |
| Windows | OPEN_NEW_TAB, OPEN_SESSION, OPEN_SETTINGS, OPEN_DEV_TOOLS (now host window actions). SET_TAB_NAME was dropped with the plugin: a window's native title follows the page's `document.title` (the chat's name, "Settings", the reviewed file), which every window builder copies to the window; and `~/.ai-bridge/desktop-state.json` brings the open windows back after a restart (R7a) | R2, R7a | [x] |
| Notifications, sounds | SHOW_NOTIFICATION, LIST_SYSTEM_SOUNDS, PLAY_SYSTEM_SOUND | R2 | [x] |
| Search, notes | SEARCH_CONVERSATIONS, CANCEL_CONVERSATION_SEARCH, GET_CONVERSATION_ANNOTATIONS, SAVE_CONVERSATION_ANNOTATION | R3 | [x] |
| Rewind, fork | REWIND_CODE, FORK_SESSION | R3 | [x]; the built-in native runtime has its own non-destructive `FORK_NATIVE_SESSION` (branch before a send) and per-send file restore through the native checkpoint operations |
| Scheduled | SCHEDULE_MESSAGE, CANCEL_SCHEDULED_MESSAGE, UPDATE_SCHEDULED_MESSAGE, GET_SCHEDULED_MESSAGES, RUN_SCHEDULED_MESSAGE | R3 | [x] |
| Background tasks | GET_AGENT_TRANSCRIPT, WATCH_BACKGROUND_TASK_OUTPUT, UNWATCH_BACKGROUND_TASK_OUTPUT, FIND_BG_TASK_OUTPUT_PATH | R3 | [x] |
| MCP | GET_MCP_SERVERS, RECONNECT_MCP_SERVER, AUTHENTICATE_MCP_SERVER, CANCEL_MCP_SERVER_AUTHENTICATION, SUBMIT_MCP_OAUTH_CALLBACK_URL, CLEAR_MCP_SERVER_AUTH, SET_MCP_SERVER_ENABLED, ADD_MCP_SERVER, REMOVE_MCP_SERVER, SEARCH_MCP_REGISTRY, GET_MCP_SERVER_TOOLS | R3 | [x] |
| CLI update | GET_CLI_UPDATE_INFO, UPDATE_CLI, PROBE_FABLE_AVAILABILITY | R3 | [x] |
| Connection (Windows) | GET_WINDOWS_USER_ENV, SAVE_WINDOWS_USER_ENV, TEST_CONNECTION | R3 | [x] |
| Harness / ACP | GET_HARNESS_STATUS, INSTALL_HARNESS (+ the ACP bridge itself) | R3 | [x] Windows (fake ACP agent E2E); a real opencode/dsh chat and a POSIX run were confirmed by the user on 2026-10-28 |
| Agent tools | computer-use and web MCP servers (was `agent-tools.mjs`) | R3 | [x] |
| Backend restart | RESTART_BACKEND → restarts the Rust core's CLI processes and state, not the app | R3 | [x] |
| Workspaces | GET_WORKSPACES, CREATE_WORKSPACE, UPDATE_WORKSPACE, DELETE_WORKSPACE, LINK_PROJECT, GET_GIT_STATE (+ optional `workspaceId` on SEND_MESSAGE, CREATE_SESSION, PREWARM_SESSION and GET_SESSIONS; `--add-dir` and `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD` when a mapped session's CLI starts) | R5 | [x] Windows; on a real CLI, a rewind of a linked-project edit and the linked CLAUDE.md with the env var, plus POSIX runs, were confirmed by the user on 2026-10-28 |
| App updates | CHECK_FOR_UPDATE, INSTALL_UPDATE, and `updatesConfigured` in the GET_VERSION answer (new in the desktop app: updating AI Bridge itself, with the UPDATE_AVAILABLE, UPDATE_CHECKED and UPDATE_PROGRESS pushes below). INSTALL_UPDATE `{ allowBackgroundTasks? }` answers `busy` with a `reason` (`reply`, `cliUpdate`, `harnessInstall`, `mcpSignIn`, `rewind`, `mcpConfig`, `backgroundTasks` + `count`); only background tasks can be given up. While an install is under way these answer `reason: 'updateInstalling'`: SEND_MESSAGE, PREWARM_SESSION, CREATE_SESSION, UPDATE_CLI, INSTALL_HARNESS, AUTHENTICATE_MCP_SERVER, REWIND_CODE, ADD_MCP_SERVER, REMOVE_MCP_SERVER, CLEAR_MCP_SERVER_AUTH (the three that write the CLI's configuration), and SEND_CONTROL_REQUEST when it would start a CLI or, on a live session, when its subtype is not on the allowlist of state-only subtypes (`interrupt`, `stop_task`, `set_model`, `set_permission_mode`, `set_max_thinking_tokens`, `mcp_status`, `get_context_usage`; so `side_question`, `reload_plugins`, `rewind_files`, `mcp_message` and unknown subtypes are refused, and the window sends the command as text, which the gate refuses in its turn; the draft then stays in the composer, and no echo row of a command that never ran is added: a command clears the draft only once it was admitted, as a message does, R7g); SET_MODEL and SET_PERMISSION_MODE still go through. The read-only probes (`cli_version`, the `initialize` of GET_CLI_CONFIG, the `mcp list` of GET_MCP_SERVERS) are neither refused nor counted. A due scheduled message waits. A prewarm that passed the gate just before it went up may still start an idle CLI, which the installer stops (ARCHITECTURE 9.5) | R6c, R7c, R7d, R7e, R7f, R7g | [x]; a real signed install, update and uninstall were confirmed by the user on 2026-10-28 |

Dropped with the plugin (no Rust handler): NATIVE_DROP (Kotlin) and NATIVE_DROP_FLUSH (replaced by the Tauri drop event),
GET_DETECTED_NODE_PATH, GET_IDE_ROOT (it was answered with IDE_ROOT `{ideRoot:null}`, which nothing read), SET_TAB_NAME,
the `/pair`, `/version`, `/internal/*` and `/rpc` endpoints, the
`ai-bridge account` launcher command, and the Kotlin-only members (CLOSE_DIFF, REDRAW_REVIEW, FILE_SAVED,
REFRESH_FILES, REGISTER_PROJECT_ROOTS, REQUIRES_RESTART, HOST_MODE_CHANGED, UI_LANGUAGE_CHANGED, SET_KEEP_ALIVE,
SHUTDOWN_BACKEND, TAB_RENAME_REQUESTED). They left `MessageType` in R6a-ui, with the other plugin-only members listed
under "Retired with the plugin" below.

The status bar widget (`statusbar/BackendStatusBarWidget.kt`) is dropped with them, and with it the tray icon that
ARCHITECTURE section 7 first named as its desktop form (decided in R7a). The widget showed whether the separate Node
backend of a project was alive, and its popup offered a restart. The backend now runs inside the app, so there is nothing
separate to watch, and "Restart backend" is in the `/` panel (RESTART_BACKEND). A tray that keeps the app alive with
no window open is not Cursor-like, and the principle is Cursor UX over operating-system conventions. "Open/focus" stays the
single-instance rule (a second launch focuses the main window), and "New tab" and "Settings" stay in-page shortcuts.

## Outbound (Rust → UI)

| Push | Scope | Milestone | Done |
|---|---|---|---|
| SETTINGS_CHANGED, CLAUDE_SETTINGS_CHANGED, SETTINGS_FILE_STATUS, PROJECTS_LIST | all / conn | R0 | [x] |
| CLI_EVENT (raw, unedited), STREAM_START, STREAM_END, SERVICE_ERROR, USER_MESSAGE_BROADCAST, SEND_RECORDED, PERMISSION_RESOLVED, SESSION_LOADED, SESSIONS_UPDATED, CONTEXT_BUDGET, AUTH_ERROR_DIAGNOSIS, TASK_QUEUE_CHANGED, WORKFLOW_PROGRESS | sess / all / conn | R1 | [x] |
| REVIEW_BASE_CHANGED, NATIVE_DROP_ENTRIES (from the Tauri drop event) | all / conn | R2 | [x] |
| API_RECOVERY_STATUS, AUTO_RESUME_STATUS, SCHEDULED_MESSAGE_UPDATED, BACKGROUND_TASK_OUTPUT_CHANGED, MCP_SERVER_AUTHENTICATION_STATUS, HARNESS_INSTALL_STATUS, CLI_ACCOUNT_CHANGED | sess / conn / all | R3 | [x] |
| WORKSPACES_UPDATED | all | R5 | [x] |
| UPDATE_AVAILABLE, UPDATE_CHECKED (`{ checkedAt, checkError? }`, how a check ended), UPDATE_PROGRESS (a download figure, then `{ phase: 'installing' }`, `{ phase: 'busy', reason, count? }` or `'failed'`) | all | R6c, R7c, R7d | [x] |

Dropped with the plugin: EDITOR_CONTEXT, IDE_SELECTION, IDE_ROOT (the answer to the dropped GET_IDE_ROOT), TAB_RENAME_REQUESTED (IDE only), BRIDGE_READY (no subscriber).

Changed role: OPEN_DIFF_TAB and CLOSE_DIFF_TAB were Node→Kotlin; in desktop the webview sends them inbound to open and
close a diff window. R4's review sheet decides whether separate diff windows survive (ARCHITECTURE §9.1).

## Behaviour that must survive the port

- Router: a payload `workingDir` applies that project's `CLAUDE_CONFIG_DIR` before dispatch; unknown types with a
  `requestId` get `ERROR {error:"Unknown message type: X"}`.
- Up to 16 handlers in flight per window; TOOL_RESPONSE, STOP_SESSION, SUBMIT_MCP_OAUTH_CALLBACK_URL and
  CANCEL_MCP_SERVER_AUTHENTICATION skip the queue. Replies may arrive out of order.
- A session's CLI survives 30 s with no subscribed window; per-window state (MCP login PTYs, file watchers,
  subscriptions) is dropped when the window closes.
- After a window reloads, LOAD_SESSION re-subscribes and SESSION_LOADED carries `pendingControlRequests` so open
  permission prompts come back.
- A due scheduled message is sent by the core itself (the `SEND_MESSAGE` handler with no window), once per run: the run's id is recorded before the send, and a run the chat already has is settled, not sent again. Reservations are re-armed at start, on the next CLI spawn and when a window lists them.
- Process lifetime, idle budget (2 warm, 5/15 min), CLI registry and orphan sweep, kill-tree on quit.
- Settings files keep unknown keys; atomic writes refuse to overwrite a file that could not be parsed.

## Carried into later milestones (found while porting)

- R3: `mcp-container-reclaimer.ts` (R1a1 left it with MCP); ACP harness catalogues for `opencode`/`deepseek` in
  `GET_CLI_CONFIG` answer null until the harness port.
- Principle check (settled 2026-10-27): `GET_CLI_CONFIG` sends the `initialize` control_request, as the Node probe did.
  Recorded as an exception, with `reload_plugins`/`side_question`: `docs/principle-exceptions/25-*.md`, `270-*.md`.
- Performance check for the R1 validator: `ipc_message` is now a synchronous Tauri command (it keeps receive order), so
  each message is parsed on the main thread. Measure a send with a multi-megabyte image attachment for UI stalls.

## Done in R6 (was: left for R6, found while porting)

- The WSL notice (`sessions/wsl_path.rs`, ported byte-identical from Node) told the user to run the `ai-bridge` launcher,
  which is retired. It is reworded in the webview (`sessionHeader.sessionDropdown.wslHostMismatch`, nine locales) and in the
  core (`WSL_HOST_MISMATCH_MESSAGE` in `chat/ensure.rs`, `WSL_HOST_MISMATCH_REASON` in `handlers/sessions.rs`): the Windows
  app cannot run Claude in a WSL project or list its conversations, so open the project from a Windows drive, or use Claude
  Code in the WSL shell.
- `logging.md` and the bug-report template named `server.log`; they now name `desktop.log` and `webview.log`.
- The plugin-only `MessageType` members left the enum (list under "Retired with the plugin").

## Inherited from Node on purpose (R3 validation, 2026-10-27)

Seen by the R3 validator, judged not to be ours to change, and kept so that the app behaves as the plugin did.

- `GET_AGENT_TRANSCRIPT` and the background-task watches allow files under the temp directory the CLI writes task logs
  to, besides the Claude config directory (`background::BackgroundRoots`). As in Node.
- The first window's background watch roots are fixed when its first watch starts (`background/watcher.rs`); a later
  `CLAUDE_CONFIG_DIR` change in that project applies to the next window. As in Node.
- `npm` for a CLI update and for a harness install comes from PATH (`cli_update/runner.rs`, `harness/locator.rs`), with
  relative PATH entries left out.
- A UNC path reaches the share in the file-system check before OPEN_FILE decides, so Explorer can leak NTLM
  credentials to a hostile share. As in Node (`apps/open.rs`, `default_open_action`).
- `sysinfo.rs` runs `cmd /C ver` with no working directory guard; its output is read, nothing in it is user input.
- A bookmark or note saved on a message just sent is stored under the id the webview minted (`msg-...`), because the
  button reads `message.uuid` and the CLI's uuid arrives later as `cliUuid` (SEND_RECORDED). The plugin's webview did
  the same (`ConversationAnnotationButton` is unchanged); the note is found again only while that id is on screen.
- "Rewind code to here" runs without a confirmation step. Shared with the plugin's webview.

## Retired with the plugin (R6a, 2026-10-27)

The JetBrains plugin and the standalone browser mode are gone from the tree. Their sources stay in git history; the
last commit that has them is `e74c71a` (`git show e74c71a:backend/src/...`), the reference for every "As in Node" note
above. Removed:

- **Kotlin plugin:** `src/`, `build.gradle.kts`, `settings.gradle.kts`, `gradle/`, `gradlew`, `gradlew.bat`,
  `gradle.properties`, the `build/` output, and the plugin's update repository `distribution/` (`release_site.sh`,
  `plugin_repository.py` and their tests).
- **Node backend:** `backend/` (server, WebSocket and pairing, `agent-tools.mjs`, the native win32 job helper, the
  shared `MessageType` copy).
- **`ai-bridge` launcher:** `cli/` (the launcher, its installer and uninstaller, the bats suite with the vendored
  bats-core), and `resolve-python.bats` with it.
- **IDE and JCEF tooling:** `scripts/all-build-run-ide.sh`, `benchmark-jcef.mjs`, `benchmark-startup.mjs`,
  `ide-performance-launch.mjs`, `jcef-*.mjs`, and `scripts/zombies.sh` (a macOS `ps`/`lsof` scan for the Node backend
  and IDE-parented CLI processes; the app now tracks and ends its own CLI process trees).
- **`scripts/build.sh` commands:** `be-*`, `cli-test`, `standalone-tgz`, `ai-bridge-cli-tgz`, `build`, `full-build`,
  `dist`, `all`, `build-plugin`, `run-ide`, `run-ide-installed`, `clean`, `test`, `test-cov`, `verify-plugin`,
  `release-site`, `update-repo-test`, `ide-*`, `wv-bench-startup`.
- **Version source:** `pluginVersion` in `gradle.properties` is replaced by `[workspace.package] version` in
  `desktop/Cargo.toml`.
- **`MessageType` members removed in R6a-ui** (20): BRIDGE_READY, CLOSE_DIFF, EDITOR_CONTEXT, FILE_SAVED,
  GET_DETECTED_NODE_PATH, GET_IDE_ROOT, HOST_MODE_CHANGED, IDE_ROOT, IDE_SELECTION, NATIVE_DROP, NATIVE_DROP_FLUSH,
  REDRAW_REVIEW, REFRESH_FILES, REGISTER_PROJECT_ROOTS, REQUIRES_RESTART, SET_KEEP_ALIVE, SET_TAB_NAME, SHUTDOWN_BACKEND,
  TAB_RENAME_REQUESTED, UI_LANGUAGE_CHANGED. `webview/src/shared/message-type.ts` is now the only copy of the enum, and a
  member is added or removed there alone.

Not retired: `~/.ai-bridge` and the files in CLAUDE.md's table keep their names, and the desktop app reads and writes
them as the plugin did. Plugin users keep the last plugin version and `ai-bridge` launcher users keep their installed
runtime; neither gets new versions.
