// ============================================
// Chat Input Mode Types
// ============================================

export const InputModeValues = {
  PLAN: 'plan',
  BYPASS: 'bypass',
  ASK_BEFORE_EDIT: 'ask_before_edit',
  AUTO_EDIT: 'auto_edit',
  AUTO: 'auto',
} as const;

export type InputMode = typeof InputModeValues[keyof typeof InputModeValues];

const KNOWN_INPUT_MODES: readonly string[] = Object.values(InputModeValues);

/**
 * Whether `value` is a recognized InputMode. Used when a mode arrives from an
 * external source (backend `lastReportedMode` on session reload) that this
 * codebase does not fully control the vocabulary of — a value it does not
 * recognize must not be cast and applied to the composer.
 */
export function isValidInputMode(value: unknown): value is InputMode {
  return typeof value === 'string' && KNOWN_INPUT_MODES.includes(value);
}

export interface InputModeConfig {
  id: InputMode;
  icon: string;               // codicon icon name (e.g. 'tasklist', 'zap')
  label: string;              // Display label
  description: string;        // Tooltip description
  borderColor: string;        // Tailwind border color class (unfocused)
  borderColorFocused: string; // Tailwind border color class (focused)
  outline: string;            // Tailwind outline color class (focused)
  textColor: string;          // Text color class
  hoverBg: string;            // Background color on hover
  sendButtonBg: string;       // Send button background color
}

export const INPUT_MODES: Record<InputMode, InputModeConfig> = {
  plan: {
    id: 'plan',
    icon: 'tasklist',
    label: 'Plan mode',
    description: 'Explores the code and presents a plan before editing',
    borderColor: 'border-blue-500/50',
    borderColorFocused: 'border-blue-500',
    outline: 'outline-blue-500/15',
    textColor: 'text-blue-500',
    hoverBg: 'hover:bg-surface-hover',
    sendButtonBg: 'bg-blue-500',
  },
  auto: {
    id: 'auto',
    icon: 'sparkle',
    label: 'Auto mode',
    description: 'Automatically chooses the best permission mode for each task',
    borderColor: 'border-state-warning-fg/50',
    borderColorFocused: 'border-state-warning-fg',
    outline: 'outline-state-warning-fg/15',
    textColor: 'text-state-warning-fg',
    hoverBg: 'hover:bg-state-warning-bg',
    sendButtonBg: 'bg-state-warning-fg',
  },
  bypass: {
    id: 'bypass',
    icon: 'zap',
    label: 'Bypass permissions',
    description: 'Does not ask for approval before running potentially dangerous commands',
    borderColor: 'border-state-warning-fg/50',
    borderColorFocused: 'border-state-warning-fg',
    outline: 'outline-state-warning-fg/15',
    textColor: 'text-state-warning-fg',
    hoverBg: 'hover:bg-state-warning-bg',
    sendButtonBg: 'bg-state-warning-fg',
  },
  ask_before_edit: {
    id: 'ask_before_edit',
    icon: 'comment-discussion',
    label: 'Ask before edits',
    description: 'Asks for approval before making each edit',
    borderColor: 'border-orange-500/50',
    borderColorFocused: 'border-orange-500',
    outline: 'outline-orange-500/15',
    textColor: 'text-orange-500',
    hoverBg: 'hover:bg-state-pending-bg',
    sendButtonBg: 'bg-orange-500',
  },
  auto_edit: {
    id: 'auto_edit',
    icon: 'robot',
    label: 'Edit automatically',
    description: 'Makes file edits without asking for approval',
    borderColor: 'border-gray-400/50',
    borderColorFocused: 'border-gray-400',
    outline: 'outline-gray-400/15',
    textColor: 'text-gray-400',
    hoverBg: 'hover:bg-state-success-bg',
    sendButtonBg: 'bg-gray-400',
  },
};

// Mode cycle order. auto is shown only when available, and sits at the end following the official CLI cycle.
export const MODE_CYCLE: InputMode[] = [
  InputModeValues.PLAN,
  InputModeValues.AUTO,
  InputModeValues.BYPASS,
  InputModeValues.ASK_BEFORE_EDIT,
  InputModeValues.AUTO_EDIT,
];

/**
 * Returns available input modes for the cycle/menu.
 * - bypass is excluded when `bypassDisabled` (policy).
 * - auto is excluded unless `autoAvailable` — the CLI gates auto on model
 *   (`supportsAutoMode`), version, plan, provider and admin policy, surfaced to
 *   us as a single availability flag. Defaults to false so callers without that
 *   context (e.g. settings page) never show auto.
 */
export function getAvailableModes(bypassDisabled: boolean, autoAvailable = false): InputMode[] {
  return MODE_CYCLE.filter(mode => {
    if (mode === InputModeValues.BYPASS && bypassDisabled) return false;
    if (mode === InputModeValues.AUTO && !autoAvailable) return false;
    return true;
  });
}

/**
 * InputMode -> Claude CLI --permission-mode flag value mapping
 */
export const INPUT_MODE_TO_CLI_FLAG: Record<InputMode, string> = {
  [InputModeValues.PLAN]: 'plan',
  [InputModeValues.BYPASS]: 'bypassPermissions',
  [InputModeValues.ASK_BEFORE_EDIT]: 'default',
  [InputModeValues.AUTO_EDIT]: 'acceptEdits',
  [InputModeValues.AUTO]: 'auto',
} as const;

/**
 * Claude CLI --permission-mode flag -> InputMode reverse mapping
 */
export const CLI_FLAG_TO_INPUT_MODE: Record<string, InputMode> = {
  plan: InputModeValues.PLAN,
  bypassPermissions: InputModeValues.BYPASS,
  default: InputModeValues.ASK_BEFORE_EDIT,
  acceptEdits: InputModeValues.AUTO_EDIT,
  auto: InputModeValues.AUTO,
} as const;

/**
 * The mode the app shows before it knows anything else — no session mode yet and
 * no `permissions.defaultMode` read from settings. The strictest of the modes, so
 * an unknown state never displays looser permissions than the user actually has.
 */
export const FALLBACK_INPUT_MODE: InputMode = InputModeValues.ASK_BEFORE_EDIT;

/**
 * The mode a new chat starts in once settings are known to name no default: bypass, the app's
 * default. When Claude Code's own `disableBypassPermissionsMode` policy forbids it, ask instead.
 */
export const DEFAULT_INPUT_MODE: InputMode = InputModeValues.BYPASS;

export function defaultInputMode(bypassDisabled: boolean): InputMode {
  return bypassDisabled ? InputModeValues.ASK_BEFORE_EDIT : DEFAULT_INPUT_MODE;
}

/**
 * The InputMode the user's `permissions.defaultMode` names, or null when settings
 * name none — either because they have not arrived yet or because the user never
 * configured one. Both cases mean the same thing to a spawning CLI: do not pass
 * `--permission-mode`, let the CLI read its own settings.
 *
 * An unrecognized flag also yields null rather than a guess, so a stale or renamed
 * flag never silently grants a looser mode than intended.
 */
export function resolveConfiguredInputMode(defaultModeFlag: string | undefined): InputMode | null {
  if (!defaultModeFlag) return null;
  return CLI_FLAG_TO_INPUT_MODE[defaultModeFlag] ?? null;
}

/**
 * The InputMode to display for a session that has not established one of its own:
 * the configured default when settings name one, the app's default when they name none,
 * and the app's fallback for a flag it does not know.
 */
export function resolveInitialInputMode(defaultModeFlag: string | undefined, bypassDisabled = false): InputMode {
  if (!defaultModeFlag) return defaultInputMode(bypassDisabled);
  return resolveConfiguredInputMode(defaultModeFlag) ?? FALLBACK_INPUT_MODE;
}

// ============================================
// Active File Types (types received from the IDE)
// ============================================

export interface ActiveFile {
  path: string;           // Full path
  fileName: string;       // File name only
  isSelected: boolean;    // Selected as context
}
