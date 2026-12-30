/**
 * MessageType — the single source of truth for every IPC message `type` that
 * travels over Tauri IPC between the webview and the Rust host.
 *
 * Use `MessageType.X` instead of bare string literals everywhere a message
 * `type` is produced or consumed (`bridge.request`, `send`, `subscribe`,
 * `waitFor`, ...). The member name equals its string value so a value reads
 * identically to the wire format and stays greppable.
 *
 * Naming rule (CLAUDE.md "consistent naming"): one action → one word across all
 * layers. The host handler, the webview call site, and this enum all share
 * the same token.
 *
 * NOTE: This file is the only copy. The Rust core generates its `MessageType`
 * enum from it at build time (`desktop/crates/ai-bridge-core/build.rs`), so
 * adding or removing a member here is the whole change; the core then needs a
 * handler for it, or none (see `shared/CLAUDE.md`).
 */
export enum MessageType {
  API_RECOVERY_STATUS = 'API_RECOVERY_STATUS',
  CONTEXT_BUDGET = 'CONTEXT_BUDGET',
  // ───────────────────────────────────────────────────────────────────────
  // Inbound — webview → host (request/response via ACK, or fire-and-forget)
  // ───────────────────────────────────────────────────────────────────────

  // -- Chat session lifecycle & messaging --
  /**
   * Send a user prompt to the Claude CLI for the active session.
   * `withdrawMessageId` (built-in agent only): take the chat's last turn, that send, out of the
   * conversation the model sees before this send; the send reuses its attachments.
   */
  SEND_MESSAGE = 'SEND_MESSAGE',
  GET_RUNTIME_RESOURCES = 'GET_RUNTIME_RESOURCES',
  GET_RUNTIME_TASKS = 'GET_RUNTIME_TASKS',
  SET_TASK_CONCURRENCY = 'SET_TASK_CONCURRENCY',
  STEER_QUEUED_TASK = 'STEER_QUEUED_TASK',
  REORDER_QUEUED_TASKS = 'REORDER_QUEUED_TASKS',
  MERGE_QUEUED_TASKS = 'MERGE_QUEUED_TASKS',
  CANCEL_QUEUED_TASK = 'CANCEL_QUEUED_TASK',
  STOP_RUNTIME_TASK = 'STOP_RUNTIME_TASK',
  TASK_QUEUE_CHANGED = 'TASK_QUEUE_CHANGED',
  /** Inbound webview→core: replace the text of one waiting message (`taskId`, `content`); its attachments stay. */
  UPDATE_QUEUED_TASK = 'UPDATE_QUEUED_TASK',
  /** Inbound webview→core: move one waiting message (`taskId`) to the front of its chat and interrupt only the turn that is running there, as Stop does to that turn. */
  INTERRUPT_WITH_QUEUED_TASK = 'INTERRUPT_WITH_QUEUED_TASK',
  /** Inbound webview→core: remove one message held from before a restart (`sessionId`, `userMessageId`) without sending it. */
  DELETE_NATIVE_HELD_MESSAGE = 'DELETE_NATIVE_HELD_MESSAGE',
  /** Outbound core→webview: the messages a built-in chat holds from before a restart changed (`sessionId`, `heldMessages`). */
  NATIVE_HELD_MESSAGES = 'NATIVE_HELD_MESSAGES',
  /** Inbound webview→core: stop the running turn and the waiting messages of the chat named by
   *  `sessionId` (a built-in turn is interrupted, a CLI is interrupted or ended). A request that
   *  names no chat stops nothing: the chat a window is subscribed to is not always the one it shows. */
  STOP_SESSION = 'STOP_SESSION',
  /** Inbound webview→core: the built-in chat's last turn (`sessionId`, `workingDir`, `messageId`)
   *  was stopped before the model answered anything; take it back with one `turn_withdrawn`
   *  (`reason` `stopped`) and answer its `content` and `attachments`, which the window puts back
   *  in the composer. Refused, and nothing written, once the model had answered. */
  WITHDRAW_STOPPED_MESSAGE = 'WITHDRAW_STOPPED_MESSAGE',
  /**
   * Best-effort start of a session's CLI while the composer holds a draft, so the
   * next send skips the startup. Quiet: failures surface on the send instead.
   */
  PREWARM_SESSION = 'PREWARM_SESSION',
  /** Reply to a tool-permission/tool-use request raised by the CLI. */
  TOOL_RESPONSE = 'TOOL_RESPONSE',
  /** Run a slash command the CLI refuses over stream-json (`/reload-plugins`,
   *  `/btw`) by issuing the equivalent `control_request` on the session's stdin.
   *  The CLI's `control_response` comes back through CLI_EVENT, matched on the
   *  request_id sent here. inbound webview→backend */
  SEND_CONTROL_REQUEST = 'SEND_CONTROL_REQUEST',
  /** Re-attach this connection to an already-running session (e.g. after reconnect). */
  RECLAIM_SESSION = 'RECLAIM_SESSION',

  // -- Scheduled messages ("send later" engine, session-scoped) --
  /**
   * Create a scheduled message reservation for a session. An optional
   * `repeat { frequency, minute?, time?, weekday?, timeZone }` makes it repeat
   * (only for USER_SCHEDULED); the core then sets `sendAt` to the first run
   * and the request needs no `sendAt`. `workingDir` and `inputMode` are the
   * chat's folder and the window's permission mode: at its time the core sends
   * the message to the chat itself, with no window. inbound webview→backend
   */
  SCHEDULE_MESSAGE = 'SCHEDULE_MESSAGE',
  /** Cancel a scheduled message reservation by id. inbound webview→backend */
  CANCEL_SCHEDULED_MESSAGE = 'CANCEL_SCHEDULED_MESSAGE',
  /**
   * Edit a scheduled message reservation in place (message and/or sendAt,
   * and/or `paused` to pause or resume a repeating one, `repeat` to change how
   * it repeats; `repeat: null` makes it one-off, with `sendAt` as its time;
   * `inputMode`, the mode it is sent in from now on; `title`, the name of a
   * scheduled task, where null takes it away) by id. inbound webview→backend
   */
  UPDATE_SCHEDULED_MESSAGE = 'UPDATE_SCHEDULED_MESSAGE',
  /** List the scheduled message reservations for a session. inbound webview→backend */
  GET_SCHEDULED_MESSAGES = 'GET_SCHEDULED_MESSAGES',
  /** Inbound webview→core: every chat's scheduled messages as stored, for the Scheduled tasks page → ACK `{ schedules: { [sessionId]: ScheduledMessage[] } }`. A task carries the name it was given as `title` (SCHEDULE_MESSAGE takes it). */
  GET_ALL_SCHEDULED_MESSAGES = 'GET_ALL_SCHEDULED_MESSAGES',
  /**
   * Send a scheduled message now, the way the core sends a due run,
   * `{ sessionId, id }`; the ACK comes once the chat took it, an ERROR says why
   * it did not. A repeating one keeps its next run; a one-off one is removed
   * once sent. inbound webview→backend
   */
  RUN_SCHEDULED_MESSAGE = 'RUN_SCHEDULED_MESSAGE',

  // -- Sessions CRUD --
  /** Create a new session (optionally in a given working directory). */
  CREATE_SESSION = 'CREATE_SESSION',
  /**
   * List all known sessions (optionally scoped to a working directory).
   * Optional `archived`: 'hide' leaves the chats the user archived out, 'only' lists nothing else
   * (both before paging); anything else or absent lists every chat. No row is changed.
   */
  GET_SESSIONS = 'GET_SESSIONS',
  /** Load the full message history (JSONL) of one session. */
  LOAD_SESSION = 'LOAD_SESSION',
  /**
   * Inbound request. The chats a conversation started, whichever runtime it is on, for the session
   * rail. Payload `{ workingDir, sessionId }`; ACK `{ sessions }`, one `ChildSessionRow` per child.
   */
  GET_CHILD_SESSIONS = 'GET_CHILD_SESSIONS',
  /**
   * Inbound request. The root chat and task of a built-in child session. Payload
   * `{ workingDir, sessionId }`; ACK `{ parent }`, null for any other chat.
   */
  GET_SESSION_PARENT = 'GET_SESSION_PARENT',
  /**
   * Inbound request. Pause, resume or clear the goal of a built-in chat. Payload
   * `{ workingDir, sessionId, status: 'paused' | 'active' | 'cleared' }`; ACK `{ status, goal }` or
   * `{ status: 'error', error }`. A goal is set by the send that carries it (`goal` on the send).
   */
  UPDATE_NATIVE_GOAL = 'UPDATE_NATIVE_GOAL',
  /** Load older messages before a specific message cursor (paging). */
  LOAD_OLDER_MESSAGES = 'LOAD_OLDER_MESSAGES',
  /**
   * Inbound request. The newest page of a chat the user is about to open. Payload
   * `{ workingDir, sessionId }`; ACK is the payload `SESSION_LOADED` would have. Unlike LOAD_SESSION it
   * does not subscribe the window to the chat or change anything about it.
   */
  GET_SESSION_PAGE = 'GET_SESSION_PAGE',
  /**
   * Load the prompts the user typed in one session, newest page first, for the
   * composer's up/down-arrow history. Optional `beforeUuid` cursor pages further
   * back exactly like LOAD_OLDER_MESSAGES does for the transcript.
   *
   * Separate from LOAD_SESSION because the transcript page the webview holds is
   * a poor source for this: a page is 50 *entries*, and entries are dominated by
   * tool_result plumbing, so a session's typed prompts are mostly outside it.
   * inbound webview→backend
   */
  LOAD_PROMPT_HISTORY = 'LOAD_PROMPT_HISTORY',
  /** Delete a session and its on-disk history. */
  DELETE_SESSION = 'DELETE_SESSION',
  /** Rename a session's title. */
  RENAME_SESSION = 'RENAME_SESSION',
  /**
   * Read which chats are pinned, when each was last seen and which are archived
   * (pinnedSessions, seenSessions, seenSince, archivedSessions), from projects.json.
   * inbound webview→backend; the marks come back on the ACK.
   */
  GET_SESSION_MARKS = 'GET_SESSION_MARKS',
  /**
   * Pin or unpin one chat so it stays on top of its environment: { sessionId, pinned, place?,
   * before? }. `place` ({ workingDir, title?, workspace? }) is where the chat is, `before` the
   * pinned chat it goes before (an undo); left out, it goes last.
   * inbound webview→backend; every window hears SESSION_MARKS_CHANGED.
   */
  SET_SESSION_PINNED = 'SET_SESSION_PINNED',
  /**
   * Archive or unarchive one chat: { sessionId, archived }. Archiving takes it off the session rail
   * (and unpins it); nothing in the chat itself changes. inbound webview→backend; every window hears
   * SESSION_MARKS_CHANGED.
   */
  SET_SESSION_ARCHIVED = 'SET_SESSION_ARCHIVED',
  /**
   * The chat is on screen at this time, so nothing up to it is unread: { sessionId, seenAt }.
   * inbound webview→backend; every window hears SESSION_MARKS_CHANGED.
   */
  SET_SESSION_SEEN = 'SET_SESSION_SEEN',
  /** The chat marks as they now stand: { pinnedSessions, seenSessions, seenSince, archivedSessions }. outbound backend→webview */
  SESSION_MARKS_CHANGED = 'SESSION_MARKS_CHANGED',
  /**
   * Tells the webview the uuid the CLI recorded for the send whose turn just
   * ended, and whether the code can be rewound to it (issue #356).
   *
   * The CLI never echoes user messages back, so until this arrives the webview
   * only has the id it minted itself, which no CLI command accepts. Sent once
   * per turn on `result`. outbound backend→webview
   */
  SEND_RECORDED = 'SEND_RECORDED',
  /**
   * Restore the files a send edited back to their state at that send, using the
   * CLI's own file checkpoints (issue #356). Standalone: it changes files on
   * disk and does not continue the conversation. inbound webview→backend
   */
  REWIND_CODE = 'REWIND_CODE',
  /**
   * Create a branch of a session up to a given send, and answer with the new
   * session id (issue #356). The branch exists on disk by the time this answers,
   * so the webview can open it straight away. inbound webview→backend
   */
  FORK_SESSION = 'FORK_SESSION',

  // -- Workflow agent transcripts (Background tasks detail modal) --
  /** Load one workflow agent's full transcript (agent-<id>.jsonl under transcriptDir). inbound webview→backend */
  GET_AGENT_TRANSCRIPT = 'GET_AGENT_TRANSCRIPT',
  /** Subscribe to a background Bash task's raw output log (task_type 'local_bash', which has no agents) — the backend watches the file and pushes BACKGROUND_TASK_OUTPUT_CHANGED on every change, sending the current content immediately on subscribe. inbound webview→backend */
  WATCH_BACKGROUND_TASK_OUTPUT = 'WATCH_BACKGROUND_TASK_OUTPUT',
  /** Unsubscribe from a background Bash task's output log (e.g. the detail modal closed). inbound webview→backend */
  UNWATCH_BACKGROUND_TASK_OUTPUT = 'UNWATCH_BACKGROUND_TASK_OUTPUT',
  /** A watched background Bash task's output log changed on disk — carries the full current text. outbound backend→webview */
  BACKGROUND_TASK_OUTPUT_CHANGED = 'BACKGROUND_TASK_OUTPUT_CHANGED',

  // -- GUI settings (terminal/theme/etc., ~/.ai-bridge/settings.js) --
  /** Read merged or scope-specific GUI settings. */
  GET_SETTINGS = 'GET_SETTINGS',
  /** Persist a single GUI setting at a given scope (global/project). */
  SAVE_SETTINGS = 'SAVE_SETTINGS',

  // -- Claude Code settings (~/.claude/settings.json) --
  /** Read merged or scope-specific Claude Code settings. */
  GET_WINDOWS_USER_ENV = 'GET_WINDOWS_USER_ENV',
  SAVE_WINDOWS_USER_ENV = 'SAVE_WINDOWS_USER_ENV',
  TEST_CONNECTION = 'TEST_CONNECTION',
  GET_CLAUDE_SETTINGS = 'GET_CLAUDE_SETTINGS',
  /** Persist a single Claude Code setting at a given scope. */
  SAVE_CLAUDE_SETTINGS = 'SAVE_CLAUDE_SETTINGS',
  /** Read the effective CLAUDE_CONFIG_DIR: active value, per-scope app settings, and the value inherited from the environment at startup. inbound webview→backend */
  GET_CLAUDE_CONFIG_DIR = 'GET_CLAUDE_CONFIG_DIR',
  /** Persist CLAUDE_CONFIG_DIR into the app settings `env` map at a scope (global/project) and re-apply it. inbound webview→backend */
  SAVE_CLAUDE_CONFIG_DIR = 'SAVE_CLAUDE_CONFIG_DIR',
  /** Set the active model for the session/CLI. */
  SET_MODEL = 'SET_MODEL',
  /** Ask a LIVE CLI to switch its permission mode right now, so a mode picked
   *  while Claude is already working takes effect for the rest of that turn
   *  instead of only on the next spawn (#393). Best-effort: a CLI that is not
   *  running, or that refuses, leaves the spawn-time `--permission-mode` path
   *  to carry the change on the next message. `sessionId` names the chat the
   *  mode was picked in; without it the chat the window is subscribed to is
   *  taken. inbound webview→backend */
  SET_PERMISSION_MODE = 'SET_PERMISSION_MODE',
  /** Probe whether the current account can select Fable via a real (cached)
   *  `--model fable` call. Surfaces Fable in the picker when the per-account
   *  catalog omits it but the model still works. inbound webview→backend */
  PROBE_FABLE_AVAILABILITY = 'PROBE_FABLE_AVAILABILITY',
  /** Read the CLI control configuration (slash commands, etc.). */
  GET_CLI_CONFIG = 'GET_CLI_CONFIG',
  /** The account the Claude CLI is signed in with changed (login, logout or
   *  switch), so a catalogue loaded before it may be stale. No payload.
   *  outbound backend→webview */
  CLI_ACCOUNT_CHANGED = 'CLI_ACCOUNT_CHANGED',

  // -- Community conversation search and user annotations --
  SEARCH_CONVERSATIONS = 'SEARCH_CONVERSATIONS',
  CANCEL_CONVERSATION_SEARCH = 'CANCEL_CONVERSATION_SEARCH',
  GET_CONVERSATION_ANNOTATIONS = 'GET_CONVERSATION_ANNOTATIONS',
  SAVE_CONVERSATION_ANNOTATION = 'SAVE_CONVERSATION_ANNOTATION',

  // -- Canvas of a built-in chat and the user's notes of a folder --
  /** The canvas documents of a built-in chat: { workingDir, sessionId }. ACK `{ documents }`, each as
   *  `canvas.json` keeps it with `history` naming the earlier versions (number, date, author, bytes).
   *  A chat that has no canvas answers no documents. inbound webview→backend */
  GET_CANVAS = 'GET_CANVAS',
  /** The user's save in the Canvas tab: { workingDir, sessionId, id?, title?, content, kind?, language?,
   *  baseVersion? }. Without id a new document. ACK `{ document }`, or ERROR when the document moved
   *  past baseVersion meanwhile. Followed by CANVAS_CHANGED. inbound webview→backend */
  SAVE_CANVAS = 'SAVE_CANVAS',
  /** Bring an earlier version back as the newest: { workingDir, sessionId, id, version }. ACK
   *  `{ document }`. Followed by CANVAS_CHANGED. inbound webview→backend */
  RESTORE_CANVAS_VERSION = 'RESTORE_CANVAS_VERSION',
  /** Remove one canvas document: { workingDir, sessionId, id }. ACK `{}`. Followed by CANVAS_CHANGED.
   *  inbound webview→backend */
  DELETE_CANVAS = 'DELETE_CANVAS',
  /** Show an HTML canvas document as a page in the user's browser, scripts included: { workingDir,
   *  sessionId, id }. The core writes it to a file in its temp folder and the OS opener shows it.
   *  ACK `{ path }`; ERROR for a document that is not HTML. Refused from a paired device.
   *  inbound webview→backend */
  OPEN_CANVAS_IN_BROWSER = 'OPEN_CANVAS_IN_BROWSER',
  /** A user's change to a chat's canvas: { sessionId, canvasId? }. The agent's own changes arrive as
   *  `canvas_updated` engine events instead. outbound backend→webview, to every window */
  CANVAS_CHANGED = 'CANVAS_CHANGED',
  /** The user's notes of a folder: { workingDir }. ACK `{ notes }`, oldest first, each `{ id, text,
   *  createdAt, updatedAt, source }`. inbound webview→backend */
  GET_NOTES = 'GET_NOTES',
  /** Add a note (no id) or change one's text: { workingDir, id?, text, source?: { kind: 'chat' |
   *  'canvas' | 'user', sessionId?, title? } }. ACK `{ note }`. Followed by NOTES_CHANGED.
   *  inbound webview→backend */
  SAVE_NOTE = 'SAVE_NOTE',
  /** Remove one note: { workingDir, id }. ACK `{}`. Followed by NOTES_CHANGED. inbound webview→backend */
  DELETE_NOTE = 'DELETE_NOTE',
  /** A folder's notes changed (a window's save or delete, or the agent's `add_note`): { workingDir }.
   *  outbound backend→webview, to every window */
  NOTES_CHANGED = 'NOTES_CHANGED',

  // -- Harnesses, versions and CLI updates --
  /** Install state of every agent harness (Claude Code, OpenCode, DeepSeek Harness, Codex) for the Connection page. inbound webview→backend */
  GET_HARNESS_STATUS = 'GET_HARNESS_STATUS',
  /** Install an ACP harness's npm package into ~/.ai-bridge/harnesses after the user clicked Install. ACKs at once; the outcome follows as HARNESS_INSTALL_STATUS. inbound webview→backend */
  INSTALL_HARNESS = 'INSTALL_HARNESS',
  /** Outcome of INSTALL_HARNESS: { harness, status: 'installed' | 'failed', error? }. outbound backend→webview */
  HARNESS_INSTALL_STATUS = 'HARNESS_INSTALL_STATUS',

  /** Read the app/host version info. */
  GET_VERSION = 'GET_VERSION',
  /**
   * Where this build's bug reports go: by mail to the address it was made with, or to an issue on
   * GitHub when it has none. inbound webview→host; ACK `{ status: 'ok', target: 'mail' | 'issue' }`.
   */
  GET_BUG_REPORT_TARGET = 'GET_BUG_REPORT_TARGET',
  /**
   * Send the bug report form: { title, description, steps?, severity: 'low' | 'medium' | 'high',
   * includeLogs, language: 'tr' | 'en', context?: { route?, sessionId?, workingDir? },
   * attachments?: [{ name, type, data (base64) }] }. It goes by mail from the user's Outlook, or
   * opens in the browser as a filled-in GitHub issue without the context, the files and the logs.
   * inbound webview→host; ACK `{ status: 'ok', target: 'mail', to, queued }`,
   * `{ status: 'ok', target: 'issue', text }` (`text`: the whole report when it was too long for the
   * page, else null) or `{ status: 'error', reason, detail }`, reason one of invalid, tooLarge,
   * unsupported, noOutlook, outlook, noBrowser.
   */
  SEND_BUG_REPORT = 'SEND_BUG_REPORT',
  /** Detect the CLI install method + query npm for available versions (stable/latest). inbound webview→backend */
  GET_CLI_UPDATE_INFO = 'GET_CLI_UPDATE_INFO',
  /** Run the install-method-specific update command for the Claude Code CLI. inbound webview→backend */
  UPDATE_CLI = 'UPDATE_CLI',

  // -- Updating AI Bridge itself --
  /**
   * Ask the update feed whether a newer AI Bridge exists. Downloads nothing. inbound webview→backend
   * ACK `{ status: 'ok', available: boolean, version?, currentVersion, notes?, date? }`, or
   * `{ status: 'disabled', reason: 'not-configured' }` when this build has no update feed, or
   * `{ status: 'error', error }`. A check that finds an update also pushes UPDATE_AVAILABLE to every window.
   * With `{ cached: true }` it asks nothing of the feed and answers with what the last check found
   * (`available: false` when none did) and the fields of UPDATE_CHECKED once one was made, so a window that
   * opened or reloaded after the pushes learns of the update and of the check.
   */
  CHECK_FOR_UPDATE = 'CHECK_FOR_UPDATE',
  /**
   * Download the update the last check found, end the app's Claude processes, install it and restart. Sent
   * only after the user chose "Install and restart". inbound webview→backend
   * ACK `{ status: 'ok' }` when the install starts (progress follows as UPDATE_PROGRESS), `{ status: 'busy' }`
   * while a reply is streaming or a turn is queued (nothing is installed), or `{ status: 'error', error }`.
   * (The core also installs by itself once the app has been idle a while, when `autoInstallUpdates` is on.)
   */
  INSTALL_UPDATE = 'INSTALL_UPDATE',
  /**
   * The person used this window: a key, a click, a wheel turn or a pointer move, sent at most once a minute
   * (no payload). The automatic update install waits until nobody has used any window for a quarter of an
   * hour, and one that is downloading gives way. fire-and-forget webview→backend, no ACK.
   */
  REPORT_USER_ACTIVITY = 'REPORT_USER_ACTIVITY',
  /**
   * A check found a newer AI Bridge: `{ version, currentVersion, notes?, date? }`, whoever asked for it.
   * outbound backend→webview, to every window
   */
  UPDATE_AVAILABLE = 'UPDATE_AVAILABLE',
  /**
   * A check of the feed ended, whoever asked for it (a window, the start-up check, the automatic install):
   * `{ checkedAt, checkError? }`, the time in milliseconds and why the feed could not be read. What it found
   * was pushed before it as UPDATE_AVAILABLE. outbound backend→webview, to every window
   */
  UPDATE_CHECKED = 'UPDATE_CHECKED',
  /**
   * The update on offer no longer is, because the user saved another update channel. Outbound
   * broadcast (host → every webview), no payload. A check of the new channel follows.
   */
  UPDATE_WITHDRAWN = 'UPDATE_WITHDRAWN',
  /**
   * Show a URL in this window's browser preview. Inbound (webview → host), `{ url }`: what the user
   * typed, `3000` included. ACK `{ status: 'ok', url }` with the checked address, or `{ status: 'error', error }`.
   */
  OPEN_PREVIEW = 'OPEN_PREVIEW',
  /**
   * What the built-in agent is doing, for the monitor page. Inbound, no payload. ACK `{ status: 'ok', at,
   * running, chats, chatCount, scanning, errors, queue, mcp, processes }`, read from what the core holds.
   */
  GET_NATIVE_MONITOR = 'GET_NATIVE_MONITOR',
  /** Close this window's browser preview. Inbound. ACK `{ status: 'ok' | 'error', error? }`. */
  CLOSE_PREVIEW = 'CLOSE_PREVIEW',
  /**
   * Where this window's browser preview is drawn. The page is a web view of its own inside the window,
   * laid over the panel's viewport, so the panel says where that is. Inbound (webview → host),
   * `{ x, y, width, height }` in CSS pixels from the window's content corner, or `{ hidden: true }`
   * while the viewport is not on screen or something of the app's is drawn over it. Sent before a
   * preview is open too, so one that opens starts in place. ACK `{ status: 'ok' | 'error', error? }`.
   */
  SET_PREVIEW_BOUNDS = 'SET_PREVIEW_BOUNDS',
  /** Turn element picking on or off. Inbound, `{ on }`. ACK `{ status: 'ok' | 'error', error? }`. */
  SET_PREVIEW_PICKING = 'SET_PREVIEW_PICKING',
  /**
   * What the preview panel shows. Inbound, `{ sessionId? }`. ACK `{ status: 'ok', open, picking, url?,
   * ports, defaultHost }`, `ports` being the local ports this chat's background processes printed.
   */
  GET_PREVIEW_STATE = 'GET_PREVIEW_STATE',
  /** The preview of this window changed. Outbound (host → that window), `{ open, picking, url? }`. */
  PREVIEW_STATE = 'PREVIEW_STATE',
  /**
   * The element the user picked. Outbound (host → that window), `{ url, selector, text, html, truncated }`.
   * All of it is the page's own text, cleaned and bounded: untrusted, shown in the composer for the user to read.
   */
  PREVIEW_ELEMENT_PICKED = 'PREVIEW_ELEMENT_PICKED',
  /**
   * Progress of INSTALL_UPDATE: `{ downloaded, total? }` (bytes) while downloading, then `{ phase: 'installing' }`.
   * It stops with `{ phase: 'busy' }` when a reply started meanwhile (the download is kept),
   * `{ phase: 'postponed' }` when an automatic install gave way to the person or to work (the update is on
   * offer again; nothing failed) or `{ phase: 'failed', error }`. outbound backend→webview, to every window
   */
  UPDATE_PROGRESS = 'UPDATE_PROGRESS',

  // -- Diff review (request side) --
  /**
   * Open the review of a proposed edit for a pending permission request. The ACK names
   * the surface in `target`, or none when the request holds no change to show.
   */
  OPEN_DIFF = 'OPEN_DIFF',
  /**
   * inbound webview→backend: fetch the stored preview for a pending permission
   * request, so the webview can draw the review diff itself.
   *
   * The change itself stays host-side, keyed by the request: only the id
   * travels, so what is drawn is the text the host diffed.
   */
  GET_DIFF_PREVIEW = 'GET_DIFF_PREVIEW',
  /**
   * WebView→Rust: the webview sends it (payload `{ toolUseId, workingDir? }`,
   * ACKed with `status`) and the host opens a diff window for that request.
   *
   * Distinct from OPEN_DIFF, which asks for the review in the app's own window.
   * This one only opens a window pointed at a WebView route; the page inside
   * fetches the change itself with GET_DIFF_PREVIEW and answers with RESOLVE_DIFF.
   */
  OPEN_DIFF_TAB = 'OPEN_DIFF_TAB',
  /**
   * WebView→Rust, fire-and-forget: close the window opened by OPEN_DIFF_TAB, once
   * the request it was reviewing has been answered. The webview sends it (payload
   * `{ toolUseId }`) and the host closes that diff window.
   */
  CLOSE_DIFF_TAB = 'CLOSE_DIFF_TAB',
  /**
   * The reviewer's answer: which hunks of a pending edit the user kept, so the
   * host can amend the tool call to just that subset (#109). An empty selection
   * means a refusal. inbound webview→backend
   */
  RESOLVE_DIFF = 'RESOLVE_DIFF',
  /**
   * outbound backend→webview: a pending permission request was answered
   * elsewhere (the review sheet, or a diff window), so the chat prompt for it
   * should close instead of asking a question that is already settled.
   */
  PERMISSION_RESOLVED = 'PERMISSION_RESOLVED',
  /**
   * outbound backend→webview: the file a pending review is about has changed on
   * disk since the review was built, so the proposal is now stated against
   * content that no longer exists.
   *
   * Approving as-is would write the stale snapshot over whatever landed in the
   * meantime, which is the data loss in #359. The review surface shows this and
   * offers to rebuild against the current file.
   *
   * Broadcast to every webview connection; each ignores what is not theirs — the
   * payload names the tool_use_id it belongs to.
   */
  REVIEW_BASE_CHANGED = 'REVIEW_BASE_CHANGED',
  /**
   * inbound webview→backend: rebuild a pending review against the file as it is
   * on disk right now, keeping the reviewer's decisions.
   *
   * The answer carries a fresh preview, so the surface redraws from current
   * content and an approval afterwards is stated against what is really there.
   */
  REFRESH_DIFF_PREVIEW = 'REFRESH_DIFF_PREVIEW',

  // -- File / window / project navigation --
  /** Open a file with the "open files with" editor (the OS default when none is chosen). */
  OPEN_FILE = 'OPEN_FILE',
  /** Open a new chat window. */
  OPEN_NEW_TAB = 'OPEN_NEW_TAB',
  /** Open a specific session (focus/route to it). */
  OPEN_SESSION = 'OPEN_SESSION',
  /** Open the settings screen. */
  OPEN_SETTINGS = 'OPEN_SETTINGS',
  /** Open a terminal at the working directory. */
  OPEN_TERMINAL = 'OPEN_TERMINAL',
  /**
   * Open one shell of the user's own in a project folder, owned by the window
   * that asked: `{ workingDir, cols, rows, command? }`. ACK `{ status: 'ok', terminal }`
   * with `{ id, shell, title }`, or `{ status: 'error', error }`. With `command` (one
   * line the user chose in the Commands menu) the shell runs it and ends with its exit
   * code, which the last TERMINAL_OUTPUT carries. This is the
   * user typing on their own machine, never an agent tool: no sandbox and not
   * visible to the model. inbound webview→backend
   */
  TERMINAL_OPEN = 'TERMINAL_OPEN',
  /**
   * Type into one of this window's terminals: `{ terminalId, data }`. The panel keeps
   * one write in flight per terminal and sends the next only after this one's ACK, so
   * keystrokes reach the shell in the order they were typed. inbound webview→backend
   */
  TERMINAL_WRITE = 'TERMINAL_WRITE',
  /** Resize one of this window's terminals: `{ terminalId, cols, rows }`. inbound webview→backend */
  TERMINAL_RESIZE = 'TERMINAL_RESIZE',
  /** Close one of this window's terminals and end its shell: `{ terminalId }`. inbound webview→backend */
  TERMINAL_CLOSE = 'TERMINAL_CLOSE',
  /**
   * The project's own directory listing for the file panel, honouring
   * `.gitignore`: `{ workingDir, path }` (`path` is project-relative, empty for
   * the root). ACK `{ status, entries: [{ name, path, isDirectory }], truncated }`.
   * inbound webview→backend
   */
  LIST_PROJECT_DIRECTORY = 'LIST_PROJECT_DIRECTORY',
  /**
   * Read one project file for the read-only viewer: `{ workingDir, path }`.
   * ACK `{ status, content, bytes, language?, tooLarge?, limit? }`; never edits.
   * inbound webview→backend
   */
  READ_PROJECT_FILE = 'READ_PROJECT_FILE',
  /**
   * Search the text of the project's files for the file panel, honouring `.gitignore`:
   * `{ workingDir, query, regex? }`. A newer search from the same window cancels the one
   * running, and an empty query only cancels. ACK `{ status, matches: [{ path, line, column,
   * snippet }], truncated, timedOut, skippedLarge, scannedFiles }`; `status` is `ok`,
   * `cancelled` or `error`. inbound webview→backend
   */
  SEARCH_PROJECT_CONTENT = 'SEARCH_PROJECT_CONTENT',
  /**
   * Open the DevTools of the window that asked.
   *
   * Reachable ONLY from the settings screen. No key is bound to it: F12 used to
   * be, which meant the chat swallowed shortcuts that belong to the system or the
   * page, with no way to turn it off — issue #333.
   */
  OPEN_DEV_TOOLS = 'OPEN_DEV_TOOLS',
  /** Open a URL in the operating system's browser. */
  OPEN_URL = 'OPEN_URL',
  /**
   * Ask the window what frame it has: `ACK { status, decorated, maximized, platform }`.
   * A window with no OS decorations draws its own title bar; the platform names
   * how the file manager is called ("Reveal in Explorer" and so on).
   * inbound webview→backend.
   */
  GET_WINDOW_CHROME = 'GET_WINDOW_CHROME',
  /** Minimize the window that asked. inbound webview→backend. */
  WINDOW_MINIMIZE = 'WINDOW_MINIMIZE',
  /** Maximize the window that asked, or restore it when it is maximized. inbound webview→backend. */
  WINDOW_TOGGLE_MAXIMIZE = 'WINDOW_TOGGLE_MAXIMIZE',
  /** Close the window that asked, through the same path as the OS close button. inbound webview→backend. */
  WINDOW_CLOSE = 'WINDOW_CLOSE',
  /** Begin dragging the window that asked from its title bar. inbound webview→backend. */
  WINDOW_START_DRAGGING = 'WINDOW_START_DRAGGING',
  /** The page has painted: show the window, which the host opened hidden. inbound webview→backend. */
  WINDOW_READY = 'WINDOW_READY',
  /** Follow a theme in the window's native frame and background: `{ theme: 'light' | 'dark' }`. inbound webview→backend. */
  SET_WINDOW_THEME = 'SET_WINDOW_THEME',
  /** Taskbar progress and attention: `{ running, attention }`. inbound webview→backend. */
  SET_TASKBAR_STATE = 'SET_TASKBAR_STATE',
  /** Show a file in the OS file manager, selected: `{ path, workingDir? }`. inbound webview→backend. */
  REVEAL_PATH = 'REVEAL_PATH',
  /**
   * Pick one folder (to open as a project / working dir) with the host's native
   * picker, in folder mode with a single choice.
   * The ACK carries `{ path: string | null }` — null when cancelled. Waits on the
   * user, so callers use the dialog timeout.
   * inbound webview→backend.
   */
  OPEN_FOLDER_DIALOG = 'OPEN_FOLDER_DIALOG',
  /**
   * List files under the project for autocomplete/mentions. When the project's own
   * `.claude/settings*.json` name a `fileSuggestion` command the user has not trusted, the ACK also
   * carries `untrustedFileSuggestion { command, sha256 }` and the command does not run.
   */
  LIST_PROJECT_FILES = 'LIST_PROJECT_FILES',
  /**
   * Inbound webview→core: `{ workingDir }`; the ACK carries `fileSuggestion { command, sha256, trusted }`
   * of the command the project's own settings name, or `null`.
   */
  GET_FILE_SUGGESTION_TRUST = 'GET_FILE_SUGGESTION_TRUST',
  /**
   * Inbound webview→core: `{ workingDir, sha256, trusted }`. `trusted: true` trusts the project's own
   * `fileSuggestion` command whose digest the user was shown (a command that changed since is refused);
   * `false` stops trusting it. Kept globally in `~/.ai-bridge/file-suggestion-trust.json`.
   */
  UPDATE_FILE_SUGGESTION_TRUST = 'UPDATE_FILE_SUGGESTION_TRUST',
  /**
   * Native file/folder picker; the ACK carries `{ paths }`.
   * Waits on the user, so the webview request uses the dialog timeout.
   */
  PICK_FILES = 'PICK_FILES',
  /**
   * Keep a very large paste as a file the composer can attach: { text }.
   * inbound webview→host; ACK `{ status: 'ok', path, fileName }` or `{ status: 'error', error }`.
   */
  SAVE_PASTED_TEXT = 'SAVE_PASTED_TEXT',
  /**
   * Ask where to save a chat exported as Markdown, through the OS save dialog, and write it there:
   * { fileName, text }. inbound webview→host; waits on the user, so the request uses the dialog
   * timeout. ACK `{ status: 'saved', path }`, `{ status: 'cancelled' }` or `{ status: 'error', error }`.
   */
  EXPORT_CHAT = 'EXPORT_CHAT',
  /** Inbound webview→core. Prepare the working folder for chats started without a project and ACK its path. */
  OPEN_CHAT_WITHOUT_FOLDER = 'OPEN_CHAT_WITHOUT_FOLDER',
  /** List recent/known projects. */
  GET_PROJECTS = 'GET_PROJECTS',
  /**
   * Pin or unpin one project so it sorts to the top of the picker.
   * inbound webview→backend; the updated path list comes back on the ACK.
   */
  SET_PROJECT_FAVORITE = 'SET_PROJECT_FAVORITE',
  /**
   * What DELETE_PROJECT would remove for `{ path }`, for its confirmation. inbound
   * webview→backend, read only; ACK `{ status, chats: [{ agent, count }], kept, error? }`,
   * where `agent` is `claude`, `opencode`, `deepseek` or `codex` and `kept` counts the records in
   * the same storage folders that stay because they do not name this folder.
   */
  PREVIEW_DELETE_PROJECT = 'PREVIEW_DELETE_PROJECT',
  /**
   * Delete a project's chat records (Claude's under ~/.claude/projects, the external
   * agents' under ~/.ai-bridge/harness-sessions) that name its folder, including a
   * project whose working directory no longer exists on disk. A record of another
   * folder with the same storage name, or of no known folder, is kept.
   * inbound webview→backend.
   */
  DELETE_PROJECT = 'DELETE_PROJECT',
  /**
   * Set (or clear) a project's display alias and/or description, never
   * touching the real folder or ~/.claude/projects. inbound webview→backend;
   * the updated overlay comes back on the ACK.
   */
  SET_PROJECT_META = 'SET_PROJECT_META',
  /**
   * The commands of a project for the chat header's Commands menu: `{ workingDir }`.
   * ACK `{ status, commands, found }`: `commands` are the user's own (`{ id, name,
   * command }`, kept in projects.json), `found` what the project's build files suggest
   * (`{ kind: 'test' | 'build' | 'start' | 'lint', command }`). Runs nothing; a command
   * runs only when the user clicks it (TERMINAL_OPEN). inbound webview→backend.
   */
  GET_PROJECT_COMMANDS = 'GET_PROJECT_COMMANDS',
  /**
   * Keep one more command of the user's own for a project: `{ workingDir, name, command }`.
   * ACK `{ status, commands, error? }` with the project's commands as they now stand.
   * inbound webview→backend.
   */
  ADD_PROJECT_COMMAND = 'ADD_PROJECT_COMMAND',
  /**
   * Forget one command of the user's own: `{ workingDir, id }`. ACK like
   * ADD_PROJECT_COMMAND. inbound webview→backend.
   */
  DELETE_PROJECT_COMMAND = 'DELETE_PROJECT_COMMAND',
  /**
   * Put a folder `{ path }` on the project list, with or without chats, and take
   * it off the hidden list. inbound webview→backend; ACK `{ status, projects, error? }`
   * with the list as it now stands.
   */
  ADD_PROJECT = 'ADD_PROJECT',
  /**
   * Take a folder `{ path }` off the project list without deleting anything: its
   * chats stay, and ADD_PROJECT brings it back. inbound webview→backend; ACK
   * `{ status, projects }` with the list as it now stands.
   */
  HIDE_PROJECT = 'HIDE_PROJECT',
  /**
   * List the saved workspaces (main project + linked projects passed as
   * `--add-dir`) and the `{ sessionId: workspaceId }` map. Hidden workspaces
   * (made by linking a project mid-chat without saving) are included with
   * `hidden: true`; the UI keeps them out of its lists.
   * inbound webview→backend; ACK `{ status, workspaces, sessions }`.
   */
  GET_WORKSPACES = 'GET_WORKSPACES',
  /**
   * Create a workspace from `{ name, mainProject, linkedProjects,
   * readLinkedClaudeMd? }`. inbound webview→backend; ACK `{ status, workspace }`
   * or `{ status: 'error', error }`.
   */
  CREATE_WORKSPACE = 'CREATE_WORKSPACE',
  /**
   * Rename a workspace or change its linked projects / CLAUDE.md switch:
   * `{ id, name?, linkedProjects?, readLinkedClaudeMd?, includesProjectChats? }`.
   * `includesProjectChats: false` lets the main project be an environment of
   * its own again. The main project cannot change. inbound webview→backend;
   * ACK as CREATE_WORKSPACE.
   */
  UPDATE_WORKSPACE = 'UPDATE_WORKSPACE',
  /**
   * Delete a workspace `{ id }`. Its chats are listed under the main project
   * again; nothing on disk is deleted. inbound webview→backend.
   */
  DELETE_WORKSPACE = 'DELETE_WORKSPACE',
  /**
   * Link another project to a chat: `{ sessionId, workingDir, project,
   * saveAsWorkspace?, name? }`. The next send restarts the CLI with `--resume`
   * and the new `--add-dir` list. inbound webview→backend; ACK `{ status, workspace }`.
   */
  LINK_PROJECT = 'LINK_PROJECT',
  /**
   * Branch and change count of one project's git working tree:
   * `{ workingDir }` → ACK `{ status, branch: string | null, changedFiles }`.
   * inbound webview→backend.
   */
  GET_GIT_STATE = 'GET_GIT_STATE',
  /**
   * The Git panel's read of one working tree, through the read-only safe `git`:
   * `{ workingDir }` → ACK `GitStatusAnswer` (branch, upstream, staged, unstaged and untracked files).
   * inbound webview→backend.
   */
  GET_GIT_STATUS = 'GET_GIT_STATUS',
  /**
   * What `git diff` says about one file, as git printed it:
   * `{ workingDir, path, side: 'staged' | 'unstaged' | 'untracked' }` → ACK `{ status, diff, truncated }`.
   * inbound webview→backend.
   */
  GET_GIT_DIFF = 'GET_GIT_DIFF',
  /**
   * The Git panel's history, a page at a time: the commits of the branch that is checked out, newest
   * first. `{ workingDir, skip }` → ACK `GitHistoryAnswer`. inbound webview→backend.
   */
  GET_GIT_HISTORY = 'GET_GIT_HISTORY',
  /**
   * One commit of that history, by its full hash: its message and its diff against its first parent.
   * `{ workingDir, sha }` → ACK `GitCommitAnswer`. inbound webview→backend.
   */
  GET_GIT_COMMIT = 'GET_GIT_COMMIT',
  /**
   * What the summary beside a chat says of its project, read only and without a fetch:
   * `{ workingDir }` → ACK `GitSummaryAnswer` (branch, changed files and lines, how far the branch
   * is from its remote one and from the main branch it left).
   * inbound webview→backend.
   */
  GET_GIT_SUMMARY = 'GET_GIT_SUMMARY',
  /**
   * The branches of a repository, here and on its remotes, the ones worked on last first, and the
   * one the current branch most likely left: `{ workingDir }` → ACK `GitBranchesAnswer`.
   * inbound webview→backend.
   */
  GET_GIT_BRANCHES = 'GET_GIT_BRANCHES',
  /**
   * The user's click on Stage: `git add`. `{ workingDir, paths }`, or `{ workingDir, all: true }` for
   * `git add -A` → ACK `GitActionAnswer`. inbound webview→backend.
   */
  STAGE_GIT_FILES = 'STAGE_GIT_FILES',
  /**
   * The user's click on Unstage: `git reset -- <paths>`, which only changes the index.
   * `{ workingDir, paths }`, or `{ workingDir, all: true }` → ACK `GitActionAnswer`. inbound webview→backend.
   */
  UNSTAGE_GIT_FILES = 'UNSTAGE_GIT_FILES',
  /**
   * The user's click on Commit: `git commit -F <message>`, hooks and signing as the user set them.
   * `{ workingDir, message }` → ACK `GitActionAnswer`. inbound webview→backend.
   */
  CREATE_GIT_COMMIT = 'CREATE_GIT_COMMIT',
  /**
   * The user's click on Push: `git push`, with `--set-upstream` when the branch has none and one remote
   * is the obvious target. Never forces. `{ workingDir }` → ACK `GitActionAnswer`. inbound webview→backend.
   */
  PUSH_GIT_BRANCH = 'PUSH_GIT_BRANCH',
  /**
   * The user's click on Create PR: `gh pr create`. `{ workingDir, title?, body? }` (no title means `--fill`)
   * → ACK `GitActionAnswer` with `url` when gh printed one. inbound webview→backend.
   */
  CREATE_GIT_PULL_REQUEST = 'CREATE_GIT_PULL_REQUEST',
  /**
   * One model request through the provider profile that writes a commit message from the staged diff:
   * `{ workingDir, sessionId? }` → ACK `{ status, message }`, or `{ status: 'error', error }`.
   * inbound webview→backend.
   */
  WRITE_GIT_COMMIT_MESSAGE = 'WRITE_GIT_COMMIT_MESSAGE',
  /**
   * One model request through the chat's provider profile that reviews the working tree's tracked
   * changes against HEAD (staged or not), as the Board reviews a pull request; nothing is saved:
   * `{ workingDir, sessionId? }` → ACK `{ status, review: { score, verdict, summary, drafts, files,
   * withheld, durationMs } }`, or `{ status: 'error', error, reason? }`.
   * inbound webview→backend.
   */
  REVIEW_GIT_CHANGES = 'REVIEW_GIT_CHANGES',
  /**
   * Inbound webview→core: explain a development that has no pull request yet, part by part, as
   * EXPLAIN_BITBUCKET_PULL_REQUEST explains one: `{ workingDir, scope?, base?, language?, focus?,
   * parts? }` → ACK at once `{ status, explanation: <as GIT_CHANGES_EXPLANATION_CHANGED> }`; the
   * parts follow as GIT_CHANGES_EXPLANATION_CHANGED. `scope` is `branch` (the default: everything
   * since the branch left `base`, what is not committed and new files included; without `base` the
   * branch it left is found) or `uncommitted`. It is written from a copy taken at the start, so the
   * user can go on working, and nothing in the repository changes. Files whose names say they hold
   * secrets and the ones closed to the agent are left out and named. `parts` adds to the saved
   * explanation, and is refused once the files are others. An ERROR while that branch is explained.
   */
  EXPLAIN_GIT_CHANGES = 'EXPLAIN_GIT_CHANGES',
  /** Inbound webview→core: stop the explanation of the branch `workingDir` is on; the parts that are there are kept → ACK `{ status, stopped }`. */
  STOP_GIT_CHANGES_EXPLANATION = 'STOP_GIT_CHANGES_EXPLANATION',
  /** Inbound webview→core: the explanation of the branch `workingDir` is on → ACK `{ explanation: <as GIT_CHANGES_EXPLANATION_CHANGED>, root, folder, branch }`. */
  GET_GIT_CHANGES_EXPLANATION = 'GET_GIT_CHANGES_EXPLANATION',
  /** Inbound webview→core: remove the saved explanation of the branch `workingDir` is on → ACK `{ status, explanation }`. */
  DELETE_GIT_CHANGES_EXPLANATION = 'DELETE_GIT_CHANGES_EXPLANATION',
  /** Inbound webview→core: ask the model about the explained change of the branch `workingDir` is on, as ASK_BITBUCKET_EXPLANATION does; it reads the explanation and the diff it was written from. */
  ASK_GIT_CHANGES_EXPLANATION = 'ASK_GIT_CHANGES_EXPLANATION',
  /** Inbound webview→core: whether the files `workingDir` has now are the ones its saved explanation is of → ACK `{ status, current }`. Committing alone changes nothing. */
  CHECK_GIT_CHANGES_EXPLANATION = 'CHECK_GIT_CHANGES_EXPLANATION',
  /** Outbound core→webview (every window): where the explanation of one branch of a folder stands: `{ key, state, … }` as BITBUCKET_EXPLANATION_CHANGED, `step` being `change` (reading what changed) or `checkout` before the parts. Its record has `folder`, `root`, `from` (the branch), `to` (what it is compared with, or null), `scope`, `base` (the commit), `tree` (the files that were explained), `withheld?` and `tooLarge?` (files that changed and were not read) and `partly?` (the diff was cut) in place of the author and the commit. */
  GIT_CHANGES_EXPLANATION_CHANGED = 'GIT_CHANGES_EXPLANATION_CHANGED',
  /** Resolve the on-disk output path of a background task. */
  FIND_BG_TASK_OUTPUT_PATH = 'FIND_BG_TASK_OUTPUT_PATH',

  // -- Backend / process control --
  /** Restart everything the host runs for the chats (the app itself keeps running). */
  RESTART_BACKEND = 'RESTART_BACKEND',

  // -- Terminal / editor / CLI path detection --
  /** List terminal emulators available on the host. */
  GET_AVAILABLE_TERMINALS = 'GET_AVAILABLE_TERMINALS',
  /** inbound webview→backend: list code editors available on the host (for the "open files with" setting). */
  GET_AVAILABLE_EDITORS = 'GET_AVAILABLE_EDITORS',
  /** Detect the path to the `claude` CLI binary. */
  GET_DETECTED_CLI_PATH = 'GET_DETECTED_CLI_PATH',

  // -- MCP server management --
  /** List all MCP servers with status, scope, and config. inbound webview→backend */
  GET_MCP_SERVERS = 'GET_MCP_SERVERS',
  /** Reconnect (restart) a named MCP server. inbound webview→backend */
  RECONNECT_MCP_SERVER = 'RECONNECT_MCP_SERVER',
  /** Start `claude mcp login --no-browser <name>` in a PTY; ACK McpAuthenticateResponse, progress via MCP_SERVER_AUTHENTICATION_STATUS. inbound webview→backend */
  AUTHENTICATE_MCP_SERVER = 'AUTHENTICATE_MCP_SERVER',
  /** Progress of a GUI `claude mcp login` run (payload McpServerAuthenticationStatus). outbound backend→webview */
  MCP_SERVER_AUTHENTICATION_STATUS = 'MCP_SERVER_AUTHENTICATION_STATUS',
  /** Cancel the running `claude mcp login` for {name}. inbound webview→backend */
  CANCEL_MCP_SERVER_AUTHENTICATION = 'CANCEL_MCP_SERVER_AUTHENTICATION',
  /** Run `claude mcp logout <name>`. inbound webview→backend */
  CLEAR_MCP_SERVER_AUTH = 'CLEAR_MCP_SERVER_AUTH',
  /** Enable or disable a named MCP server (edits disabledMcpServers in config). inbound webview→backend */
  SET_MCP_SERVER_ENABLED = 'SET_MCP_SERVER_ENABLED',
  /** Paste the redirect URL into the running `claude mcp login` for {name, callbackUrl}. inbound webview→backend */
  SUBMIT_MCP_OAUTH_CALLBACK_URL = 'SUBMIT_MCP_OAUTH_CALLBACK_URL',
  /** Add a new MCP server via `claude mcp add-json`. inbound webview→backend */
  ADD_MCP_SERVER = 'ADD_MCP_SERVER',
  /** Remove a named MCP server via `claude mcp remove`. inbound webview→backend */
  REMOVE_MCP_SERVER = 'REMOVE_MCP_SERVER',
  /** Search the official MCP registry for installable servers. inbound webview→backend */
  SEARCH_MCP_REGISTRY = 'SEARCH_MCP_REGISTRY',
  /** Fetch the tool list of one MCP server by connecting to it (MCP tools/list). inbound webview→backend */
  GET_MCP_SERVER_TOOLS = 'GET_MCP_SERVER_TOOLS',

  // -- System sounds --
  /** List available system notification sounds. */
  LIST_SYSTEM_SOUNDS = 'LIST_SYSTEM_SOUNDS',
  /** Play a system notification sound. */
  PLAY_SYSTEM_SOUND = 'PLAY_SYSTEM_SOUND',
  /**
   * Show an operating-system notification (AI Bridge Desktop). Payload:
   * `{ title: string, body: string, sessionId?: string }`; `sessionId`, when present, is the
   * conversation the notification is about, so the host can focus its window on a click.
   * Fire-and-forget: the host does not ACK. The webview sends it instead of constructing a
   * `Notification` itself, because the desktop host draws the toast and flags the taskbar.
   * inbound webview→backend
   */
  SHOW_NOTIFICATION = 'SHOW_NOTIFICATION',

  // -- Panel focus routing --
  /** The webview reports its window gained focus, carrying { panelId } (the window label), so the host routes window-scoped pushes to the last-focused window. inbound webview→backend */
  PANEL_FOCUSED = 'PANEL_FOCUSED',

  // -- Client diagnostics --
  /** Report client (webview) environment info to the backend. */
  CLIENT_INFO = 'CLIENT_INFO',
  /** Report a client-side (webview) error to the backend. */
  CLIENT_ERROR = 'CLIENT_ERROR',

  // ───────────────────────────────────────────────────────────────────────
  // Outbound — host → webview (push events & request acknowledgements)
  // ───────────────────────────────────────────────────────────────────────

  // -- Protocol envelopes --
  /** Successful response to a request, matched by `requestId`. */
  ACK = 'ACK',
  /** Error response to a request, matched by `requestId`. */
  ERROR = 'ERROR',

  // -- Streaming (Claude CLI process → webview) --
  /** A streamed assistant turn has started. */
  STREAM_START = 'STREAM_START',
  /** A streamed assistant turn has ended. */
  STREAM_END = 'STREAM_END',
  /** Raw CLI stdout event envelope; the webview fans this out into the events below. */
  CLI_EVENT = 'CLI_EVENT',
  /**
   * Batched output of one terminal: `{ terminalId, data, exitCode }`.
   * `exitCode` is null while the shell runs, then its code once it ended.
   * outbound backend→webview, to the window that owns the terminal
   */
  TERMINAL_OUTPUT = 'TERMINAL_OUTPUT',
  /** Outbound core→webview: versioned AI Bridge runtime event, preserving optional raw provider frames. */
  ENGINE_EVENT = 'ENGINE_EVENT',
  /** Inbound webview→core: read the global native provider profile; credentials are never returned. */
  GET_NATIVE_PROVIDER = 'GET_NATIVE_PROVIDER',
  /** Inbound webview→core: read the active or most recent native delegation group, without execution. */
  GET_NATIVE_TASKS = 'GET_NATIVE_TASKS',
  /**
   * Inbound webview→core: check the plan on an open `propose_task_plan` card as the user edits it
   * (`requestId`, `plan`). Answers the plan in its one shape and its `warnings`, or the error
   * approving it would give. Changes nothing.
   */
  CHECK_NATIVE_TASK_PLAN = 'CHECK_NATIVE_TASK_PLAN',
  /**
   * Inbound webview→core: the global team templates of the built-in agent
   * (`~/.ai-bridge/native-team-templates.json`), `{templates, notice?}`. Never reads a project.
   */
  GET_NATIVE_TEAM_TEMPLATES = 'GET_NATIVE_TEAM_TEMPLATES',
  /**
   * Inbound webview→core: save a new team template `{name, description?, agents, maxParallel?, plan?, color?,
   * icon?}`; answers `{template, templates}`. A template names only enabled agents and grants nothing; a
   * colour or an icon outside `shared/identity.ts` is refused.
   */
  CREATE_NATIVE_TEAM_TEMPLATE = 'CREATE_NATIVE_TEAM_TEMPLATE',
  /** Inbound webview→core: replace the team template with this `id`, in the same shape; answers `{template, templates}`. */
  UPDATE_NATIVE_TEAM_TEMPLATE = 'UPDATE_NATIVE_TEAM_TEMPLATE',
  /** Inbound webview→core: delete the team template with this `id`; answers `{templates}`. */
  DELETE_NATIVE_TEAM_TEMPLATE = 'DELETE_NATIVE_TEAM_TEMPLATE',
  /**
   * Outbound core→webview: the team templates changed (a save, a delete, or an agent's rename that the
   * templates followed); reload them with GET_NATIVE_TEAM_TEMPLATES.
   */
  NATIVE_TEAM_TEMPLATES_UPDATED = 'NATIVE_TEAM_TEMPLATES_UPDATED',
  /**
   * Inbound webview→core: the built-in agent's memory: the entries for every chat
   * (`~/.ai-bridge/native-memory.json`) and each project's (`~/.ai-bridge/memory/projects/`),
   * `{enabled, entries, bytes, promptBytes, capture, refine, curate, projects, pending, notice?}`. On unless
   * the user turned it off, and without a size limit on what is stored. Never reads a project folder.
   */
  GET_NATIVE_MEMORY = 'GET_NATIVE_MEMORY',
  /**
   * Inbound webview→core: change memory's own settings, any of `{enabled, promptBytes, capture, refine,
   * curate}` (on or off; the ceiling of the memory message at the start of a chat, 1024 to 65536 bytes;
   * save a note when a command failed and was fixed; let the side model word it; let the side model say
   * what a turn with a correction or a struggle taught). Answers the same view as GET_NATIVE_MEMORY.
   */
  UPDATE_NATIVE_MEMORY = 'UPDATE_NATIVE_MEMORY',
  /**
   * Inbound webview→core: add an entry the user typed, `{key, text, folder?, type?}`; refuses a key in
   * use; answers the view. With `folder` (a project's `id`) it is that project's entry, of `type`
   * `rule` or `lesson`; without it, one for every chat.
   */
  CREATE_NATIVE_MEMORY_ENTRY = 'CREATE_NATIVE_MEMORY_ENTRY',
  /**
   * Inbound webview→core: replace the text of the entry with this `key`, `{key, text, folder?}`;
   * answers the view. With `folder`, the summary of that project's entry.
   */
  UPDATE_NATIVE_MEMORY_ENTRY = 'UPDATE_NATIVE_MEMORY_ENTRY',
  /**
   * Inbound webview→core: delete the entry with this `key`, `{key, folder?}`; answers the view. With
   * `folder`, that project's entry moves to the project's archive.
   */
  DELETE_NATIVE_MEMORY_ENTRY = 'DELETE_NATIVE_MEMORY_ENTRY',
  /**
   * Inbound webview→core: take back one save of a project's entry, `{folder, key, updatedAt}`: the
   * entry as that save wrote it leaves memory and the one it replaced comes back. Refused with a
   * reason when the entry changed since. Answers the view.
   */
  UNDO_NATIVE_MEMORY_ENTRY = 'UNDO_NATIVE_MEMORY_ENTRY',
  /**
   * Inbound webview→core: the user says in a chat whether a project's entry that memory delivered
   * helped, `{folder, key, hash, helpful}`. `helpful: false` writes `notHelpfulAt` into the entry's
   * frontmatter: a note is then not listed at the start of a chat and is delivered only when the user's
   * message names it; `helpful: true` takes the mark away. Refused with a reason when the entry's `hash`
   * is no longer the one the chat showed. Answers the same view as GET_NATIVE_MEMORY.
   */
  UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL = 'UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL',
  /**
   * Inbound webview→core: delete a project's archived entries for good, `{folder}`. The one place
   * memory files are deleted. Answers the view.
   */
  DELETE_NATIVE_MEMORY_ARCHIVE = 'DELETE_NATIVE_MEMORY_ARCHIVE',
  /**
   * Inbound webview→core: answer a save that waited for the user, `{id, approved}`: approved saves
   * it, otherwise it is discarded. Answers the view.
   */
  RESOLVE_NATIVE_MEMORY_PENDING = 'RESOLVE_NATIVE_MEMORY_PENDING',
  /** Inbound webview→core: list this chat's supervised background processes without starting anything. */
  GET_NATIVE_PROCESSES = 'GET_NATIVE_PROCESSES',
  /** Inbound webview→core: stop one supervised background process of this chat. */
  STOP_NATIVE_PROCESS = 'STOP_NATIVE_PROCESS',
  /** Inbound webview→core: read what one supervised background process of this chat wrote, from a byte cursor. */
  READ_NATIVE_PROCESS_OUTPUT = 'READ_NATIVE_PROCESS_OUTPUT',
  /** Outbound core→webview: a chat's supervised background processes started, ended or were stopped. */
  NATIVE_PROCESSES = 'NATIVE_PROCESSES',
  /** Inbound webview→host: inspect one verified native child, its immutable seed and original journal. */
  GET_NATIVE_TASK = 'GET_NATIVE_TASK',
  /** Inbound webview→core: branch a native conversation before one recorded send, leaving the source untouched. */
  FORK_NATIVE_SESSION = 'FORK_NATIVE_SESSION',
  /** Inbound webview→core: save one built-in chat as one file at a path the Host's save dialog asks for. */
  EXPORT_NATIVE_CHAT = 'EXPORT_NATIVE_CHAT',
  /** Inbound webview→core: ask the Host for an exported chat file and a project folder, then make a new chat there. */
  IMPORT_NATIVE_CHAT = 'IMPORT_NATIVE_CHAT',
  /** Inbound webview→host: page verified saved child changes by entry index, without executing work. */
  GET_NATIVE_TASK_CHANGES = 'GET_NATIVE_TASK_CHANGES',
  /** Inbound webview→host: page exact saved before/after bytes by opaque file ID and byte offset. */
  GET_NATIVE_TASK_CHANGE_FILE = 'GET_NATIVE_TASK_CHANGE_FILE',
  /** Inbound webview→host: open one verified retained child folder through the Host. */
  OPEN_NATIVE_TASK_FOLDER = 'OPEN_NATIVE_TASK_FOLDER',
  /** Inbound webview→core: list retained child worktree packages and their sizes; never deletes. */
  GET_NATIVE_RETENTION = 'GET_NATIVE_RETENTION',
  /** Inbound webview→core: permanently delete one user-selected retained child worktree package. */
  DELETE_NATIVE_RETENTION = 'DELETE_NATIVE_RETENTION',
  /** Inbound webview→host: cancel one exact native child and begin its owned cleanup. */
  CANCEL_NATIVE_TASK = 'CANCEL_NATIVE_TASK',
  /**
   * Inbound webview→core: give a running built-in child one message from the user, read at its next
   * step. `{ workingDir, rootSessionId, rootRunId, taskId, childSessionId, content }`; ACK
   * `{ message, waiting }`.
   */
  STEER_NATIVE_TASK = 'STEER_NATIVE_TASK',
  /**
   * Inbound webview→core: take back a message a running child has not read yet.
   * `{ workingDir, rootSessionId, rootRunId, taskId, childSessionId, messageId }`; ACK
   * `{ message, waiting }`.
   */
  CANCEL_NATIVE_TASK_STEER = 'CANCEL_NATIVE_TASK_STEER',
  /**
   * Outbound core→webview: the messages waiting for a running child, and any it ended without reading
   * (`returned`). `{ sessionId, taskId, waiting, returned }`, sent to the child chat.
   */
  NATIVE_TASK_STEERS = 'NATIVE_TASK_STEERS',
  /** Inbound webview→host: answer one exact live child permission through its subscribed root. */
  ANSWER_NATIVE_TASK_PERMISSION = 'ANSWER_NATIVE_TASK_PERMISSION',
  /**
   * Inbound webview→core: the turns of one built-in chat for the turn inspector, newest first.
   * `{ workingDir, sessionId, nativeTask? }`; ACK `{ turns: [{ seq, runId, timestamp, preview }], turnsOmitted }`.
   * Read-only.
   */
  GET_NATIVE_TURNS = 'GET_NATIVE_TURNS',
  /**
   * Inbound webview→core: one turn's model requests, tool calls and other steps in order, with totals, derived
   * from its journal records. `{ workingDir, sessionId, turnSeq, nativeTask? }`;
   * ACK `{ turn, steps, stepsOmitted, truncated, bytesRead }`. Read-only.
   */
  GET_NATIVE_TURN_TRACE = 'GET_NATIVE_TURN_TRACE',
  /**
   * Inbound webview→core: the original journal records of one step of a turn, whole and unedited.
   * `{ workingDir, sessionId, turnSeq, seqs, nativeTask? }` (1–64 seqs); ACK `{ records }`. Read-only.
   */
  GET_NATIVE_TURN_RECORDS = 'GET_NATIVE_TURN_RECORDS',
  /** Inbound webview→core: read native context accounting and latest compaction status without a provider request. */
  GET_NATIVE_COMPACTION = 'GET_NATIVE_COMPACTION',
  /** Inbound webview→core: locally preview older turns eligible for native context compaction. */
  PREVIEW_NATIVE_COMPACTION = 'PREVIEW_NATIVE_COMPACTION',
  /** Inbound webview→core: admit and enqueue one native compaction using a server-owned previewId. */
  COMPACT_NATIVE_CONTEXT = 'COMPACT_NATIVE_CONTEXT',
  /** Inbound webview→core: cancel only the native compaction identified by compactionId. */
  CANCEL_NATIVE_COMPACTION = 'CANCEL_NATIVE_COMPACTION',
  /** Inbound webview→host: one image a native turn stored, by its journaled path, hash and size; answers mimeType and base64. */
  GET_NATIVE_IMAGE = 'GET_NATIVE_IMAGE',
  /** Inbound webview→host: list native file checkpoints and pending restore/recovery state. */
  GET_NATIVE_CHECKPOINTS = 'GET_NATIVE_CHECKPOINTS',
  /** Inbound webview→host: preview current-to-restored native file changes without writing. */
  PREVIEW_NATIVE_CHECKPOINT = 'PREVIEW_NATIVE_CHECKPOINT',
  /** Inbound webview→host: execute the server-owned preview and return its durable result. */
  RESTORE_NATIVE_CHECKPOINT = 'RESTORE_NATIVE_CHECKPOINT',
  /** Inbound webview→host: cancel a native restore and safely roll back its applied prefix. */
  CANCEL_NATIVE_CHECKPOINT_RESTORE = 'CANCEL_NATIVE_CHECKPOINT_RESTORE',
  /** Inbound webview→host: resolve interrupted native restore by rollback or keeping current files. */
  RESOLVE_NATIVE_CHECKPOINT_RESTORE = 'RESOLVE_NATIVE_CHECKPOINT_RESTORE',
  /** Inbound webview→core: preview the exact parent-file diff of one retained child-task result; writes nothing. */
  PREVIEW_NATIVE_TASK_APPLY = 'PREVIEW_NATIVE_TASK_APPLY',
  /** Inbound webview→core: apply one confirmed child-task result through the checkpoint ledger. */
  APPLY_NATIVE_TASK_RESULT = 'APPLY_NATIVE_TASK_RESULT',
  /** Inbound webview→core: preview a recorded native edit and its hunks for reversion; writes nothing. */
  PREVIEW_NATIVE_EDIT_REVERT = 'PREVIEW_NATIVE_EDIT_REVERT',
  /** Inbound webview→core: revert one recorded native edit, or its selected hunks, through the checkpoint ledger. */
  REVERT_NATIVE_EDIT = 'REVERT_NATIVE_EDIT',
  /** Inbound webview→core: read the selected runtime's implemented capabilities, without starting an external CLI. */
  GET_ENGINE_CAPABILITIES = 'GET_ENGINE_CAPABILITIES',
  /** Inbound webview→core: read global native MCP config and cached discovery; never connects. */
  GET_NATIVE_MCP_SERVERS = 'GET_NATIVE_MCP_SERVERS',
  /** Inbound webview→core: read the retained MCP prompt catalogue; never connects or calls a server. */
  GET_NATIVE_MCP_PROMPTS = 'GET_NATIVE_MCP_PROMPTS',
  /** Inbound webview→core: fetch one retained MCP prompt's text from its exact enabled server revision. */
  GET_NATIVE_MCP_PROMPT = 'GET_NATIVE_MCP_PROMPT',
  /** Inbound webview→core: run the OAuth sign-in for one exact enabled HTTP/SSE server and rediscover it. */
  AUTHENTICATE_NATIVE_MCP_SERVER = 'AUTHENTICATE_NATIVE_MCP_SERVER',
  /** Inbound webview→core: cancel the in-flight native MCP OAuth sign-in for a server. */
  CANCEL_NATIVE_MCP_AUTHENTICATION = 'CANCEL_NATIVE_MCP_AUTHENTICATION',
  /** Inbound webview→core: create an inert, disabled global native MCP server. */
  CREATE_NATIVE_MCP_SERVER = 'CREATE_NATIVE_MCP_SERVER',
  /** Inbound webview→core: replace an exact native MCP revision and revoke its launch grant. */
  UPDATE_NATIVE_MCP_SERVER = 'UPDATE_NATIVE_MCP_SERVER',
  /** Inbound webview→core: delete an exact native MCP revision and cancel its work. */
  DELETE_NATIVE_MCP_SERVER = 'DELETE_NATIVE_MCP_SERVER',
  /** Inbound webview→core: explicitly authorize or revoke the exact native MCP launch configuration. */
  SET_NATIVE_MCP_SERVER_ENABLED = 'SET_NATIVE_MCP_SERVER_ENABLED',
  /** Inbound webview→core: explicitly connect and list tools for an enabled revision and client discoveryId. */
  DISCOVER_NATIVE_MCP_SERVER = 'DISCOVER_NATIVE_MCP_SERVER',
  /** Inbound webview→core: cancel only the discoveryId for this server, bypassing the serial request queue. */
  CANCEL_NATIVE_MCP_DISCOVERY = 'CANCEL_NATIVE_MCP_DISCOVERY',
  /** Outbound core→webview: invalidate native MCP cached configuration only; never trigger discovery. */
  NATIVE_MCP_SERVERS_UPDATED = 'NATIVE_MCP_SERVERS_UPDATED',
  /** Inbound webview→core: read the global user-created command prefix rules; never reads a project. */
  GET_NATIVE_PERMISSION_RULES = 'GET_NATIVE_PERMISSION_RULES',
  /** Inbound webview→core: delete one global command prefix rule by its exact id. */
  DELETE_NATIVE_PERMISSION_RULE = 'DELETE_NATIVE_PERMISSION_RULE',
  /** Inbound webview→core: add one global deny rule by its `prefix`; never reads a project. Deleting one is DELETE_NATIVE_PERMISSION_RULE. */
  CREATE_NATIVE_PERMISSION_DENY_RULE = 'CREATE_NATIVE_PERMISSION_DENY_RULE',
  /** Inbound webview→core: read the global tool approval modes and the grants saved for every chat; never reads a project. */
  GET_NATIVE_TOOL_APPROVALS = 'GET_NATIVE_TOOL_APPROVALS',
  /** Inbound webview→core: set one tool group's approval mode (`group`, `mode`: ask, chat, always or default). */
  UPDATE_NATIVE_TOOL_APPROVAL_MODE = 'UPDATE_NATIVE_TOOL_APPROVAL_MODE',
  /** Inbound webview→core: delete one grant saved for every chat by its exact `id`. */
  DELETE_NATIVE_TOOL_GRANT = 'DELETE_NATIVE_TOOL_GRANT',
  /** Inbound webview→core: what this built-in chat remembers as allowed (`sessionId`); in memory only. */
  GET_NATIVE_CHAT_GRANTS = 'GET_NATIVE_CHAT_GRANTS',
  /** Inbound webview→core: forget everything this built-in chat remembered as allowed (`sessionId`); the next call asks again. */
  CLEAR_NATIVE_CHAT_GRANTS = 'CLEAR_NATIVE_CHAT_GRANTS',
  /** Inbound webview→core: update one global native provider profile (`profileId`, else the active one); omitted apiKey keeps it, null clears it. */
  UPDATE_NATIVE_PROVIDER = 'UPDATE_NATIVE_PROVIDER',
  /** Inbound webview→core: test one saved global native provider profile without journaling anything. */
  TEST_NATIVE_PROVIDER = 'TEST_NATIVE_PROVIDER',
  /** Inbound webview→core: add one named global native provider profile, optionally copying a profile's non-secret configuration. */
  CREATE_NATIVE_PROFILE = 'CREATE_NATIVE_PROFILE',
  /** Inbound webview→core: delete one named global native provider profile; the last one is kept. */
  DELETE_NATIVE_PROFILE = 'DELETE_NATIVE_PROFILE',
  /** Inbound webview→core: list one profile's models from its documented list endpoint, cached in memory. */
  GET_NATIVE_MODELS = 'GET_NATIVE_MODELS',
  /** Inbound webview→core: turn one recording (`audio` base64, `mimeType`, optional `language`, `profileId`) into text with the profile's speech-to-text model, or the local speech engine when the profile has none and it is installed; with `voiceControl` by the engine chosen for voice control, and `complete` says whether the words are a whole command; answers `status` and `text` or `message`. Nothing is kept. */
  TRANSCRIBE_AUDIO = 'TRANSCRIBE_AUDIO',
  /** Inbound webview→core, from the dictation window only: type `text` into the program that has the keyboard focus (`Host::type_text`). Refused from a paired device. */
  TYPE_DICTATED_TEXT = 'TYPE_DICTATED_TEXT',
  /** Outbound core→webview, to the dictation window: the dictation shortcut was pressed again, so stop listening and close once the last words are typed. No payload. */
  STOP_SYSTEM_DICTATION = 'STOP_SYSTEM_DICTATION',
  /** Inbound webview→core: show the voice control bar, a small window over every program (`Host::open_voice_control`). Refused from a paired device, like every message of voice control but GET_VOICE_CONTROL. */
  OPEN_VOICE_CONTROL = 'OPEN_VOICE_CONTROL',
  /** Inbound webview→core: end what voice control does and close its bar. */
  CLOSE_VOICE_CONTROL = 'CLOSE_VOICE_CONTROL',
  /** Inbound webview→core, from the bar only: make the bar's window `width` × `height` logical pixels, as large as what it shows. */
  RESIZE_VOICE_CONTROL = 'RESIZE_VOICE_CONTROL',
  /** Inbound webview→core, from the bar only: `focused` gives its text box the keyboard; false gives it back to the program that had it. */
  FOCUS_VOICE_CONTROL = 'FOCUS_VOICE_CONTROL',
  /** Inbound webview→core, from the card's window only: make it `height` logical pixels high, as high as what it shows; the host keeps it on the screen. */
  RESIZE_VOICE_CARD = 'RESIZE_VOICE_CARD',
  /** Inbound webview→core, from the bar only: start the helper that sees and moves the desktop; answers the state VOICE_CONTROL_EVENT carries. */
  START_VOICE_CONTROL = 'START_VOICE_CONTROL',
  /** Inbound webview→core: what the user said or typed (`text`, `spoken`, `beganAgoMs` and `endedAgoMs`: how long ago they began to speak and were silent again); answers `taken`, false when a wake word is set and was not said. */
  SEND_VOICE_COMMAND = 'SEND_VOICE_COMMAND',
  /** Inbound webview→core, from the bar only: the user's voice for a live model, as they speak: `state` `begin`, `more`, `end`, `drop` (it was no speech) or `words` (`text`: speech-to-text knew them only after the end), `audio` (16-bit samples, 16,000 a second, base64), and with `end` the `text` when it is known already and `beganAgoMs`; answers `taken`. Each goes once the one before was answered. */
  SEND_VOICE_AUDIO = 'SEND_VOICE_AUDIO',
  /** Outbound core→webview, to the bar alone: play the next of the live model's voice (`audio`: 16-bit samples, 24,000 a second, base64), or be silent now (`stop`). */
  PLAY_VOICE_AUDIO = 'PLAY_VOICE_AUDIO',
  /** Inbound webview→core: a button of the bar: `action` `stop`, `pause`, `resume`, `listening` (the user began to speak, so look at the screen now), `clear` (the conversation), `copy_card` and `close_card` (the card with a longer answer), or `yes` / `no` with the question's `id`. */
  CONTROL_VOICE = 'CONTROL_VOICE',
  /** Inbound webview→core: voice control's `config` (choices, memories, routines), `notice`, `state`, `history` and the local `speech` engine. */
  GET_VOICE_CONTROL = 'GET_VOICE_CONTROL',
  /** Inbound webview→core: change the choices `patch` names, or empty the history (`clearHistory`); answers like GET_VOICE_CONTROL, with `shortcutError` when another program holds the shortcut. */
  SAVE_VOICE_CONTROL = 'SAVE_VOICE_CONTROL',
  /** Inbound webview→core: download the local speech engine and one `model` (`turkish`, `base`, `small`, `turbo`), each checked by its SHA-256; the progress comes as SPEECH_ENGINE_STATUS. */
  INSTALL_SPEECH_ENGINE = 'INSTALL_SPEECH_ENGINE',
  /** Inbound webview→core: delete one local speech `model`, or without it the engine and every model. */
  REMOVE_SPEECH_ENGINE = 'REMOVE_SPEECH_ENGINE',
  /** Outbound core→webview: the state of voice control: `open`, `session` (phase, step, question, log, queue), `speechReady`, `speechLocal`, `speechModel`, `live` (speech goes to a model that hears it). To the bar alone also `talk`: `down` while its shortcut is held, `up` when it is let go. */
  VOICE_CONTROL_EVENT = 'VOICE_CONTROL_EVENT',
  /** Outbound core→webview: the local speech engine: `available`, `models`, `installing` with its progress, `error`. */
  SPEECH_ENGINE_STATUS = 'SPEECH_ENGINE_STATUS',
  /** Inbound webview→core: list the indexes the built-in agent's `search_code` keeps under `~/.ai-bridge/code-index`, with their size. */
  GET_CODE_INDEXES = 'GET_CODE_INDEXES',
  /** Inbound webview→core: delete every `search_code` index; a chat's next search makes its project's again. Answers the list, now empty. */
  DELETE_CODE_INDEXES = 'DELETE_CODE_INDEXES',
  /** Inbound webview→core: switch this chat's profile and model from its next request, journaled when it has a transcript. */
  SET_NATIVE_MODEL = 'SET_NATIVE_MODEL',
  /** Inbound webview→core: list the user's own Markdown commands from `~/.ai-bridge/commands`; never reads a project. */
  GET_NATIVE_COMMANDS = 'GET_NATIVE_COMMANDS',
  /** Inbound webview→core: create the commands folder when it is missing and show it in the OS file manager. */
  OPEN_NATIVE_COMMANDS_FOLDER = 'OPEN_NATIVE_COMMANDS_FOLDER',
  /** Inbound webview→core: list the user's installed skills under `~/.ai-bridge/skills` and whether each is enabled. */
  GET_NATIVE_SKILLS = 'GET_NATIVE_SKILLS',
  /** Inbound webview→core: turn one installed skill on or off; the choice is global and never read from a project. */
  SET_NATIVE_SKILL_ENABLED = 'SET_NATIVE_SKILL_ENABLED',
  /** Inbound webview→core: list the user's agent files under `~/.ai-bridge/agents` and whether each is enabled. */
  GET_NATIVE_AGENTS = 'GET_NATIVE_AGENTS',
  /** Inbound webview→core: turn one agent file on or off; the choice is global and never read from a project. */
  SET_NATIVE_AGENT_ENABLED = 'SET_NATIVE_AGENT_ENABLED',
  /**
   * Inbound webview→core: one agent for the editor, `{name}`. Answers `NativeAgentDetail`: its fields, its
   * exact text and that text's `sha256`, `source` (`user`, `plugin` with `plugin`, or `app`), `problem`,
   * `color`, `icon`, `replaces` (what a file of the user's hides) and the team templates that name it.
   */
  GET_NATIVE_AGENT = 'GET_NATIVE_AGENT',
  /**
   * Inbound webview→core: write a new agent file of the user's, `{name, description, instructions, tools,
   * readOnly, color?, icon?}` or `{name, raw}`. A name the user already has is refused; an app's or a
   * plugin's name is allowed and `replaces` says which agent it now replaces (Customize). Answers
   * `NativeAgentSaved`. A refusal one field caused starts with `[field <name>] `.
   */
  CREATE_NATIVE_AGENT = 'CREATE_NATIVE_AGENT',
  /**
   * Inbound webview→core: save an agent file of the user's, `{name, newName?, baseDigest, ...fields}` or
   * `{name, newName?, baseDigest, raw}`. Only the keys the editor owns change; a file changed since
   * `baseDigest` is refused. `newName` renames it in every team template too. Answers `NativeAgentSaved`.
   */
  UPDATE_NATIVE_AGENT = 'UPDATE_NATIVE_AGENT',
  /**
   * Inbound webview→core: delete an agent file of the user's, `{name, baseDigest?}`. Answers
   * `{agents, teams, restored}`: the list, the templates that still name it, and the app's or a plugin's
   * agent that is back under that name.
   */
  DELETE_NATIVE_AGENT = 'DELETE_NATIVE_AGENT',
  /**
   * Inbound webview→core: copy an agent file the user picks in the host's file dialog into
   * `~/.ai-bridge/agents/`, under its own file name, after the same checks as a create. Answers
   * `{status: 'cancelled'}` or `NativeAgentSaved` with `status: 'ok'`. Refused from a paired device.
   */
  IMPORT_NATIVE_AGENT = 'IMPORT_NATIVE_AGENT',
  /**
   * Inbound webview→core: the built-in tools an agent's `tools` can name, from the same texts the runtime
   * sends the model: `{groups, tools: [{name, group, summary}]}`.
   */
  GET_NATIVE_TOOLS = 'GET_NATIVE_TOOLS',
  /**
   * Inbound webview→core: one model request (the side model when the active profile has one) that
   * drafts an agent from the user's words, `{text}` → `NativeAgentDraft`
   * (`{name, description, instructions, tools, readOnly}`, each null when the model gave none that
   * fits). Nothing is saved; the editor fills its fields. Refused with a reason when there is no
   * connection.
   */
  WRITE_NATIVE_AGENT_DRAFT = 'WRITE_NATIVE_AGENT_DRAFT',
  /**
   * Inbound webview→core: the same for a skill, `{text}` → `NativeSkillDraft`
   * (`{name, description, instructions, argumentHint}`). Nothing is saved.
   */
  WRITE_NATIVE_SKILL_DRAFT = 'WRITE_NATIVE_SKILL_DRAFT',
  /**
   * Inbound webview→core: one model request (the side model when the active profile has one) that writes
   * the message in the composer more clearly, `{text}` → `{text}`. Nothing is sent to a chat and nothing
   * is saved; the page puts it into the composer and can take it back.
   */
  IMPROVE_MESSAGE = 'IMPROVE_MESSAGE',
  /**
   * Inbound webview→core: one model request, the same way, that says where a chat stands: `{text,
   * language}` (the beginning and the end of the chat as the page shows them, `en` or `tr`) →
   * `ChatSummary` (`{about, done, open}`). Nothing is saved.
   */
  SUMMARIZE_CHAT = 'SUMMARIZE_CHAT',
  /** Outbound core→webview: an agent file or the agents' on/off choice changed; reload the agents (`{name?}`). */
  NATIVE_AGENTS_UPDATED = 'NATIVE_AGENTS_UPDATED',
  /**
   * Inbound webview→core: one skill for the editor, `{name}`. Answers `NativeSkillDetail`: its fields, the
   * exact `SKILL.md` and its `sha256`, `source`, `problem`, `replaces`, and its own files with whether each
   * is text the app can edit.
   */
  GET_NATIVE_SKILL = 'GET_NATIVE_SKILL',
  /**
   * Inbound webview→core: make a new skill folder of the user's, `{name, description, instructions,
   * modelInvocable, userInvocable, argumentHint?, allowedTools?}` or `{name, raw}`. A name the user already
   * has is refused; the app's or a plugin's is allowed (Customize). Answers `NativeSkillSaved`.
   */
  CREATE_NATIVE_SKILL = 'CREATE_NATIVE_SKILL',
  /**
   * Inbound webview→core: save the `SKILL.md` of a skill of the user's, `{name, newName?, baseDigest,
   * ...fields}` or `{..., raw}`; `newName` renames the folder and is refused when that name is taken.
   * Answers `NativeSkillSaved`.
   */
  UPDATE_NATIVE_SKILL = 'UPDATE_NATIVE_SKILL',
  /** Inbound webview→core: delete a skill folder of the user's with all its files, `{name, baseDigest?}`; answers `{skills, restored}`. */
  DELETE_NATIVE_SKILL = 'DELETE_NATIVE_SKILL',
  /**
   * Inbound webview→core: copy a skill folder the user picks in the host's folder dialog (for example a
   * Claude Code skill): `SKILL.md`, `references/` and `scripts/` within the limits; a link refuses it.
   * Answers `{status: 'cancelled'}` or `NativeSkillSaved` with `status: 'ok'` and `skipped`. Refused from a
   * paired device.
   */
  IMPORT_NATIVE_SKILL = 'IMPORT_NATIVE_SKILL',
  /** Inbound webview→core: one text file of a skill, `{name, path}`; answers `{name, path, content, sha256, bytes}`. */
  GET_NATIVE_SKILL_FILE = 'GET_NATIVE_SKILL_FILE',
  /**
   * Inbound webview→core: create or replace one text file of a skill of the user's, or move one,
   * `{name, path, content?, newPath?, baseDigest?}` (`baseDigest` when replacing). Answers
   * `{skill, file: {path, sha256}}`.
   */
  UPDATE_NATIVE_SKILL_FILE = 'UPDATE_NATIVE_SKILL_FILE',
  /** Inbound webview→core: delete one file of a skill of the user's, `{name, path, baseDigest?}`; answers `{skill}`. */
  DELETE_NATIVE_SKILL_FILE = 'DELETE_NATIVE_SKILL_FILE',
  /**
   * Inbound webview→core: copy files the user picks in the host's file dialog into `folder` (`references`,
   * `scripts` or a folder below one) of a skill of the user's, `{name, folder}`. Answers `{status:
   * 'cancelled'}` or `{status: 'ok', added, skipped, skill}`. Refused from a paired device.
   */
  ADD_NATIVE_SKILL_FILES = 'ADD_NATIVE_SKILL_FILES',
  /** Outbound core→webview: a skill or the skills' on/off choice changed; reload the skills (`{name?}`). */
  NATIVE_SKILLS_UPDATED = 'NATIVE_SKILLS_UPDATED',
  /** Inbound webview→core: read the global command hooks, their state and whether this exact file is enabled. */
  GET_NATIVE_HOOKS = 'GET_NATIVE_HOOKS',
  /** Inbound webview→core: add one command hook; the grant moves only if it matched the file before the edit. */
  ADD_NATIVE_HOOK = 'ADD_NATIVE_HOOK',
  /** Inbound webview→core: delete one hook by the id Settings showed. */
  DELETE_NATIVE_HOOK = 'DELETE_NATIVE_HOOK',
  /**
   * Inbound webview→core: grant the exact bytes of the hooks file the user has reviewed,
   * `{ sha256 }` of the list Settings showed; a file that changed since is refused.
   */
  ENABLE_NATIVE_HOOKS = 'ENABLE_NATIVE_HOOKS',
  /**
   * Inbound webview→core: the user's switch on one of the app's own hooks, `{ id, enabled }`.
   * The answer is the hooks list, as for `GET_NATIVE_HOOKS`.
   */
  SET_NATIVE_APP_HOOK_ENABLED = 'SET_NATIVE_APP_HOOK_ENABLED',
  /** inbound: Settings asks for the plugins in `~/.ai-bridge/plugins`, each with its state, its contents and the digest a click refers to. */
  GET_NATIVE_PLUGINS = 'GET_NATIVE_PLUGINS',
  /** inbound: the user picks a local folder to copy in as a plugin, which stays off until they turn it on. */
  INSTALL_NATIVE_PLUGIN = 'INSTALL_NATIVE_PLUGIN',
  /** inbound: the user turns a plugin on, for the `sha256` the page showed, or off. */
  SET_NATIVE_PLUGIN_ENABLED = 'SET_NATIVE_PLUGIN_ENABLED',
  /** inbound: the user grants the hooks of a plugin that is on, for the `sha256` the page showed. */
  ENABLE_NATIVE_PLUGIN_HOOKS = 'ENABLE_NATIVE_PLUGIN_HOOKS',
  /** inbound: the user deletes the app's copy of a plugin. */
  DELETE_NATIVE_PLUGIN = 'DELETE_NATIVE_PLUGIN',
  /** inbound: the user opens the plugins folder. */
  OPEN_NATIVE_PLUGINS_FOLDER = 'OPEN_NATIVE_PLUGINS_FOLDER',
  /**
   * Inbound webview→core: Settings' Check again. The core looks again for what the app's own plugins
   * need (Node.js, a browser), starts what they install for themselves that has not run yet, and
   * answers the plugins list, as for `GET_NATIVE_PLUGINS`.
   */
  CHECK_NATIVE_PLUGINS = 'CHECK_NATIVE_PLUGINS',
  /**
   * Inbound webview→core: Settings' Install again of one of the app's plugins that installs a program
   * of its own (Serena), `{ name }`. Answers the plugins list while the install runs.
   */
  REINSTALL_NATIVE_PLUGIN = 'REINSTALL_NATIVE_PLUGIN',
  /**
   * Inbound webview→core: the key one of the app's plugins sends to its own service, `{ name, id,
   * value }`; an empty `value` removes it. The key goes to the credential store. Answers the plugins
   * list, which says only whether a key is saved, never the key.
   */
  SET_NATIVE_PLUGIN_KEY = 'SET_NATIVE_PLUGIN_KEY',
  /** inbound: the user signs in to a provider profile (`profileId`, `flow`: browser or device); answers `{url}` or `{userCode, verificationUri, ...}`, never a token. */
  SIGN_IN_NATIVE_PROVIDER = 'SIGN_IN_NATIVE_PROVIDER',
  /** inbound: the user gives up a sign-in that is under way (`profileId`). */
  CANCEL_NATIVE_PROVIDER_SIGN_IN = 'CANCEL_NATIVE_PROVIDER_SIGN_IN',
  /** inbound: the user signs out of a provider profile (`profileId`); its tokens are forgotten. */
  SIGN_OUT_NATIVE_PROVIDER = 'SIGN_OUT_NATIVE_PROVIDER',
  /** outbound: a provider sign-in ended (`profileId`, `status`: ok or failed, `error`). */
  NATIVE_PROVIDER_SIGN_IN_FINISHED = 'NATIVE_PROVIDER_SIGN_IN_FINISHED',
  /** Inbound webview→core: show the folder that holds the global hooks file. */
  OPEN_NATIVE_HOOKS_FOLDER = 'OPEN_NATIVE_HOOKS_FOLDER',
  /**
   * Inbound webview→core: token usage per chat and per day, read from the built-in agent's journals on request:
   * `{ workingDir?, utcOffsetMinutes? }` (no `workingDir` reads every project). Bounded and read-only. ACK `{ totals,
   * chats, days, truncated, scannedFiles, scannedBytes, chatsOmitted, daysOmitted }`.
   */
  GET_NATIVE_USAGE = 'GET_NATIVE_USAGE',
  /** Inbound webview→core: read the built-in agent's system prompt in use, its default and any notice; global only. */
  GET_NATIVE_SYSTEM_PROMPT = 'GET_NATIVE_SYSTEM_PROMPT',
  /** Inbound webview→core: save the built-in agent's system prompt; global only, used from the next model request. */
  UPDATE_NATIVE_SYSTEM_PROMPT = 'UPDATE_NATIVE_SYSTEM_PROMPT',
  /** Inbound webview→core: delete the edited system prompt so the built-in agent returns to its default. */
  DELETE_NATIVE_SYSTEM_PROMPT = 'DELETE_NATIVE_SYSTEM_PROMPT',
  /** Outbound host→webview: this chat's journal waits for the disk, or has stopped waiting. Payload: `sessionId`, `holding`, and while holding `records`, `bytes`, `message` and, when the turn or summary ended (Stop) with records still waiting, `stopped: true`; while a turn runs with less than 1 GiB free on the disk that holds the chat, also `lowSpace: true`, `freeBytes` and `journalBytes`. */
  NATIVE_JOURNAL_STATUS = 'NATIVE_JOURNAL_STATUS',
  /** Outbound host→webview: the message the user may send next, after a built-in chat's turn ended (Claude Code's prompt suggestions, `promptSuggestionEnabled`). Payload: `sessionId`, `runId` (the turn it follows) and `suggestion` (one line). Never journaled; the composer shows it greyed out while its box is empty, Tab or the right arrow puts it in the box, and typing dismisses it. Not sent for a delegated task, in plan mode, while a goal works, or once another turn of the chat started. */
  PROMPT_SUGGESTION = 'PROMPT_SUGGESTION',
  /** Inbound webview→core: read the optional formatter after an edit from the global settings. */
  GET_NATIVE_FORMATTER = 'GET_NATIVE_FORMATTER',
  /** Inbound webview→core: save the optional formatter after an edit (`enabled`, `extensions`, `command`); global only. */
  UPDATE_NATIVE_FORMATTER = 'UPDATE_NATIVE_FORMATTER',
  /** Inbound webview→core: read the global web search choices (provider, fallback, page reader, ranker, SearXNG address) and which services hold a key; never returns a key. */
  GET_NATIVE_WEB_SEARCH = 'GET_NATIVE_WEB_SEARCH',
  /** Inbound webview→core: save any of the web search choices: `provider` (`auto`: the free services in turn, `serper`, `exa`, `parallel`, `tinyfish`, `firecrawl`, `tavily`, `searxng` or `off`), `fallback` (a provider or null), `scraper` (`builtin`, `firecrawl`, `tavily`, `serper` or `off`), `reranker` (`local`, `jina`, `cohere` or `off`) and `searxngUrl`; global only. */
  UPDATE_NATIVE_WEB_SEARCH = 'UPDATE_NATIVE_WEB_SEARCH',
  /** Inbound webview→core: set one web search service's key (`service`, the chosen provider's when absent) from a typed string, or clear it with null. */
  SET_NATIVE_WEB_SEARCH_KEY = 'SET_NATIVE_WEB_SEARCH_KEY',
  /** Inbound webview→core: run one fixed harmless query through the whole web search pipeline and report the provider used, the results and the pages read. */
  TEST_NATIVE_WEB_SEARCH = 'TEST_NATIVE_WEB_SEARCH',
  /** Inbound webview→core: read the Jira, Bitbucket and Confluence Data Center connections (`jira`, `bitbucket`, `confluence`: `url`, `hasToken`; `tokenLocation`, `notice`); never returns a token. `jira` also carries the board's saved view: `jql` (null for the default question), `boardId` (null for none), `issueSource` (`query` or `board`, as it will be used: `board` only while a board is saved), `sprintId` (the sprint picked on the board, or null for the first active one) and `queries` (the saved queries, `{ id, name, jql }` each, in the order they were saved). `bitbucket` also carries `autoReview`. */
  GET_ATLASSIAN_CONNECTIONS = 'GET_ATLASSIAN_CONNECTIONS',
  /** Inbound webview→core: save one server's address (`product`: `jira`, `bitbucket` or `confluence`, `url`: a string, or null to forget it) → ACK the view of GET_ATLASSIAN_CONNECTIONS. */
  UPDATE_ATLASSIAN_CONNECTION = 'UPDATE_ATLASSIAN_CONNECTION',
  /** Inbound webview→core: set one server's personal access token (`product`, `token`: a typed string, or null to clear it) → ACK the view of GET_ATLASSIAN_CONNECTIONS. */
  SET_ATLASSIAN_TOKEN = 'SET_ATLASSIAN_TOKEN',
  /** Inbound webview→core: the user's connection test of one server (`product`) → ACK `{ product, status, server, user }`, the server's own JSON as it came (Bitbucket adds `userName`). */
  TEST_ATLASSIAN_CONNECTION = 'TEST_ATLASSIAN_CONNECTION',
  /** Inbound webview→core: save the board's Jira view (`jql`: a string, or null for the default `assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC`; `boardId`: a number, or null for none; `issueSource`: `query` for the saved question or `board` for the chosen board's own issues, an ERROR that says to choose a board first when none is saved or given; `sprintId`: the sprint picked among the board's active ones, or null for the first; any may be left out and then stays). Another `boardId` clears `sprintId`; a null `boardId` clears `sprintId` and `issueSource` → ACK the view of GET_ATLASSIAN_CONNECTIONS, whose `jira` carries `jql`, `boardId`, `issueSource`, `sprintId` and `queries`. */
  UPDATE_JIRA_BOARD_VIEW = 'UPDATE_JIRA_BOARD_VIEW',
  /** Inbound webview→core: save a Jira question under a name (`name`: 1 to 80 characters after trimming; `jql`: not empty). A name that exists, compared without case, gets the new JQL and keeps its id and place; at most 50 are kept → ACK the view of GET_ATLASSIAN_CONNECTIONS, whose `jira.queries` lists them (`{ id, name, jql }`). */
  CREATE_JIRA_QUERY = 'CREATE_JIRA_QUERY',
  /** Inbound webview→core: forget one saved Jira query (`id`; one that is not there is not an error) → ACK the view of GET_ATLASSIAN_CONNECTIONS. */
  DELETE_JIRA_QUERY = 'DELETE_JIRA_QUERY',
  /** Inbound webview→core: one page (50) of the board's issues from `startAt` (0 when absent) → ACK `{ jql, search, work, source, sprint, sprints }`; `work` is what the user started from issues (`atlassian-work.json`). With the saved `issueSource` `query`: `source: 'query'`, `jql` the saved question or the default, `search` Jira's `/rest/api/2/search` answer as it came, `sprint: null`, `sprints: []`. With `board`: `jql` is the saved question or null (only a saved one narrows the issues), and when the board has an active sprint `source: 'sprint'`, `sprint` the sprint used (the saved `sprintId` when it is still active, else the first) and `sprints` every active sprint, each as `/rest/agile/1.0/board/{id}/sprint?state=active` gave it, `search` the answer of `/rest/agile/1.0/board/{id}/sprint/{sprintId}/issue` as it came; when the board has no sprints or no active one `source: 'board'`, `sprint: null`, `sprints: []`, `search` the answer of `/rest/agile/1.0/board/{id}/issue` as it came (both have the search's `startAt`, `maxResults`, `total`, `issues`). */
  GET_JIRA_ISSUES = 'GET_JIRA_ISSUES',
  /** Inbound webview→core: one issue (`key`, such as `PRJ-123`) → ACK `{ issue, branch, work }`, Jira's `/rest/api/2/issue/{key}?expand=renderedFields` answer as it came. */
  GET_JIRA_ISSUE = 'GET_JIRA_ISSUE',
  /** Inbound webview→core: the transitions the user may make on one issue now (`key`) → ACK `{ transitions }`, Jira's answer as it came (its own `transitions` array, with each one's fields). */
  GET_JIRA_TRANSITIONS = 'GET_JIRA_TRANSITIONS',
  /** Inbound webview→core: the user moved an issue: make one transition (`key`, `transitionId`) → ACK `{ status: 'ok' }`, or ERROR with Jira's own words (a screen that needs a field, a transition no longer allowed). */
  TRANSITION_JIRA_ISSUE = 'TRANSITION_JIRA_ISSUE',
  /** Inbound webview→core: a page (50) of the Jira Software boards the user can see (`name` to narrow, `startAt`) → ACK `{ boards }`, Jira's `/rest/agile/1.0/board` answer as it came. The board picker asks for page after page until `isLast`. */
  GET_JIRA_BOARDS = 'GET_JIRA_BOARDS',
  /** Inbound webview→core: one board's columns (`boardId`) → ACK `{ configuration }`, Jira's `/rest/agile/1.0/board/{id}/configuration` answer as it came. */
  GET_JIRA_BOARD_CONFIGURATION = 'GET_JIRA_BOARD_CONFIGURATION',
  /** Inbound webview→core: which Bitbucket repository the folder `workingDir` is a clone of, from its git remotes → ACK `{ repository: { projectKey, slug, remote } | null, api?, error? }`; `api` is the server's repository JSON as it came, when the token can read it. */
  GET_BITBUCKET_REPOSITORY = 'GET_BITBUCKET_REPOSITORY',
  /** Inbound webview→core: start work on a Jira issue (`key`) in a folder (`workingDir`): with `branch`, the user's `git switch` onto it (`-c` when it does not exist) → ACK `{ status, key, prompt, work, branch: 'created' | 'switched' | 'current' | null }`. `prompt` is the first message of the chat; `work` is the record kept in `atlassian-work.json`. In an environment of several folders, `workspace` names it (`workingDir` must be its main folder) and `folders` lists other folders of it to put on the same branch; every one is checked before any switches, the record keeps `workspace` and `folders`, and the ACK adds `folders: [{ workingDir, branch }]`. */
  START_JIRA_ISSUE_WORK = 'START_JIRA_ISSUE_WORK',
  /** Inbound webview→core: the first message of a chat started from a Jira issue (`key`; `language` optional, the name of the language to write in, such as `Turkish`). The issue's attachments are copied to `~/.ai-bridge/jira-attachments/<KEY>/`, and the model reads the issue, its comments and the pictures it can see and writes the task in its own words → ACK `{ status, key, prompt, written, error?, attachments }`. `attachments`: per attachment `{ attachment, path, attach?: 'image' | 'file', mimeType?, base64?, reason? }`, `attachment` Jira's entry as it came, `base64` only for a picture the message carries. `written` false: the model was not reached, `error` says why and `prompt` is the issue's own text. Nothing is sent to a chat. */
  WRITE_JIRA_ISSUE_PROMPT = 'WRITE_JIRA_ISSUE_PROMPT',
  /** Inbound webview→core: take an issue's started work (`key`) off the board → ACK `{ status }`. The folder and its branch stay. */
  FORGET_JIRA_ISSUE_WORK = 'FORGET_JIRA_ISSUE_WORK',
  /** Inbound webview→core: every worklog of one issue (`key`) → ACK `{ worklogs }`, Jira's `/rest/api/2/issue/{key}/worklog` answer as it came (`startAt`, `maxResults`, `total`, `worklogs`, oldest first). */
  GET_JIRA_WORKLOGS = 'GET_JIRA_WORKLOGS',
  /** Inbound webview→core: the worklogs chats proposed with `jira_propose_worklog` that wait for the user → ACK `{ worklogs: [{ id, key, timeSpent, date, comment?, sessionId, proposedAt }] }`. None of them is in Jira. */
  GET_JIRA_WORKLOG_DRAFTS = 'GET_JIRA_WORKLOG_DRAFTS',
  /** Inbound webview→core: add one worklog to Jira, by the user's click. With `id`, the user confirmed one a chat proposed: it is added as proposed and taken off the list. Without `id`, the user wrote it on an issue: `key`, `timeSpent` (Jira's format, `2h`, `1h 30m`), `date` (YYYY-MM-DD), `comment` optional. → ACK `{ status, worklog, worklogs }`; `worklog` is Jira's JSON as it came, `worklogs` the proposals still waiting. */
  CREATE_JIRA_WORKLOG = 'CREATE_JIRA_WORKLOG',
  /** Inbound webview→core: the user discarded one proposed worklog (`id`) → ACK `{ status, worklogs }`. Nothing is sent to Jira. */
  DELETE_JIRA_WORKLOG_DRAFT = 'DELETE_JIRA_WORKLOG_DRAFT',
  /** Inbound webview→core: what a pull request from the branch of `workingDir` would be (`key` optional, for the title) → ACK `{ repository, branch, upstream, ahead, target, title, pullRequests }`; `target` (the default branch) and `pullRequests` (those already out of the branch) are Bitbucket's JSON as it came. */
  GET_BITBUCKET_PULL_REQUEST_DRAFT = 'GET_BITBUCKET_PULL_REQUEST_DRAFT',
  /** Inbound webview→core: the model drafts a pull request description from the commits and diff of the branch of `workingDir` against `target` (`key` optional) → ACK `{ status, description }`. Nothing is sent to Bitbucket. */
  WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION = 'WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION',
  /** Inbound webview→core: open a pull request from the branch of `workingDir` into `target` (`title`, `description`, `reviewers`: user names, `key` optional) → ACK `{ status, pullRequest }`, Bitbucket's JSON as it came. */
  CREATE_BITBUCKET_PULL_REQUEST = 'CREATE_BITBUCKET_PULL_REQUEST',
  /** Inbound webview→core: Bitbucket users by a typed `filter`, for reviewers → ACK `{ users }`, Bitbucket's `/users` page as it came. */
  GET_BITBUCKET_USERS = 'GET_BITBUCKET_USERS',
  /** Inbound webview→core: every pull request out of `branch` of the repository `workingDir` is a clone of → ACK `{ repository, pullRequests }`. */
  GET_BITBUCKET_BRANCH_PULL_REQUESTS = 'GET_BITBUCKET_BRANCH_PULL_REQUESTS',
  /** Inbound webview→core: the token user's open pull requests in one `role` (`REVIEWER`, `AUTHOR`), from `start` → ACK `{ pullRequests, builds }`, Bitbucket's dashboard page as it came and how the builds of their latest commits went (counts by commit; null when Bitbucket did not say). */
  GET_BITBUCKET_PULL_REQUESTS = 'GET_BITBUCKET_PULL_REQUESTS',
  /** Inbound webview→core: one pull request (`projectKey`, `slug`, `id`) → ACK `{ pullRequest, diff, activities, merge, mergeError, review }`: the first three and `merge` (Bitbucket's answer on whether it can be merged: `canMerge`, `conflicted`, `vetoes`; null with `mergeError` when the server did not say) are Bitbucket's JSON as it came, `review` is the app's review as BITBUCKET_REVIEW_CHANGED carries one. */
  GET_BITBUCKET_PULL_REQUEST = 'GET_BITBUCKET_PULL_REQUEST',
  /** Inbound webview→core: the first page (50) of one pull request's activities (`projectKey`, `slug`, `id`), for the comments a row of the Pull requests list shows → ACK `{ activities }`, Bitbucket's `/activities` page as it came, newest first. */
  GET_BITBUCKET_PULL_REQUEST_ACTIVITIES = 'GET_BITBUCKET_PULL_REQUEST_ACTIVITIES',
  /** Inbound webview→core: post one comment on a pull request (`projectKey`, `slug`, `id`, `text`, optional `anchor: { path, line?, lineType?, fileType? }` or `parentId`; optional `draftId`: the draft of the saved review this comment is, marked as posted, with the number Bitbucket gave the comment as its `commentId`, once Bitbucket took it; with it an optional `reviewedAt`: the review the number belongs to, as numbers start again in every review; optional `commit`, the commit a draft with an `anchor` was written at, and `code`, what the anchor's line said then: when the branch has another commit now, the comment goes to where that line is, and is not posted when the line cannot be found) → ACK `{ status: 'ok', comment, anchor }` or, with nothing posted, `{ status: 'moved', anchor }` (the file is what is left) or `{ status: 'moved', place, text }` (the file left the diff too). */
  CREATE_BITBUCKET_PULL_REQUEST_COMMENT = 'CREATE_BITBUCKET_PULL_REQUEST_COMMENT',
  /** Inbound webview→core: the token user's verdict on a pull request (`status`: `APPROVED`, `NEEDS_WORK`, `UNAPPROVED`) → ACK `{ status, participant }`. */
  SET_BITBUCKET_PULL_REQUEST_STATUS = 'SET_BITBUCKET_PULL_REQUEST_STATUS',
  /** Inbound webview→core: merge a pull request (`projectKey`, `slug`, `id`, `version`: the pull request's `version` the window showed) with the repository's default merge strategy → ACK `{ status, pullRequest }`, the merged pull request as Bitbucket answered it. An ERROR, with Bitbucket's words, when the pull request changed since that version or a merge check vetoes it. */
  MERGE_BITBUCKET_PULL_REQUEST = 'MERGE_BITBUCKET_PULL_REQUEST',
  /**
   * Inbound webview→core: put a clone of the pull request's repository (`workingDir`) on the pull
   * request's own branch (`projectKey`, `slug`, `id`), so a chat started there can fix the comments
   * the user chose. The user's own git: a fetch of that branch from the clone's remote, `git switch`
   * onto it (made to track the remote's copy when the clone has none), then a fast-forward when the
   * branch is only behind. Changes not committed come along; nothing is discarded, merged or pushed.
   * → ACK `{ status, branch, switched: 'current' | 'switched' | 'created', updated, ahead, behind,
   * updateError? }` (`ahead`/`behind`: the branch against the remote's copy). An ERROR, in git's or
   * Bitbucket's words, when the folder is not a clone of that repository, the pull request comes from
   * a fork, or git refuses the fetch or the switch.
   */
  SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH = 'SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH',
  /**
   * Inbound webview→core: write the pull request comments the user ticked as one PDF, at the path the
   * OS save dialog answers: `{ fileName, document: { title, facts: [{ label, value }], sections:
   * [{ heading, items: [{ author, details: string[], text, depth }] }], pageLabel } }`, every word
   * already in the user's language (`{page}` and `{pages}` in `pageLabel`). Waits on the user, so the
   * request uses the dialog timeout. ACK `{ status: 'saved', path }`, `{ status: 'cancelled' }` or
   * `{ status: 'error', error }`; an ERROR for a document that is missing or not valid. Refused from a
   * paired device (it opens a dialog on the computer).
   */
  EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS = 'EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS',
  /** Inbound webview→core: review a pull request now and answer the saved review, posting nothing → ACK `{ status, source: 'agent' | 'model', agent, score, verdict, counts, summary, drafts: [{ id, text, severity?, anchor?, said? }], merge, commit, reviewedAt, durationMs, reviewers?, audited?, saidChecked?, dismissed? }` (`durationMs`: how long the review took, from its start to the save). A draft a comment on the pull request already says, in any words, carries `said: { commentId, author, text }` and is never posted; `saidChecked` is the newest comment the drafts were compared with. `dismissed`: the findings the user discarded one by one in this pull request's reviews, which the review was told not to raise again. The built-in agent reads the branch in a checkout of its own: of the clone `workingDir` names (a clone of its repository), or without one of the app's own copy of the repository (`~/.ai-bridge/review-repos/`). Two to four of its reviewers read it at the same time, by the size of the change (`reviewers`), and an auditor checks and merges their findings (`audited`: false when it could not finish and the reports were merged unchecked). With `diffOnly: true` the model reads the diff alone, as it also does when the agent could not review: the answer then carries `fallback`, why. With `teamId` (the id of one of the user's team templates; refused with `diffOnly`), each of that team's agents that is on reads the whole pull request instead, on its own agent file's instructions and model, as many at once as the team's tasks at once allow (`reviewers`: how many), and the answer carries `team: { id, name, agents, unavailable?, color?, icon? }`; an ERROR when the team no longer exists or none of its agents is on. Both follow the `code-reviewer` agent's instructions when that agent is on (with a team, the auditor does). It starts at once and takes none of the places of the reviews the app starts by itself; while it runs, BITBUCKET_REVIEW_CHANGED says what it is waiting for. An ERROR when a review of that pull request is running. */
  REVIEW_BITBUCKET_PULL_REQUEST = 'REVIEW_BITBUCKET_PULL_REQUEST',
  /** Inbound webview→core: every review of a pull request the app has, saved or under way → ACK `{ reviews: { '<projectKey>/<slug>/<id>': <as BITBUCKET_REVIEW_CHANGED> }, autoReview, atOnce }`. `atOnce` is how many of the reviews the app starts by itself run at the same time: 1, since each is a team of the agent on the gateway the user's chats use. */
  GET_BITBUCKET_REVIEWS = 'GET_BITBUCKET_REVIEWS',
  /** Inbound webview→core: the board lists these pull requests (`pullRequests: [{ projectKey, slug, id, commit? }]`); review the ones with no review at their commit, the built-in agent reading each branch in the app's own copy of the repository (the diff alone, with `fallback` in the record, when it cannot) → ACK at once `{ status, autoReview, queued: [key] }`, the reviews follow as BITBUCKET_REVIEW_CHANGED. Nothing is queued while automatic review is off. At most 20 per request; one runs at a time (GET_BITBUCKET_REVIEWS's `atOnce`), in the order they were queued. When the gateway asks a review for a wait longer than a minute, that review fails with the gateway's words and is queued again at the next look, and none of these starts until the wait is over (each waiting one says until when in `restUntil`). */
  QUEUE_BITBUCKET_REVIEWS = 'QUEUE_BITBUCKET_REVIEWS',
  /** Inbound webview→core: the user discarded drafts of a saved review (`projectKey`, `slug`, `id`, `draftIds: number[]`, `reviewedAt?`: the review the numbers belong to, as numbers start again in every review, `remember?: boolean`) → ACK `{ status, review }`. The review's score, verdict and counts are worked out again from the drafts that are left (posted ones count); its summary stays. With `remember: true` (discarded one by one, as not worth raising) they are kept in the review's `dismissed`, carried over to the pull request's next reviews, which are told not to raise them again; without it (clearing every draft) nothing is remembered. */
  DELETE_BITBUCKET_REVIEW_DRAFTS = 'DELETE_BITBUCKET_REVIEW_DRAFTS',
  /** Inbound webview→core: before the user posts drafts of a saved review (`projectKey`, `slug`, `id`), compare its open drafts with the comments people made on the pull request since the last comparison, by the model, and mark the ones a comment already says (`said: { commentId, author, text }`; such a draft is never posted) → ACK `{ status, marked, review }`, `review` as BITBUCKET_REVIEW_CHANGED carries one. An ERROR when the comments or the model could not be reached; the review stays as it was. */
  CHECK_BITBUCKET_REVIEW_DRAFTS = 'CHECK_BITBUCKET_REVIEW_DRAFTS',
  /** Inbound webview→core: turn the reviews the app starts by itself on or off (`enabled`) → ACK the view of GET_ATLASSIAN_CONNECTIONS, whose `bitbucket` carries `autoReview`. */
  SET_BITBUCKET_AUTO_REVIEW = 'SET_BITBUCKET_AUTO_REVIEW',
  /** Outbound core→webview (every window): where one pull request's review stands: `{ key, state: 'none' | 'queued' | 'reviewing' | 'done' | 'failed', review, queuedAt?, position?, restUntil?, source?, agent?, team?, since?, stage?, stageSince?, reviewers?, diffStats?, received?, error? }`. `review` is the saved one (it stays while a new one runs) or null; a finished one carries `durationMs`, how long it took from its start to the save. While `queued`: `queuedAt` (ISO time) and `position` in the line (1 starts next; sent again to every waiting review when the line moves), and while the line rests because the gateway asked for a long wait, `restUntil` (ISO time) until which no automatic review starts. While `reviewing`: `source`, `agent` and `since` say who is reviewing since when (`source` turns from `agent` to `model` when the agent could not review and the diff is read instead), and `team` the user's team the review was asked of, when it was; `stage` is what the review is waiting for (`pullRequest`: the pull request from Bitbucket, `diff`: its diff, `fetch` and `checkout`: git, for a review in a checkout only, `model`: the model's reply to the diff or the agent's reviewers reading the branch, `verify`: the auditor checking the reviewers' findings against the code and merging them, `drafts`: the comments being checked against the diff, `merge`: Bitbucket's answer on merging, which is asked for beside the model and is a stage only when it is still out afterwards) and `stageSince` the ISO time that stage began; `reviewers: { total, done }`: how many of the agent's reviewers there are and how many have answered, from the moment they started (it stays while the auditor works); `diffStats: { files, added, removed }` from the moment the diff was read; `received`: the characters of the model's reply so far (its text and its thinking), only in stage `model` of a review from the diff and only when the provider streams. A change of `received` is sent at most twice a second, every other change at once. */
  BITBUCKET_REVIEW_CHANGED = 'BITBUCKET_REVIEW_CHANGED',
  /** Inbound webview→core: the changelog of the Git project `workingDir` is in → ACK a `ChangelogView` (`webview/src/shared/changelog.ts`): the followed projects, this project's settings, its releases (newest first, the first one what came after the last release) and the entries of one release (`release`: its key; absent means the newest release that was not sent yet, else what is unreleased). With `fetch: true` a followed remote-tracking branch is fetched first with the user's own git. Without `workingDir` only the followed projects. Nothing is written. */
  GET_CHANGELOG = 'GET_CHANGELOG',
  /** Inbound webview→core: change how the project's changelog is made (`workingDir`; `following`: write an entry for each development that lands on the branch; `branch`; `language`: `Turkish` or `English`; `releasePattern`: how a release commit's subject begins, `{version}` standing for the version, or null for the usual ways; `parentAddress`: the address of the Confluence page the releases' pages go under, looked up there before it is saved, or null for none; any may be left out and then stays) → ACK the view of GET_CHANGELOG. */
  UPDATE_CHANGELOG_SETTINGS = 'UPDATE_CHANGELOG_SETTINGS',
  /** Inbound webview→core: the user's word on entries (`workingDir`, `release`, `entries: [{ commit, mark?: 'send' | 'skip' | null, text?, kind?, issues? }]`) → ACK the view of GET_CHANGELOG. An entry without a text cannot be marked `send`. Nothing is sent to Confluence. */
  UPDATE_CHANGELOG_ENTRIES = 'UPDATE_CHANGELOG_ENTRIES',
  /** Inbound webview→core: have the model write the entries of these developments that have none (`workingDir`, `release`, `commits`), one after another, each followed by CHANGELOG_CHANGED → ACK the view of GET_CHANGELOG at once. */
  WRITE_CHANGELOG_ENTRIES = 'WRITE_CHANGELOG_ENTRIES',
  /** Inbound webview→core: have the model correct one entry the way the user says (`workingDir`, `release`, `commit`, `instruction`) → ACK the view of GET_CHANGELOG, the entry with its new text and undecided again. */
  REVISE_CHANGELOG_ENTRY = 'REVISE_CHANGELOG_ENTRY',
  /** Inbound webview→core: write the approved entries of a release as a page in Confluence, by the user's click (`workingDir`, `release`, `title`) → ACK the view of GET_CHANGELOG, whose release carries `sent`. The first time a new page under the chosen one, after that the same page again. An ERROR, and nothing sent, while an entry is undecided, none is marked `send`, or no page or server is set. */
  SEND_CHANGELOG = 'SEND_CHANGELOG',
  /** Outbound core→webview (every window): a changelog changed: an entry is being written, was written or could not be, or the user changed one in another window (`{ id }`: the project's `id` in GET_CHANGELOG). The page asks again. */
  CHANGELOG_CHANGED = 'CHANGELOG_CHANGED',
  /** Inbound webview→core: explain a pull request (`projectKey`, `slug`, `id`) to somebody who has to understand it, part by part: the overview, each flow step by step, the concepts, the decisions and a quiz → ACK at once `{ status, explanation: <as BITBUCKET_EXPLANATION_CHANGED> }`; the parts follow as BITBUCKET_EXPLANATION_CHANGED. The built-in agent reads the branch in a checkout of the app's own copy of the repository (`~/.ai-bridge/review-repos/`), also of a merged pull request whose branch is gone; when it cannot, the model writes from the diff alone and the record says why (`fallback`). `language`: the language to write in, by its English name; `focus`: what the user wants to understand above all, in their words; `parts`: only these parts again (`flows`, `concepts`, `decisions`, `quiz`), added to the saved explanation of the same commit. Nothing is posted to Bitbucket. An ERROR while that pull request is being explained. */
  EXPLAIN_BITBUCKET_PULL_REQUEST = 'EXPLAIN_BITBUCKET_PULL_REQUEST',
  /** Inbound webview→core: stop the explanation of a pull request (`projectKey`, `slug`, `id`) that is being written; the parts that are there are kept → ACK `{ status, stopped }`. */
  STOP_BITBUCKET_EXPLANATION = 'STOP_BITBUCKET_EXPLANATION',
  /** Inbound webview→core: the explanation of one pull request (`projectKey`, `slug`, `id`) → ACK `{ explanation: <as BITBUCKET_EXPLANATION_CHANGED> }`. */
  GET_BITBUCKET_EXPLANATION = 'GET_BITBUCKET_EXPLANATION',
  /** Inbound webview→core: every saved explanation without its parts, the newest first → ACK `{ explanations: [{ key, title, author, commit, explainedAt, headline }] }`. */
  GET_BITBUCKET_EXPLANATIONS = 'GET_BITBUCKET_EXPLANATIONS',
  /** Inbound webview→core: remove the saved explanation of a pull request (`projectKey`, `slug`, `id`) from this computer → ACK `{ status, explanation }`. */
  DELETE_BITBUCKET_EXPLANATION = 'DELETE_BITBUCKET_EXPLANATION',
  /** Inbound webview→core: ask the model about an explained pull request (`projectKey`, `slug`, `id`, `language?`). With `question` (and `place`: what the reader has open, in words) → ACK `{ status, answer }`, and the two are kept with the explanation (`questions`). With `exercise: { question, expected, answer }`, the reader's own answer to an open question of the quiz → ACK `{ status, verdict: 'right' | 'partly' | 'wrong', feedback }`, kept nowhere. The model reads the explanation and the diff. */
  ASK_BITBUCKET_EXPLANATION = 'ASK_BITBUCKET_EXPLANATION',
  /** Inbound webview→core: save an explanation, of a pull request or of a change without one, as one HTML page where the system's save dialog says (`fileName`, `html`: the whole page, already in the user's language, with no script and nothing loaded from elsewhere). Waits on the user, so the request uses the dialog timeout → ACK `{ status: 'saved', path }`, `{ status: 'cancelled' }` or `{ status: 'error', error }`. Refused from a paired device (it opens a dialog on the computer). */
  EXPORT_EXPLANATION = 'EXPORT_EXPLANATION',
  /** Outbound core→webview (every window): where the explanation of one pull request stands: `{ key, state: 'none' | 'explaining' | 'done' | 'failed', explanation, since?, step?, stepSince?, wanted?, source?, flows?, diffStats?, error? }`. `explanation` is the record: `{ key, title, author, from, to, commit, explainedAt?, durationMs?, language?, focus?, source: 'agent' | 'model', fallback?, parts: { overview?, flows?, concepts?, decisions?, quiz? }, missing?: { <part>: why }, leftOut?, questions? }`, see `BitbucketExplanation`; the one saved before stays until the new one has its overview, and from then on it grows part by part. Every piece of code in it was read by the app from the branch or the diff; `leftOut` counts the places the model named that are not there. While `explaining`: `step` is what it waits for (`pullRequest`, `fetch`, `checkout`, or the part being written), `wanted` the parts this run writes, `flows: { done, total }` how many flows are written. `error`: why the last run left nothing to read. */
  BITBUCKET_EXPLANATION_CHANGED = 'BITBUCKET_EXPLANATION_CHANGED',
  /** Inbound webview→core: move one profile's key from the provider file into Windows Credential Manager, after writing and reading it back. */
  MOVE_NATIVE_CREDENTIAL = 'MOVE_NATIVE_CREDENTIAL',
  /** Live progress of a background dynamic workflow; payload is a WorkflowTask. */
  WORKFLOW_PROGRESS = 'WORKFLOW_PROGRESS',

  // -- Session push --
  /** Full session history payload in response to LOAD_SESSION. */
  SESSION_LOADED = 'SESSION_LOADED',
  /** The session list changed and clients should refresh. */
  SESSIONS_UPDATED = 'SESSIONS_UPDATED',
  /** A user message was broadcast to all connections viewing the session. */
  USER_MESSAGE_BROADCAST = 'USER_MESSAGE_BROADCAST',
  /** A session's scheduled-message reservations changed (created/cancelled/fired/failed); carries the session's current reservation list so clients refresh. outbound backend→webview */
  SCHEDULED_MESSAGE_UPDATED = 'SCHEDULED_MESSAGE_UPDATED',
  /** Live progress of an AUTO_RESUME reservation's pre-send quota poll; carries { sessionId, scheduleId, phase, attempt, nextCheckInMs?, error? } (phase = AutoResumeStatusPhase) so the webview can show "waiting for quota reset" / "gave up" status. outbound backend→webview */
  AUTO_RESUME_STATUS = 'AUTO_RESUME_STATUS',

  // -- Error / diagnosis push --
  /** A backend service-level error occurred. */
  SERVICE_ERROR = 'SERVICE_ERROR',
  /** Failed to spawn the CLI process. */
  SPAWN_ERROR = 'SPAWN_ERROR',
  /** The CLI process exited with an error. */
  CLI_EXIT_ERROR = 'CLI_EXIT_ERROR',
  /** WSL host/path mismatch detected (Windows + WSL). */
  WSL_HOST_MISMATCH = 'WSL_HOST_MISMATCH',
  /** Structured diagnosis of an authentication failure. */
  AUTH_ERROR_DIAGNOSIS = 'AUTH_ERROR_DIAGNOSIS',

  // -- Native drop / project / workspace push --
  /** Resolved entries from a native file/folder drop. */
  NATIVE_DROP_ENTRIES = 'NATIVE_DROP_ENTRIES',
  /** The project list payload in response to GET_PROJECTS. */
  PROJECTS_LIST = 'PROJECTS_LIST',
  /**
   * outbound backend→webview, to one window: it was maximized or restored, by a
   * snap, the keyboard or the app's own button. Payload `{ maximized }`, so the
   * maximize icon follows the real window state.
   */
  WINDOW_STATE_CHANGED = 'WINDOW_STATE_CHANGED',
  /**
   * The workspace list changed: `{ workspaces, sessions }`, the same shape as
   * the GET_WORKSPACES ACK. outbound backend→webview, to every window.
   */
  WORKSPACES_UPDATED = 'WORKSPACES_UPDATED',

  // -- Access from another device --
  /**
   * inbound webview→backend. The state of access from another device: `{ enabled, address, port,
   * hostName, listening, addresses, devices, pairingExpiresAt, notice }`. Never a code or a key. A device
   * is `{ id, name, createdAt, lastUsedAt, contentHidden }`.
   * Refused from a paired device, like the three below.
   */
  GET_REMOTE_ACCESS = 'GET_REMOTE_ACCESS',
  /**
   * inbound webview→backend. Change it `{ enabled?, address?, port?, hostName? }`: the listener
   * stops and, when enabled, starts on the new address. ACK is the state; ERROR says why it did not.
   */
  UPDATE_REMOTE_ACCESS = 'UPDATE_REMOTE_ACCESS',
  /**
   * inbound webview→backend. A new one-time code in place of any other, `{ contentHidden? }`: whether the
   * device that uses it sees names and states and not what is in the files. ACK `{ code, expiresAt }`.
   */
  CREATE_REMOTE_PAIRING_CODE = 'CREATE_REMOTE_PAIRING_CODE',
  /** inbound webview→backend. Forget a paired device `{ id }` and cut it off; ACK is the state. */
  DELETE_REMOTE_DEVICE = 'DELETE_REMOTE_DEVICE',
  /** outbound backend→webview, to every window. It changed: ask GET_REMOTE_ACCESS again. No payload. */
  REMOTE_ACCESS_CHANGED = 'REMOTE_ACCESS_CHANGED',
  /**
   * outbound backend→webview, to a page on a paired device, first on its socket: contents are hidden from
   * this device (`ai-bridge-core/src/remote_content.rs`), so the page says so. No payload.
   */
  REMOTE_CONTENT_HIDDEN = 'REMOTE_CONTENT_HIDDEN',

  // -- The office (docs/desktop/OFFICE.md) --
  /**
   * inbound webview→backend. The office as this app sees it: `{ enabled, url, customUrl, builtInUrl,
   * informed, notice, me: { id, name, state }, status: { phase, error, at }, people, leaderboard,
   * shop, look, arrangement, roomItems, serverNow, clockOffset, every, today: { date, input, output },
   * chat }`. `people`, `leaderboard`, `shop`, `look`, `arrangement` and `roomItems` are the office
   * server's own, already masked by it (each null until a server that has it answers; `roomItems` is
   * every thing placed in the office's lounge, `{ id, item, owner, place: { x, z, turn } }`, and the
   * user's own put away with `place` null); `phase` is `off`, `noServer`, `connecting`, `connected`,
   * `unreachable` or `banned` (the office's admin closed the office to this user; nothing of the room
   * is sent then); `chat` is `unknown` until the server is asked, then `available` or `unsupported` (a
   * server older than chat); `chatUnread` is how many lines someone else said while no Office page
   * was in view (0 once one is); `chatMentions` is how many of the lines kept tagged the user with `@`
   * and were not read (see `WATCH_OFFICE_CHAT`).
   */
  GET_OFFICE = 'GET_OFFICE',
  /**
   * inbound webview→backend. Change the office `{ enabled?, url?, informed? }`: `url` `""` or null
   * goes back to the built-in address, `informed: true` records that the user saw the notice. ACK is
   * the view of GET_OFFICE; ERROR says why it did not change.
   */
  UPDATE_OFFICE = 'UPDATE_OFFICE',
  /** outbound backend→webview, to every window. The office's view changed; the payload is GET_OFFICE's. */
  OFFICE_CHANGED = 'OFFICE_CHANGED',
  /**
   * outbound backend→webview, to every window. The office's server gave other settings of the
   * organization (the gateway a new profile starts on, the Jira, Bitbucket and Confluence addresses,
   * the agents), or has none any more: what a page shows of them is asked for again. The payload is
   * empty.
   */
  ORGANIZATION_CHANGED = 'ORGANIZATION_CHANGED',
  /**
   * inbound webview→backend. Buy `{ item, slot?, place? }` from the office's shop with this user's
   * tokens; the server puts it on their desk. Without `slot` it goes in its own slot and an item owned
   * already is refused (`owned`). With `slot` (the item's own, or for a desk's thing one of its copy
   * slots `<slot>.2` to `<slot>.9`) a desk's thing owned already is bought once more, as a copy (nine
   * in all at most, then `tooManyCopies`), and goes in that slot; `place` (`{ x, z, turn }` on the
   * desk, only with a slot) is where it stands (`tooManyPlaces` past 64 arranged slots). The shop's
   * `copies` counts the copies per item. ACK is the view of GET_OFFICE, with `refused` (the server's
   * code: `notEnough`, `owned`, `tooManyCopies`, `tooManyPlaces`, `wrongSlot`, `unknownSlot`,
   * `unknownItem`, `unknownInstall`, …) and `reason` when the server said no; ERROR when a field is not
   * of its shape, the office is not connected or the server cannot be reached.
   */
  BUY_OFFICE_ITEM = 'BUY_OFFICE_ITEM',
  /**
   * inbound webview→backend. Put an owned item `{ slot, item, place? }` on this user's desk, in its
   * own slot or a copy slot (in no more slots than the user owns of it, else `notOwned`), or with
   * `item` null take the slot's item off (a copy slot's place goes with it). `place` (`{ x, z, turn }`,
   * only with an item) is where it stands. An item that comes in colors (`colors` in the shop) is put
   * on in one as `<item>.<color>`, here and in BUY_OFFICE_ITEM: the same slot again in another color
   * changes its color, for nothing. ACK and ERROR as BUY_OFFICE_ITEM.
   */
  EQUIP_OFFICE_ITEM = 'EQUIP_OFFICE_ITEM',
  /**
   * inbound webview→backend. Keep `{ look }` as this user's look in the office, the choices their
   * figure is drawn with (`{ body: 'woman', hair: 'bun', shirt: '#4c7be8', … }`); an empty object or
   * null goes back to the look everyone gets who chose none. The server shows it to everyone. ACK and
   * ERROR as BUY_OFFICE_ITEM.
   */
  UPDATE_OFFICE_LOOK = 'UPDATE_OFFICE_LOOK',
  /**
   * inbound webview→backend. Keep `{ arrangement }` as where this user put the things on their desk:
   * per slot `{ x, z, turn }` in the seat's own frame (`{ mouse: { x: -0.3, z: 0.16, turn: 0 } }`); a
   * slot not named stands in its standard place, and an empty object or null puts everything back. The
   * server shows it to everyone. ACK and ERROR as BUY_OFFICE_ITEM; the view's `arrangement` is null
   * until a server that keeps arrangements answers.
   */
  ARRANGE_OFFICE_DESK = 'ARRANGE_OFFICE_DESK',
  /**
   * inbound webview→backend. Buy `{ item, place }` for the office's lounge with this user's tokens,
   * standing at `place` `{ x, z, turn }` (x from the lounge's left edge, z from the back wall). Everyone
   * sees it; only its buyer may put it away. ACK and ERROR as BUY_OFFICE_ITEM, the ACK with `bought` (the
   * new thing's id) and the view's `roomItems` and `shop` as the server answered; `refused` adds
   * `wrongArea`, `roomFull` and `tooMany`.
   */
  BUY_OFFICE_ROOM_ITEM = 'BUY_OFFICE_ROOM_ITEM',
  /**
   * inbound webview→backend. Stand the thing `{ id, place }` of the office at `place` `{ x, z, turn,
   * floor? }`, or with `place` null put this user's own away (still theirs, drawn nowhere). ACK and
   * ERROR as BUY_OFFICE_ITEM; `refused` is `notYours` for putting away someone else's thing, or moving
   * it while the office's admin leaves that to its buyer, `carried` while someone else has it in their
   * hands, `tooFast` and `unknownThing` for an id no thing has.
   */
  PLACE_OFFICE_ROOM_ITEM = 'PLACE_OFFICE_ROOM_ITEM',
  /**
   * inbound webview→backend. Send this user's figure to something in the room `{ kind, target }`:
   * `watch` at `window.<n>`, `drink` at `cooler`, `water` at `plant.back`, `plant.front` or
   * `item.<id>` (a plant someone bought for the office). The figure walks there, does it and walks
   * back, on every computer at the same moment. ACK `{ interaction: { id, user, kind, target, at } }` as
   * the server keeps it (also pushed to every window as OFFICE_CHAT), or `{ refused, reason }` when the
   * server said no (`tooFast`, `unknownInstall`, `noInteractions` for a server older than them);
   * ERROR when kind or target is malformed, the office is not connected or the server cannot be
   * reached.
   */
  INTERACT_IN_OFFICE = 'INTERACT_IN_OFFICE',
  /**
   * inbound webview→backend. Send `{ to, item }` to someone in the office: `to` is the person id the
   * room uses, `item` a gift of the shop (`gift.tea`, `gift.simit`, …), paid with this user's tokens.
   * The office's robot brings it to their desk, they drink or eat it over a few minutes and the robot
   * takes the empties away, on every computer at the same moment. Half the price, rounded down, goes
   * to the one it is for at once (`tokens` on the gift, absent when none; their wallet's `received`).
   * ACK is the view of GET_OFFICE with `gift` (`{ id, item, from, to, start, lasts, tokens? }` as the
   * server keeps it) and the view's `gifts` and `shop` as the server answered, or with `refused` and
   * `reason` when the server said no (`notEnough`, `notHere`, `selfGift`, `alreadySent`, `deskFull`,
   * `tooFast`, `giftLimit`, `giftsOff`, `unknownPerson`, `muted`, `noGifts` for a server older than
   * gifts, …); ERROR when `to` or `item` is malformed, the office is not connected or the server cannot
   * be reached.
   */
  SEND_OFFICE_GIFT = 'SEND_OFFICE_GIFT',
  /**
   * inbound webview→backend. Buy one coin of the office with this user's tokens; no payload. One coin
   * plays one song of the music box or one game at the foosball table. ACK is the view of GET_OFFICE with the view's `shop` and `music`
   * (`{ coinPrice, coins, songs: [{ id, title, artist, video, seconds }], plays: [{ id, song, by, start,
   * seconds }] }`, null from a server without a music box or while its admin turned it off) as the
   * server answered, or with `refused` and `reason` when the server said no (`notEnough`, `musicOff`,
   * `muted`, `noMusic` for a server older than the music box, …); ERROR when the office is not
   * connected or the server cannot be reached.
   */
  BUY_OFFICE_COIN = 'BUY_OFFICE_COIN',
  /**
   * inbound webview→backend. Put `{ song }`, the id of a song of the music box, on for everyone in the
   * office, for one of this user's coins. It starts at `start` on the server's clock, after the songs
   * already waiting; each app plays the song's YouTube video (`video`) itself, so the server needs no
   * internet. ACK and ERROR as BUY_OFFICE_COIN; `refused` is also `noCoin`, `songWaiting`, `musicFull`,
   * `tooManySongs` or `unknownSong`. ERROR too when `song` is malformed.
   */
  PLAY_OFFICE_SONG = 'PLAY_OFFICE_SONG',
  /**
   * inbound webview→backend. Play on the foosball table with the id `table` (a thing of `roomItems`)
   * for one of this user's coins: `{ table }` starts a game against the computer at once, `{ table, to }`
   * invites the person `to`, and takes the coin only when they say yes within a minute. ACK is the view
   * of GET_OFFICE with `match` (`{ id, table, by, to?, stage: 'invited' | 'playing' | 'over', since,
   * score: [by, to], end?, winner? }`) and the view's `foosball` (`{ coinPrice, coins, keeper?, share?,
   * matches, wins }`, null from a server without it or while its admin closed the table) as the server
   * answered, or with `refused` and `reason` when the server said no (`noCoin`, `noTable`, `tableBusy`,
   * `playing`, `theyPlay`, `notHere`, `selfMatch`, `unknownPerson`, `tooFast`, `foosballOff`, `muted`,
   * `noFoosball` for a server older than foosball, …); ERROR when a field is malformed, the office is
   * not connected or the server cannot be reached.
   */
  START_OFFICE_FOOSBALL = 'START_OFFICE_FOOSBALL',
  /**
   * inbound webview→backend. Say yes to the invitation `{ match }` of someone to a foosball match; the
   * coin of the one who invited is played. ACK and ERROR as START_OFFICE_FOOSBALL; `refused` is
   * `unknownMatch` when it was taken back or waited too long.
   */
  ACCEPT_OFFICE_FOOSBALL = 'ACCEPT_OFFICE_FOOSBALL',
  /**
   * inbound webview→backend. Leave the foosball match `{ match }` (the other player wins it), say no to
   * an invitation or take one back. ACK and ERROR as START_OFFICE_FOOSBALL.
   */
  LEAVE_OFFICE_FOOSBALL = 'LEAVE_OFFICE_FOOSBALL',
  /**
   * inbound webview→backend. One exchange of a foosball match, sent some thirty times a second while it
   * runs: `{ match, after?, frame?, score?, over? }`. `frame` is this page's newest numbers (the table
   * from the one who started the match, the rods from the other player; none from someone watching),
   * `after` the number of the newest frame it has of the other side, and `score` and `over` only the
   * starter's. ACK is the server's answer, never the view: `{ match, seq, frame? }`, or `{ refused,
   * reason }`; ERROR when a field is malformed, the office is not connected or the server cannot be
   * reached. The server keeps the newest frame of each side in memory until the match is over.
   */
  EXCHANGE_OFFICE_FOOSBALL_FRAME = 'EXCHANGE_OFFICE_FOOSBALL_FRAME',
  /**
   * inbound webview→backend. Build a snowman with everyone while the office is dressed for the New
   * Year (the view's `snowmen` is a list then, null otherwise): `{ action: 'roll', x, z, r, onto? }` rolls a
   * new one-ball snowman of radius `r` (0.06 to 0.32) at `x`, `z` on the desks' floor (the frame of a
   * thing placed with `floor: 'office'`), or with `onto` puts the ball on that snowman, `{ action: 'move', id, x, z }` moves one, `{ action:
   * 'stack', id, onto }` puts the balls of `id` on `onto` (three balls at most), `{ action:
   * 'decorate', id, part, on }` puts `part` (`eyes`, `nose`, `scarf`, `hat`) on or takes it off.
   * Anyone may move, stack or dress anyone's; the server keeps them in memory only. ACK is the view
   * of GET_OFFICE with `snowmen` (`[{ id, x, z, balls: [{ r, x, z }], parts, by, at }]`) as the server
   * answered, or with `refused` and `reason` when the server said no (`noSnow`, `unknownSnowman`,
   * `tooTall`, `snowFull`, `tooFast`, `unknownInstall`, `banned`, `noSnowmen` for a server older than
   * snowmen); ERROR when a field has the wrong shape, the office is not connected or the server cannot
   * be reached.
   */
  BUILD_OFFICE_SNOWMAN = 'BUILD_OFFICE_SNOWMAN',
  /**
   * inbound webview→backend. Use a whiteboard that stands in the office. `{ action: 'write', board, side?,
   * text, pen? }` writes a note of at most 80 characters on the whiteboard `board` (the thing's id), on its
   * `front` or `back`, in `black`, `blue`, `red` or `green`; `{ action: 'erase', id }` wipes a note off, for who wrote it, who bought the
   * whiteboard and an admin; `{ action: 'report', id }` reports one, which the caller then sees no more
   * and nobody once two people did, until the office's admin has looked. The office server keeps the
   * notes and applies the rules. The answer is the view, its `board` as the server now has it, or with
   * `refused` and `reason` when the server said no (`muted`, `boardOff`, `noBoard`, `boardFull`,
   * `tooManyNotes`, `tooFast`, `badWords`, `unknownNote`, `notYours`; `noBoards` from a server older than
   * this).
   */
  USE_OFFICE_BOARD = 'USE_OFFICE_BOARD',
  /**
   * inbound webview→backend. One exchange of walking about the office, sent some ten times a second
   * while someone walks: `{ tab, start?, pose?, end? }`. `tab` marks the page that asks, `pose` `{ x, z,
   * heading, doing?: { kind, target }, carry? }` is where this user's figure is (x from the left wall
   * of the desks' floor and on into the lounge, z from the back wall, `carry` the id of the thing in
   * its hands), `start` true when the walk begins on this page, `end` true once the figure is back at
   * its desk; with neither `pose` nor `end` the page only asks who walks. ACK is the server's answer,
   * never the view: `{ now, roamers: [{ id, x, z, heading, doing?: { kind, target, since }, carry?, at
   * }], carry, taken? }` (`taken` true when another page of this user walks now), or `{ refused, reason
   * }` (`noRoaming` for a server older than it, `unknownInstall`, `banned`); ERROR when a field is
   * malformed, the office is not connected or the server cannot be reached. The server keeps it in
   * memory only, for as long as someone walks.
   */
  ROAM_IN_OFFICE = 'ROAM_IN_OFFICE',
  /**
   * inbound webview→backend. Turn a lamp, the light reindeer or the fireplace `{ id, on }` of the
   * office on or off for everyone; anyone in the room may. ACK and ERROR as BUY_OFFICE_ITEM, the view's
   * `roomItems` (`off: true` on one that is off) as the server answered; `refused` is `noSwitch`,
   * `unknownThing`, `tooFast`, `unknownInstall`, `banned` or `noRoaming` for a server older than it.
   */
  SWITCH_OFFICE_ROOM_ITEM = 'SWITCH_OFFICE_ROOM_ITEM',
  /**
   * inbound webview→backend. Say `{ text }` in the office's chat: one line of 1 to 280 characters,
   * shown to everyone in the room as a bubble over this user's figure and kept by the server in
   * memory for half an hour at most. ACK `{ message: { id, user, text, at } }` as the server keeps it
   * (also pushed to every window as OFFICE_CHAT), or `{ refused, reason }` when the server said no
   * (`tooFast`, `unknownInstall`, `noChat` for a server without chat, …); ERROR when the text is not
   * a line, the office is not connected or the server cannot be reached.
   */
  SEND_OFFICE_CHAT = 'SEND_OFFICE_CHAT',
  /**
   * fire-and-forget webview→backend. `{ watching: true, focused, historyOpen }` while the Office page is open and in view,
   * sent when it opens and again every ~20 seconds; a window's lease lapses 45 seconds after its last
   * renewal, or at once with `{ watching: false }`. The core waits on the office server's chat while
   * the office is on, lease or not; while no lease is alive a line someone else says counts in the
   * view's `chatUnread`, and a lease that starts or is renewed marks every line read. A line that names
   * the user with `@` counts in `chatMentions`, and on the app's icon, until a lease with both `focused`
   * (the window has the focus) and `historyOpen` (its recent lines are open) or until the user says
   * something; it is an OS notification while no lease is `focused`. Both are true when left out.
   */
  WATCH_OFFICE_CHAT = 'WATCH_OFFICE_CHAT',
  /**
   * inbound webview→backend. The office chat's history as the core heard it from the server the
   * office is on now: ACK `{ messages: [{ id, user, text, at }] }`, oldest first, the newest 300 lines
   * of the last half hour at most, each exactly as the office server sent it; empty while the office
   * is off. Kept in memory only, and forgotten when the office is turned off or moves to another server.
   */
  GET_OFFICE_CHAT = 'GET_OFFICE_CHAT',
  /**
   * outbound backend→webview, to every window. Lines said in the office's chat and what figures did
   * in the room, oldest first, each exactly as the office server sent it: `{ messages: [{ id, user,
   * text, at }], recent? }`, an interaction being `{ id, user, kind, target, at }` without `text`. The
   * same entry may come twice (once when it is accepted, once from the wait); `id` tells them apart.
   * `recent: true` marks the lines the server still kept from before the core started listening to
   * it: history for the chat list, not news for bubbles.
   */
  OFFICE_CHAT = 'OFFICE_CHAT',

  // -- Mail (the Outlook inbox summed up) --
  /**
   * inbound webview→backend. The user's mail as the app read it from classic Outlook: ACK
   * `{ supported, enabled, everyMinutes, notice, status: { phase, error, checkedAt }, waiting, mails,
   * model }`. `phase` is `off`, `waiting` (not checked yet), `checking`, `ok`, `noOutlook` (it is not
   * running), `noModel` or `failed`; `waiting` is how many mails wait for the user's answer; `mails` is
   * newest first, each `{ id, received, from, subject, summary?, needsReply, ask?, due?, private,
   * answered, done, gone, draft?, replyTo?, replied?, address?, noDraftRule? }`, empty while mail is off; `draft` is the reply
   * that waits for the user, `replyTo` who gets it when that is not the sender, `drafting` the id of
   * the mail a reply is being written to; `noDraftFor` the senders no reply is drafted for and
   * `noDraftRule` the one of them a waiting mail falls under; `model` `{ name, host }` is where the text of a
   * mail goes, null when no provider profile can be used. The text of a mail is never in it.
   */
  GET_MAIL = 'GET_MAIL',
  /**
   * inbound webview→backend. Turn mail on or off, or say how often it is read: `{ enabled?,
   * everyMinutes?, noDraftAdd?, noDraftRemove? }` (5 to 240 minutes; the last two put a sender on
   * the list no reply is drafted for, or take one off: a name, an address or `@` and a domain).
   * Off deletes the summaries and keeps that list. ACK is the view of GET_MAIL; ERROR says
   * why it did not change.
   */
  UPDATE_MAIL = 'UPDATE_MAIL',
  /** inbound webview→backend. Read the inbox now. ACK is the view of GET_MAIL; what is found follows as MAIL_CHANGED. */
  CHECK_MAIL = 'CHECK_MAIL',
  /** inbound webview→backend. The user says a mail needs no answer any more, or takes that back: `{ id, done }`. ACK is the view of GET_MAIL. */
  SET_MAIL_DONE = 'SET_MAIL_DONE',
  /** inbound webview→backend. The user changed the reply drafted for a mail: `{ id, draft }`. Nothing is sent. ACK is the view of GET_MAIL. */
  SET_MAIL_DRAFT = 'SET_MAIL_DRAFT',
  /**
   * inbound webview→backend. The user pressed Send and said yes: `text` goes out through Outlook as
   * their reply to the sender of the mail `{ id, text }`. ACK `{ sent }`, false while Outlook is not
   * running; ERROR says why it did not go. Refused from a paired device.
   */
  SEND_MAIL_REPLY = 'SEND_MAIL_REPLY',
  /** inbound webview→backend. Show a mail of the list in Outlook's own window: `{ id }`. ACK `{ opened }`, false while Outlook is not running. Refused from a paired device. */
  OPEN_MAIL = 'OPEN_MAIL',
  /** outbound backend→webview, to every window. The mail changed; the payload is GET_MAIL's. */
  MAIL_CHANGED = 'MAIL_CHANGED',

  // -- Starting with the computer --
  /**
   * inbound webview→backend. Whether the app starts when the user signs in to the computer: ACK
   * `{ available, enabled }`; `available` is false where this build cannot. Refused from a paired
   * device, like the one below.
   */
  GET_START_WITH_SYSTEM = 'GET_START_WITH_SYSTEM',
  /** inbound webview→backend. Turn that on or off (`enabled`); ACK is the new state, ERROR why not. */
  SET_START_WITH_SYSTEM = 'SET_START_WITH_SYSTEM',

  // -- The aib command (the built-in agent from a console) --
  /**
   * inbound webview→backend. Where the `aib` command stands: ACK `{ available, installed, location,
   * folderMissingFromPath }`. `available` is false in a build without it; `location` is the folder
   * that goes on PATH (Windows) or the link `~/.local/bin/aib` (elsewhere). Refused from a paired
   * device, like the two below.
   */
  GET_AIB_COMMAND = 'GET_AIB_COMMAND',

  /** inbound webview→host. Get the bundled browser extension folder and available browsers on this computer. */
  GET_BROWSER_BRIDGE_SETUP = 'GET_BROWSER_BRIDGE_SETUP',
  /** inbound webview→host. Prepare the native bridge and open Chrome or Edge's extension manager. */
  OPEN_BROWSER_BRIDGE_SETUP = 'OPEN_BROWSER_BRIDGE_SETUP',
  /**
   * inbound webview→backend. Put `aib` where a terminal opened from now on finds it: the install
   * folder's `bin` on the user's own PATH (Windows), the link `~/.local/bin/aib` (elsewhere). ACK is the
   * new state; ERROR says why it did not.
   */
  INSTALL_AIB_COMMAND = 'INSTALL_AIB_COMMAND',
  /** inbound webview→backend. Undo INSTALL_AIB_COMMAND and nothing else; ACK is the new state, ERROR why not. */
  UNINSTALL_AIB_COMMAND = 'UNINSTALL_AIB_COMMAND',

  // -- Settings change push --
  /** GUI settings changed on disk/externally; clients should refresh. */
  SETTINGS_CHANGED = 'SETTINGS_CHANGED',
  /** Claude Code settings changed on disk/externally; clients should refresh. */
  CLAUDE_SETTINGS_CHANGED = 'CLAUDE_SETTINGS_CHANGED',
  /**
   * outbound backend→webview. The read state of the global settings file
   * (`~/.ai-bridge/settings.js`), sent in answer to GET_SETTINGS so a tab learns
   * about a corrupt file at load instead of when its first save fails. Payload:
   * `{ unreadable: true, filePath, reason }` when the file exists but cannot be
   * read or parsed — the backend runs on defaults and will never overwrite it —
   * and `{ unreadable: false }` once it reads again.
   */
  SETTINGS_FILE_STATUS = 'SETTINGS_FILE_STATUS',

  // ───────────────────────────────────────────────────────────────────────
  // Logging channel (webview LogForwarder → host log files)
  //
  // Batched client-side log entries, sent fire-and-forget through the Bridge with
  // the entries under `payload`.
  // ───────────────────────────────────────────────────────────────────────
  /** A batch of forwarded client (webview) log entries. */
  LOG_BATCH = 'LOG_BATCH',
}
