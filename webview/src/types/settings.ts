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
  // A new built-in chat reaches MCP tools through a small search and run surface. Global only.
  MCP_CODE_MODE = 'mcpCodeMode',
  // Experimental local computer-use MCP server.
  COMPUTER_USE = 'computerUse',
  // The built-in agent uses computer use without an approval for each action. Global only.
  COMPUTER_USE_FULL_CONTROL = 'computerUseFullControl',
  // Windows: false runs the built-in agent's commands outside the AppContainer, with the user's
  // own access. Global only.
  COMMAND_SANDBOX = 'commandSandbox',
  // The built-in agent names a new chat with one short provider request. Global only.
  GENERATE_CHAT_TITLES = 'generateChatTitles',
  // The built-in agent may ask to start a message that has nothing to do with its chat in a new
  // chat. Global only.
  OFFER_NEW_CHAT = 'offerNewChat',
  // Experimental web page and shader tools MCP server.
  WEB_TOOLS = 'webTools',
  // Models that do not read images; their images are sent as a text description.
  TEXT_ONLY_MODELS = 'textOnlyModels',
  // Models whose gateway reads images only on /v1/chat/completions; their image requests go there.
  CHAT_COMPLETIONS_IMAGE_MODELS = 'chatCompletionsImageModels',

  // Appearance. THEME=SYSTEM ("System (OS)") follows prefers-color-scheme;
  // LIGHT/DARK keep our own palette.
  THEME = 'theme',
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
  // project is open. Nothing is downloaded until the user chooses to install.
  CHECK_FOR_UPDATES_ON_START = 'checkForUpdatesOnStart',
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

  // UI mirroring (RTL/LTR layout direction)
  UI_DIRECTION = 'uiDirection',

  // ── GUI-only keys migrated out of the native ~/.claude/settings.json ────────
  // (not part of Claude Code's official settings schema). They live in
  // ~/.ai-bridge/settings.js.

  // GUI interface display language (e.g. 'korean'); null → English. This is our
  // own i18n, unrelated to Claude's response language (a native key).
  UI_LANGUAGE = 'uiLanguage',

  // When true, Ctrl/Cmd+Enter sends and plain Enter inserts a newline.
  USE_CTRL_ENTER_TO_SEND = 'useCtrlEnterToSend',

  // Auto-resume on usage-limit reset; seeds the limit banner default.
  AUTO_RESUME_ON_LIMIT = 'autoResumeOnLimit',

  // Whether the review opens by itself when the permission prompt goes up, or
  // waits for the user to click the file name in that prompt. Only about the
  // UNPROMPTED open: the click always works, and the change is always stored for
  // it to show. False leaves the prompt on its own, which is what people who
  // read the prompt rather than the diff asked for (#349).
  AUTO_OPEN_DIFF_ON_PERMISSION = 'autoOpenDiffOnPermission',

  // Header dock arrangement: which overflow-menu items show as icons next to the
  // ⋮ button, and in what order. Global-only by product decision (the dock is
  // navigated by muscle memory, so it must not shift between projects).
  DOCK_LAYOUT = 'dockLayout',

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
 * Items that can live in the header dock. The value is what gets persisted in
 * {@link SettingKey.DOCK_LAYOUT}, so renaming one strands the user's arrangement
 * for that item (normalizeDockLayout drops ids it does not recognize and appends
 * the new one to `hidden`).
 *
 * Declaration order is the fallback order: an item missing from a saved layout —
 * a newly shipped one, most often — is appended to `hidden` in this order, so it
 * is reachable from the ⋮ menu rather than invisible forever.
 */
export enum DockItemId {
  BACKGROUND_TASKS = 'backgroundTasks',
  SCHEDULED_MESSAGES = 'scheduledMessages',
  RUNTIME_RESOURCES = 'runtimeResources',
  MCP_SERVERS = 'mcpServers',
  /** The user's own terminal panel at the foot of the chat (Ctrl+`). */
  TERMINAL = 'terminal',
  /** The project file tree and its read-only viewer. */
  FILES = 'files',
  GIT = 'git',
  /** The browser preview: a page in a window of its own, and picking an element in it. */
  PREVIEW = 'preview',
  /** Save this built-in chat as one file. */
  EXPORT_NATIVE_CHAT = 'exportNativeChat',
  /** Make a new built-in chat out of an exported file. */
  IMPORT_NATIVE_CHAT = 'importNativeChat',
  // A layout saved with a removed id ('tokenBattery', 'tunnel',
  // 'accountSwitcher', 'newTab', 'settings') simply drops it — normalizeDockLayout
  // discards ids it does not recognize. New tab left the dock because its button
  // always sits beside the session picker; Settings because the rail's user menu
  // and Ctrl+, already open it.
}

/**
 * Header dock arrangement, as a single ordered list plus which of those items
 * are currently pulled out into the dock.
 *
 * `order` is the ONE sequence of every dock item — both the row order in the ⋮
 * menu and, filtered down to `visible`, the icon order in the dock itself. There
 * is no separate "dock order": an item's position among other docked items is
 * simply its position in `order` with the hidden ones skipped. Two lists to
 * reorder would mean deciding which one a drag updates; one list removes the
 * question.
 *
 * `visible` is a boolean set of "docked or not" over the SAME ids, independent of
 * where they sit in `order`. Toggling it therefore never touches order.
 *
 * Both arrays empty means "not configured yet" — an old install, which normalizes
 * to every known item in declaration order, none of them visible (only ⋮ shows).
 * A clean install's default names the terminal and file panels, so they are in
 * the dock from the start; a layout saved before they existed keeps them hidden
 * in the ⋮ menu instead.
 */
export interface DockLayout {
  order: DockItemId[];
  visible: DockItemId[];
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
}

/**
 * UI mirroring (layout direction) enum. Uses string values rather than a boolean
 * to leave room for an 'auto' (follow the locale) value.
 */
export enum UiDirection {
  LTR = 'ltr',
  RTL = 'rtl',
}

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
export type ReasoningEffort = 'auto' | 'low' | 'medium' | 'high' | 'xhigh' | 'max';

export interface SettingsState {
  [SettingKey.REASONING_EFFORT]: ReasoningEffort;
  [SettingKey.HARNESS]: HarnessId;
  [SettingKey.HARNESS_PATHS]: Partial<Record<AcpHarnessId, string | null>>;
  [SettingKey.NATIVE_SETUP_CLOSED]: boolean;
  [SettingKey.MCP_CODE_MODE]: boolean;
  [SettingKey.COMPUTER_USE]: boolean;
  [SettingKey.COMPUTER_USE_FULL_CONTROL]: boolean;
  [SettingKey.COMMAND_SANDBOX]: boolean;
  [SettingKey.GENERATE_CHAT_TITLES]: boolean;
  [SettingKey.OFFER_NEW_CHAT]: boolean;
  [SettingKey.WEB_TOOLS]: boolean;
  [SettingKey.TEXT_ONLY_MODELS]: string[];
  [SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS]: string[];
  [SettingKey.CLI_PATH]: string | null;
  [SettingKey.NODE_PATH]: string | null;
  [SettingKey.THEME]: ThemeMode;
  [SettingKey.FONT_SIZE]: number;
  [SettingKey.UI_DENSITY]: 'compact' | 'comfortable';
  [SettingKey.ZOOM_LEVEL]: number;
  [SettingKey.LINE_HEIGHT]: number;
  [SettingKey.AUTO_SCROLL_THRESHOLD]: number;
  [SettingKey.SOFT_WRAP]: boolean;
  [SettingKey.LOW_RESOURCE_MODE]: boolean;
  [SettingKey.CHECK_FOR_UPDATES_ON_START]: boolean;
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
  [SettingKey.UI_DIRECTION]: UiDirection;
  [SettingKey.UI_LANGUAGE]: string | null;
  [SettingKey.USE_CTRL_ENTER_TO_SEND]: boolean;
  [SettingKey.AUTO_RESUME_ON_LIMIT]: boolean;
  [SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION]: boolean;
  [SettingKey.DOCK_LAYOUT]: DockLayout;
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
  [SettingKey.MCP_CODE_MODE]: false,
  [SettingKey.COMPUTER_USE]: false,
  [SettingKey.COMPUTER_USE_FULL_CONTROL]: false,
  [SettingKey.COMMAND_SANDBOX]: true,
  [SettingKey.GENERATE_CHAT_TITLES]: true,
  [SettingKey.OFFER_NEW_CHAT]: true,
  [SettingKey.WEB_TOOLS]: false,
  [SettingKey.TEXT_ONLY_MODELS]: [],
  [SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS]: ['GLM-5.3-Flash', 'GLM-5.3-Flash-Low'],
  [SettingKey.CLI_PATH]: null,
  [SettingKey.NODE_PATH]: null,
  [SettingKey.THEME]: ThemeMode.SYSTEM,
  [SettingKey.FONT_SIZE]: 13,
  [SettingKey.UI_DENSITY]: 'compact',
  [SettingKey.ZOOM_LEVEL]: ZOOM_DEFAULT,
  [SettingKey.LINE_HEIGHT]: LINE_HEIGHT_DEFAULT,
  [SettingKey.AUTO_SCROLL_THRESHOLD]: AUTO_SCROLL_THRESHOLD_DEFAULT,
  [SettingKey.SOFT_WRAP]: false,
  [SettingKey.LOW_RESOURCE_MODE]: false,
  [SettingKey.CHECK_FOR_UPDATES_ON_START]: true,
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
  [SettingKey.UI_DIRECTION]: UiDirection.LTR,
  [SettingKey.UI_LANGUAGE]: null,
  [SettingKey.USE_CTRL_ENTER_TO_SEND]: false,
  [SettingKey.AUTO_RESUME_ON_LIMIT]: true,
  [SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION]: true,
  [SettingKey.DOCK_LAYOUT]: { order: [], visible: [DockItemId.TERMINAL, DockItemId.FILES, DockItemId.GIT, DockItemId.PREVIEW] },
  [SettingKey.SYNC_MODEL_TO_DEFAULT]: true,
  [SettingKey.TASK_TEMPLATES]: [],
  [SettingKey.CONTEXT_WARNING_TOKENS]: 32000,
};
