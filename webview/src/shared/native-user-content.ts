/**
 * The user's own slash commands and skills, both from the app's data directory
 * (`~/.ai-bridge/commands/<name>.md`, `~/.ai-bridge/skills/<name>/SKILL.md`).
 *
 * Global only: nothing here is ever read from a project, so repository text can
 * never become a command or a skill the user trusts. `problem` is a code the UI
 * translates; a listed file with one is shown and never runs (commands) or is
 * never loaded (skills).
 */

export type NativeUserFileProblem =
  | 'name'
  | 'symlink'
  | 'unreadable'
  | 'not_utf8'
  | 'too_large'
  | 'empty'
  | 'frontmatter'
  | 'not_a_folder'
  | 'invocation'
  | 'budget';

/** One command file. Its body is the message text; `$ARGUMENTS` stands for what follows the name. */
export interface NativeCommand {
  name: string;
  description: string;
  body: string;
  problem: NativeUserFileProblem | null;
  /** A skill's `argument-hint`, shown muted after `/name`; null or absent when it has none. */
  argumentHint?: string | null;
}

export interface NativeCommandList {
  /** The folder itself, so Settings can offer "open folder" without a second request. */
  folder: string;
  commands: NativeCommand[];
  /** The `/` commands of every enabled skill, the user's and the app's, for every harness. */
  skills?: NativeCommand[];
}

/** One installed skill. A skill refines a task; it can never grant an approval or add authority. */
export interface NativeSkill {
  name: string;
  description: string;
  enabled: boolean;
  problem: NativeUserFileProblem | null;
  /** The app ships it, and no folder of the user's replaces it. */
  bundled?: boolean;
  /** False for `disable-model-invocation: true`: the agent is not offered it; only `/name` starts it. */
  modelInvocable?: boolean;
  /** False for `user-invocable: false`: no `/` command; only the agent uses it. */
  userInvocable?: boolean;
  argumentHint?: string | null;
  /** The skill's `allowed-tools`, as written. Shown only: it never approves anything. */
  allowedTools?: string[];
  /** How many `references/` and `scripts/` files the agent can read. */
  files?: number;
}

export interface NativeSkillList {
  folder: string;
  skills: NativeSkill[];
  /** Set when the stored on/off choice could not be read: nothing is enabled then. */
  notice: string | null;
}

/** One file under `~/.ai-bridge/agents`, a plugin's agent or one the app ships, as Settings lists it. */
export interface NativeAgent {
  name: string;
  description: string;
  enabled: boolean;
  problem: NativeUserFileProblem | null;
  readOnly: boolean;
  /** The allow-list the file names; null keeps every tool a task already has. */
  tools: string[] | null;
  /** The app ships it, and no file or plugin of the user's has that name. */
  bundled?: boolean;
}

export interface NativeAgentList {
  folder: string;
  agents: NativeAgent[];
  /** Set when the stored on/off choice could not be read: nothing is enabled then. */
  notice: string | null;
}

/** One of the user's own command hooks, exactly as the file spells it. */
export interface NativeHook {
  /** `<event>:<group>:<handler>`, so Delete removes exactly the row that was shown. */
  id: string;
  event: string;
  matcher: string | null;
  command: string;
  timeout: number | null;
  shell: string | null;
}

/** `enabled` means the grant matches the file; `notEnabled` means there is no grant at all;
 * `changed` means a grant exists for different bytes. Both of the last two run nothing. */
export type NativeHookState = 'enabled' | 'changed' | 'notEnabled' | 'broken' | 'empty';

/** `changed`: enabled for other contents, so it is off until enabled again. `broken`: left out, with `problem`. */
export type NativePluginState = 'on' | 'off' | 'changed' | 'broken';

export interface NativePlugin {
  name: string;
  state: NativePluginState;
  problem?: string;
  version?: string;
  description?: string;
  /** The contents this row shows. Enabling sends it back, so it enables what was on screen. */
  sha256?: string;
  commands?: string[];
  skills?: string[];
  agents?: string[];
  hooks?: Array<{ event: string; matcher?: string | null; command: string }>;
  hooksEnabled?: boolean;
  servers?: Array<{ name: string; config: { command?: string; url?: string }; enabled: boolean }>;
}

export interface NativePluginList {
  folder: string;
  plugins: NativePlugin[];
  /** Why the choices file cannot be used, when it cannot. */
  notice: string | null;
}

export interface NativeHookList {
  folder: string;
  path: string;
  state: NativeHookState;
  /** SHA-256 of the file's bytes this list shows; Enable sends it back and grants only those. */
  sha256: string | null;
  /** Why the file cannot be used, when it cannot. */
  notice: string | null;
  hooks: NativeHook[];
  /** Events and handlers this runtime skips; not an error. */
  unsupported: Array<{ event: string; type: string }>;
  /** The native tool names a matcher can select. */
  toolNames: string[];
  defaultTimeout: number;
  /** The platform's default shell name, shown as the placeholder of the shell field. */
  defaultShell: string;
}
