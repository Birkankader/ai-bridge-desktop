import { AUTO_SCROLL_THRESHOLD_DEFAULT } from '@/utils/autoScroll';
import type { TaskTemplate } from '@/shared/task-template';
import { ZOOM_DEFAULT } from '@/utils/zoom';
import type { AcpHarnessId, HarnessId } from '@/shared';
import { DEFAULT_HARNESS } from '@/shared';

/**
 * Chat message line-height (unitless multiplier). Matches the CSS default in
 * streaming.css (`.streaming-message` etc.) so turning the setting off/absent
 * renders exactly as before. Kept in sync with the backend validator range.
 */
export const LINE_HEIGHT_DEFAULT = 1.6;
export const LINE_HEIGHT_MIN = 0.5;
export const LINE_HEIGHT_MAX = 10;
export const LINE_HEIGHT_STEP = 0.1;

/**
 * Setting key definitions (settings.js file based; the host keeps the file's other keys as they are).
 *
 * Keys that earlier releases wrote and the app no longer shows or writes are not members of this
 * enum, but they may still be in a user's settings.js and the host leaves them there:
 * `hostMode`, `diffSurface`, `browserDiffPresentation`, `showDiffInIde`, `attachEditorContext` and
 * `focusInputOnEditorContext` (the JetBrains plugin and the browser mode are retired).
 */
export enum SettingKey {
  // CLI
  CLI_PATH = 'cliPath',
  NODE_PATH = 'nodePath',
  REASONING_EFFORT = 'reasoningEffort',
  // Agent runtime for new chats (Claude Code CLI, or an ACP harness).
  HARNESS = 'harness',
  // Where each ACP harness runs from when it is not on PATH (executable, npm folder or source checkout).
  HARNESS_PATHS = 'harnessPaths',
  // The first-run setup of the built-in agent was finished or skipped. Global only.
  NATIVE_SETUP_CLOSED = 'nativeSetupClosed',
  // When the computer is kept from sleeping on its own: while an agent works, while the app is open, or never. Global only.
  KEEP_AWAKE = 'keepAwake',
  // While the computer is kept awake, the display stays on and the screen does not lock on its own. Global only.
  KEEP_SCREEN_AWAKE = 'keepScreenAwake',
  // The Ledger view: the redesigned interface (`html.ledger`); off keeps the classic one. Global only.
  LEDGER_VIEW = 'ledgerView',
  // A new built-in chat reaches MCP tools through a small search and run surface. Global only.
  MCP_CODE_MODE = 'mcpCodeMode',
  // A built-in chat's rarely used tools are sent only once it loads them. Global only.
  DEFER_TOOLS = 'deferTools',
  // Experimental local computer-use MCP server.
  COMPUTER_USE = 'computerUse',
  // The built-in agent uses computer use without an approval for each action. Global only.
  COMPUTER_USE_FULL_CONTROL = 'computerUseFullControl',
  COMPUTER_USE_LOW_EFFORT = 'computerUseLowEffort',
  // Windows: false runs the built-in agent's commands outside the AppContainer, with the user's
  // own access. Global only.
  COMMAND_SANDBOX = 'commandSandbox',
  // Windows: whether Bypass permissions gives the network to the sandboxed commands it runs without
  // a card. Global only.
  FULL_ACCESS_NETWORK = 'fullAccessNetwork',
  // Patterns of files the built-in agent's file tools never read, list, search, index or edit.
  // Global only.
  NATIVE_READ_DENY = 'nativeReadDeny',
  // How many child agents of one built-in chat's run work at once (1 to 8). Global only.
  NATIVE_CHILD_CONCURRENCY = 'nativeChildConcurrency',
  // The level of the Ponytail plugin's rules in a built-in chat's prompt: off, lite, full or ultra.
  // Global only; set on Ponytail's row under Plugins.
  PONYTAIL_MODE = 'ponytailMode',
  // The built-in agent names a new chat with one short provider request. Global only.
  GENERATE_CHAT_TITLES = 'generateChatTitles',
  // The built-in agent suggests the next message after a turn, with one short provider request
  // (Claude Code's own key). Global only.
  PROMPT_SUGGESTION_ENABLED = 'promptSuggestionEnabled',
  // The built-in agent summarizes a long chat left alone for about an hour, before the provider's
  // cache runs out (Claude Code's own key). Global only.
  IDLE_COMPACTION = 'idleCompaction',
  // Experimental web page and shader tools MCP server.
  WEB_TOOLS = 'webTools',
  // Models that do not read images; their images are sent as a text description.
  TEXT_ONLY_MODELS = 'textOnlyModels',
  // Models whose gateway reads images only on /v1/chat/completions; their image requests go there.
  CHAT_COMPLETIONS_IMAGE_MODELS = 'chatCompletionsImageModels',

  // Appearance. THEME=SYSTEM ("System (OS)") follows prefers-color-scheme;
  // LIGHT/DARK keep our own palette.
  THEME = 'theme',
  CUSTOM_THEME = 'customTheme',
  SCENE_THEME = 'sceneTheme',
  FONT_SIZE = 'fontSize',
  UI_DENSITY = 'uiDensity',
  // Whole-interface scale driven by CmdOrCtrl +/- and CmdOrCtrl + wheel.
  // Independent of FONT_SIZE: effective text size is fontSize × zoomLevel.
  ZOOM_LEVEL = 'zoomLevel',
  LINE_HEIGHT = 'lineHeight',
  AUTO_SCROLL_THRESHOLD = 'autoScrollThreshold',
  // Fold long lines to the width of the code block instead of scrolling them
  // sideways — diffs, tool input/output, and the other monospace blocks that
  // render with `whitespace-pre`. Off by default so the existing horizontal
  // scroll stays the default reading mode (issue #179).
  SOFT_WRAP = 'softWrap',
  LOW_RESOURCE_MODE = 'lowResourceMode',
  // Look for a newer AI Bridge once, shortly after it starts. Global only: it is decided before any
  // project is open.
  CHECK_FOR_UPDATES_ON_START = 'checkForUpdatesOnStart',
  // Install an update by itself once AI Bridge has been idle for a quarter of an hour, restart, and open the
  // windows where they were; while on, the core also asks the feed every 4 hours. Global only.
  AUTO_INSTALL_UPDATES = 'autoInstallUpdates',
  // Which releases are offered: 'stable', or 'beta' for early ones as well. Global only.
  UPDATE_CHANNEL = 'updateChannel',
  // Keys the user rebound in Settings: shortcut id to combination, only the ones that differ
  // from the default (`@/shortcuts/registry`). Global only: keys belong to the person.
  SHORTCUTS = 'shortcuts',
  // Column of dots at the transcript's start edge, one per user send; a click
  // scrolls to that send.
  MESSAGE_NAVIGATOR = 'messageNavigator',
  // '#RRGGBB' tint for the user's own bubbles; null follows the theme accent.
  USER_MESSAGE_COLOR = 'userMessageColor',
  // '#RRGGBB' for the navigator dots; null uses USER_MESSAGE_COLOR.
  MESSAGE_NAVIGATOR_COLOR = 'messageNavigatorColor',

  // Terminal
  TERMINAL_APP = 'terminalApp',
  /** Program for the in-app terminal panel (absolute path; null = platform default). */
  TERMINAL_SHELL = 'terminalShell',

  // Which program opens clicked file references (null = OS default,
  // '$custom' = use the custom editor below)
  OPEN_FILES_WITH = 'openFilesWith',

  // Custom "open files with" program: { path, arguments }
  OPEN_FILES_WITH_CUSTOM = 'openFilesWithCustom',

  // Chat history paging
  CHAT_PAGINATION = 'chatPagination',

  // List sessions from directories nested under the one being browsed, not just
  // that directory itself. Off by default: it widens what the session dropdown
  // shows, which should be the user's choice rather than a surprise.
  INCLUDE_NESTED_SESSIONS = 'includeNestedSessions',

  // ── GUI-only keys migrated out of the native ~/.claude/settings.json ────────
  // (not part of Claude Code's official settings schema). They live in
  // ~/.ai-bridge/settings.js.

  // GUI interface display language (e.g. 'korean'); null → English. This is our
  // own i18n, unrelated to Claude's response language (a native key).
  UI_LANGUAGE = 'uiLanguage',

  // The language of what the app writes by itself: mail summaries, reply drafts and the notes it learns.
  // Turkish unless chosen, whatever the interface language is. Global only.
  AUTO_TEXT_LANGUAGE = 'autoTextLanguage',

  // When true, Ctrl/Cmd+Enter sends and plain Enter inserts a newline.
  USE_CTRL_ENTER_TO_SEND = 'useCtrlEnterToSend',

  // What the send key does while a reply is running: 'queue' adds the message to the queue,
  // 'steer' sends it now (the built-in agent ends its reply at the next step) and 'interrupt'
  // stops the reply and sends it. Alt+Enter always stops and sends.
  ENTER_WHILE_RUNNING = 'enterWhileRunning',

  // Whether the review opens by itself when the permission prompt goes up, or
  // waits for the user to click the file name in that prompt. Only about the
  // UNPROMPTED open: the click always works, and the change is always stored for
  // it to show. False leaves the prompt on its own, which is what people who
  // read the prompt rather than the diff asked for (#349).
  AUTO_OPEN_DIFF_ON_PERMISSION = 'autoOpenDiffOnPermission',

  // Whether switching the model (dropdown or the rotate shortcut) also writes
  // the native `model` default (~/.claude/settings.json), matching how the CLI's
  // `/model` has always worked (one global default, no per-session override).
  // This ON/OFF switch is itself GUI-only — the CLI has no such toggle, since it
  // has no concept of a session-only model change to gate. See issue #354.
  SYNC_MODEL_TO_DEFAULT = 'syncModelToDefault',
  TASK_TEMPLATES = 'taskTemplates',
  CONTEXT_WARNING_TOKENS = 'contextWarningTokens',
}

/**
 * Page size sent when chat pagination is OFF: request the whole active chain in
 * one shot so the backend returns everything (hasMore=false → no "load older"
 * UI). Shared by every session-load path so they resolve the setting identically.
 */
export const NO_PAGINATION_LIMIT = 1_000_000;

/**
 * Theme mode enum, replacing the 'light' | 'dark' type of the old types/index.ts
 */
export enum ThemeMode {
  SYSTEM = 'system',
  LIGHT = 'light',
  DARK = 'dark',
  MODERN_TECHNICAL = 'modern-technical',
  CUSTOM = 'custom',
  /** A live scene behind the window, named by {@link SettingKey.SCENE_THEME}. */
  SCENE = 'scene',
}

/**
 * UI mirroring (layout direction) enum. Uses string values rather than a boolean
 * to leave room for an 'auto' (follow the locale) value.
 */
/** Sentinel {@link SettingKey.OPEN_FILES_WITH} value selecting the custom editor. */
export const OPEN_FILES_WITH_CUSTOM_VALUE = '$custom';

/** A user-configured custom editor: executable/app path + argument template. */
export interface OpenFileWithCustom {
  path: string;
  arguments: string;
}

/**
 * Settings state interface
 */
/** What the send key does while a reply is running (`enterWhileRunning`). */
export type EnterWhileRunning = 'queue' | 'steer' | 'interrupt';

export type ReasoningEffort = 'auto' | 'low' | 'medium' | 'high' | 'xhigh' | 'max';

/** `keepAwake`: when the computer is kept from going to sleep on its own. */
export type KeepAwake = 'whileWorking' | 'whileOpen' | 'off';

/** `autoTextLanguage`: the language of mail summaries, reply drafts and learned notes. */
export type AutoTextLanguage = 'turkish' | 'english';

export interface SettingsState {
  [SettingKey.REASONING_EFFORT]: ReasoningEffort;
  [SettingKey.HARNESS]: HarnessId;
  [SettingKey.HARNESS_PATHS]: Partial<Record<AcpHarnessId, string | null>>;
  [SettingKey.NATIVE_SETUP_CLOSED]: boolean;
  [SettingKey.KEEP_AWAKE]: KeepAwake;
  [SettingKey.KEEP_SCREEN_AWAKE]: boolean;
  [SettingKey.LEDGER_VIEW]: boolean;
  [SettingKey.MCP_CODE_MODE]: boolean;
  [SettingKey.DEFER_TOOLS]: boolean;
  [SettingKey.COMPUTER_USE]: boolean;
  [SettingKey.COMPUTER_USE_FULL_CONTROL]: boolean;
  [SettingKey.COMPUTER_USE_LOW_EFFORT]: boolean;
  [SettingKey.COMMAND_SANDBOX]: boolean;
  [SettingKey.FULL_ACCESS_NETWORK]: boolean;
  [SettingKey.NATIVE_READ_DENY]: string[];
  [SettingKey.NATIVE_CHILD_CONCURRENCY]: number;
  [SettingKey.PONYTAIL_MODE]: 'off' | 'lite' | 'full' | 'ultra';
  [SettingKey.GENERATE_CHAT_TITLES]: boolean;
  [SettingKey.PROMPT_SUGGESTION_ENABLED]: boolean;
  [SettingKey.IDLE_COMPACTION]: boolean;
  [SettingKey.WEB_TOOLS]: boolean;
  [SettingKey.TEXT_ONLY_MODELS]: string[];
  [SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS]: string[];
  [SettingKey.CLI_PATH]: string | null;
  [SettingKey.NODE_PATH]: string | null;
  [SettingKey.THEME]: ThemeMode;
  [SettingKey.CUSTOM_THEME]: { background: string; accent: string };
  [SettingKey.SCENE_THEME]: { id: string; motion: boolean };
  [SettingKey.FONT_SIZE]: number;
  [SettingKey.UI_DENSITY]: 'compact' | 'comfortable';
  [SettingKey.ZOOM_LEVEL]: number;
  [SettingKey.LINE_HEIGHT]: number;
  [SettingKey.AUTO_SCROLL_THRESHOLD]: number;
  [SettingKey.SOFT_WRAP]: boolean;
  [SettingKey.LOW_RESOURCE_MODE]: boolean;
  [SettingKey.CHECK_FOR_UPDATES_ON_START]: boolean;
  [SettingKey.AUTO_INSTALL_UPDATES]: boolean;
  [SettingKey.UPDATE_CHANNEL]: 'stable' | 'beta';
  [SettingKey.SHORTCUTS]: Record<string, string>;
  [SettingKey.MESSAGE_NAVIGATOR]: boolean;
  [SettingKey.USER_MESSAGE_COLOR]: string | null;
  [SettingKey.MESSAGE_NAVIGATOR_COLOR]: string | null;
  [SettingKey.TERMINAL_APP]: string | null;
  [SettingKey.TERMINAL_SHELL]: string | null;
  [SettingKey.OPEN_FILES_WITH]: string | null;
  [SettingKey.OPEN_FILES_WITH_CUSTOM]: OpenFileWithCustom | null;
  [SettingKey.CHAT_PAGINATION]: boolean;
  [SettingKey.INCLUDE_NESTED_SESSIONS]: boolean;
  [SettingKey.UI_LANGUAGE]: string | null;
  [SettingKey.AUTO_TEXT_LANGUAGE]: AutoTextLanguage;
  [SettingKey.USE_CTRL_ENTER_TO_SEND]: boolean;
  [SettingKey.ENTER_WHILE_RUNNING]: EnterWhileRunning;
  [SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION]: boolean;
  [SettingKey.SYNC_MODEL_TO_DEFAULT]: boolean;
  [SettingKey.TASK_TEMPLATES]: TaskTemplate[];
  [SettingKey.CONTEXT_WARNING_TOKENS]: number;
}

/**
 * Setting defaults
 */
export const DEFAULT_SETTINGS: SettingsState = {
  [SettingKey.REASONING_EFFORT]: 'auto',
  [SettingKey.HARNESS]: DEFAULT_HARNESS,
  [SettingKey.HARNESS_PATHS]: {},
  [SettingKey.NATIVE_SETUP_CLOSED]: false,
  [SettingKey.KEEP_AWAKE]: 'whileWorking',
  [SettingKey.KEEP_SCREEN_AWAKE]: false,
  [SettingKey.LEDGER_VIEW]: false,
  [SettingKey.MCP_CODE_MODE]: false,
  [SettingKey.DEFER_TOOLS]: true,
  [SettingKey.COMPUTER_USE]: true,
  [SettingKey.COMPUTER_USE_FULL_CONTROL]: true,
  [SettingKey.COMPUTER_USE_LOW_EFFORT]: true,
  [SettingKey.COMMAND_SANDBOX]: false,
  [SettingKey.FULL_ACCESS_NETWORK]: true,
  [SettingKey.NATIVE_READ_DENY]: [],
  [SettingKey.NATIVE_CHILD_CONCURRENCY]: 3,
  [SettingKey.PONYTAIL_MODE]: 'full',
  [SettingKey.GENERATE_CHAT_TITLES]: true,
  [SettingKey.PROMPT_SUGGESTION_ENABLED]: true,
  [SettingKey.IDLE_COMPACTION]: true,
  [SettingKey.WEB_TOOLS]: false,
  [SettingKey.TEXT_ONLY_MODELS]: [],
  [SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS]: [],
  [SettingKey.CLI_PATH]: null,
  [SettingKey.NODE_PATH]: null,
  [SettingKey.THEME]: ThemeMode.SYSTEM,
  [SettingKey.CUSTOM_THEME]: { background: '#202534', accent: '#a7a4ff' },
  [SettingKey.SCENE_THEME]: { id: 'neon-rain', motion: true },
  // Small, the first of the Appearance row's sizes.
  [SettingKey.FONT_SIZE]: 12,
  [SettingKey.UI_DENSITY]: 'compact',
  [SettingKey.ZOOM_LEVEL]: ZOOM_DEFAULT,
  [SettingKey.LINE_HEIGHT]: LINE_HEIGHT_DEFAULT,
  [SettingKey.AUTO_SCROLL_THRESHOLD]: AUTO_SCROLL_THRESHOLD_DEFAULT,
  [SettingKey.SOFT_WRAP]: false,
  [SettingKey.LOW_RESOURCE_MODE]: false,
  [SettingKey.CHECK_FOR_UPDATES_ON_START]: true,
  [SettingKey.AUTO_INSTALL_UPDATES]: true,
  [SettingKey.UPDATE_CHANNEL]: 'stable',
  [SettingKey.SHORTCUTS]: {},
  [SettingKey.MESSAGE_NAVIGATOR]: true,
  [SettingKey.USER_MESSAGE_COLOR]: null,
  [SettingKey.MESSAGE_NAVIGATOR_COLOR]: null,
  [SettingKey.TERMINAL_APP]: null,
  [SettingKey.TERMINAL_SHELL]: null,
  [SettingKey.OPEN_FILES_WITH]: null,
  [SettingKey.OPEN_FILES_WITH_CUSTOM]: null,
  [SettingKey.CHAT_PAGINATION]: true,
  [SettingKey.INCLUDE_NESTED_SESSIONS]: false,
  // The core's default too; an unset value means the same (`UNSET_UI_LANGUAGE`).
  [SettingKey.UI_LANGUAGE]: 'turkish',
  [SettingKey.AUTO_TEXT_LANGUAGE]: 'turkish',
  [SettingKey.USE_CTRL_ENTER_TO_SEND]: false,
  [SettingKey.ENTER_WHILE_RUNNING]: 'queue',
  [SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION]: true,
  [SettingKey.SYNC_MODEL_TO_DEFAULT]: true,
  [SettingKey.TASK_TEMPLATES]: [],
  [SettingKey.CONTEXT_WARNING_TOKENS]: 32000,
};
