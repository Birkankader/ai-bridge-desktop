/**
 * The user's own slash commands and skills, both from the app's data directory
 * (`~/.ai-bridge/commands/<name>.md`, `~/.ai-bridge/skills/<name>/SKILL.md`).
 *
 * Global only: nothing here is ever read from a project, so repository text can
 * never become a command or a skill the user trusts. `problem` is a code the UI
 * translates; a listed file with one is shown and never runs (commands) or is
 * never loaded (skills).
 */

import type { IdentityColor, IdentityIcon } from './identity';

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
  source?: NativeItemSource;
  /** The plugin it comes from, when `source` is `plugin`. */
  plugin?: string | null;
  /** Enabled, but left out of the agent's list because the budget is spent (the order is the list's). */
  overBudget?: boolean;
}

export interface NativeSkillList {
  folder: string;
  skills: NativeSkill[];
  /** Set when the stored on/off choice could not be read: nothing is enabled then. */
  notice: string | null;
  /** What the skills the agent is offered use of the prompt's skill budget, in bytes. */
  budget?: NativeBudget;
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
  source?: NativeItemSource;
  /** The plugin it comes from, when `source` is `plugin`. */
  plugin?: string | null;
  /** Null when the file names none, or a value the app does not know. */
  color?: IdentityColor | null;
  icon?: IdentityIcon | null;
  /** The model its tasks send their requests to; null or absent for the chat's own model. */
  model?: string | null;
  /** Enabled, but not offered to the model because the budget is spent (the order is the list's). */
  overBudget?: boolean;
}

export interface NativeAgentList {
  folder: string;
  agents: NativeAgent[];
  /** Set when the stored on/off choice could not be read: nothing is enabled then. */
  notice: string | null;
  /** What the agents the model is offered use of the per-request budget (name and description). */
  budget?: NativeBudget;
}

/** Where an agent or a skill comes from: the user's own folder, an enabled plugin, or the app. */
export type NativeItemSource = 'user' | 'plugin' | 'app';

/** The app's or a plugin's agent or skill that a file of the user's under the same name hides. */
export type NativeReplaced = { source: 'app' } | { source: 'plugin'; plugin: string } | null;

export interface NativeBudget {
  used: number;
  max: number;
}

/** A team template that names an agent. */
export interface NativeTeamRef {
  id: string;
  name: string;
}

/** The answer to a request that opens a dialog on the computer, when the user closed it. */
export interface NativeDialogCancelled {
  status: 'cancelled';
}

/** GET_NATIVE_AGENT: one agent for the editor. */
export interface NativeAgentDetail {
  name: string;
  source: NativeItemSource;
  plugin: string | null;
  /** Only the user's own files are changed; the app's and a plugin's are customized (a create under
   * the same name) or duplicated. */
  editable: boolean;
  /** The user's file; null for the app's and a plugin's. */
  path: string | null;
  description: string;
  /** As the loader reads it: a file with CRLF line ends keeps them here. A save compares with LF. */
  instructions: string;
  tools: string[] | null;
  readOnly: boolean;
  /** The model the file names (`model:`); null or absent for the chat's own, which Claude Code's
   * `inherit` also means. */
  model?: string | null;
  color: IdentityColor | null;
  icon: IdentityIcon | null;
  problem: NativeUserFileProblem | null;
  enabled: boolean;
  /** The exact text, for the text mode and Customize; null when it is not UTF-8 or is too long to show. */
  text: string | null;
  /** SHA-256 of the exact bytes: an update or a delete sends it back as `baseDigest`. */
  sha256: string | null;
  replaces: NativeReplaced;
  teams: NativeTeamRef[];
}

/** The agent editor's form. `tools: null` keeps every tool a task already has. */
export interface NativeAgentFields {
  description: string;
  instructions: string;
  tools: string[] | null;
  readOnly: boolean;
  /** A model ID of the chat's provider, or null for the chat's own model. A save that leaves the
   * key out keeps the line the file has. */
  model?: string | null;
  /** Null or absent for none. */
  color?: IdentityColor | null;
  icon?: IdentityIcon | null;
}

/** The text mode: these exact bytes are written, after the loader read them. */
export interface NativeRawText {
  raw: string;
}

export type NativeAgentCreateRequest = { name: string } & (NativeAgentFields | NativeRawText);

export type NativeAgentUpdateRequest = { name: string; newName?: string; baseDigest: string } & (
  | NativeAgentFields
  | NativeRawText
);

/** CREATE_NATIVE_AGENT and UPDATE_NATIVE_AGENT. */
export interface NativeAgentSaved {
  agent: NativeAgentDetail;
  agents: NativeAgentList;
  replaces: NativeReplaced;
  /** UPDATE only: the team templates a rename changed (empty otherwise). */
  teams?: NativeTeamRef[];
  renamed?: { from: string; to: string };
}

/** DELETE_NATIVE_AGENT: the templates that still name the deleted agent stay, and show it as off. */
export interface NativeAgentDeleted {
  agents: NativeAgentList;
  teams: NativeTeamRef[];
  restored: NativeReplaced;
}

export type NativeAgentImported = NativeDialogCancelled | ({ status: 'ok' } & NativeAgentSaved);

export type NativeToolGroup =
  | 'read'
  | 'search'
  | 'edit'
  | 'commands'
  | 'git'
  | 'web'
  | 'mcp'
  | 'delegation'
  | 'memory'
  | 'chat';

/** GET_NATIVE_TOOLS. An MCP tool is named `mcp__<server>__<tool>` or `mcp__<server>`, which no list holds. */
export interface NativeToolCatalogue {
  groups: NativeToolGroup[];
  tools: Array<{ name: string; group: NativeToolGroup; summary: string }>;
}

/**
 * WRITE_NATIVE_AGENT_DRAFT. What the model proposed, cut to fit the editor; a field is null when the
 * model gave nothing usable. `tools` null keeps every tool. Nothing is saved.
 */
export interface NativeAgentDraft {
  name: string | null;
  description: string | null;
  instructions: string;
  tools: string[] | null;
  readOnly: boolean;
}

/** WRITE_NATIVE_SKILL_DRAFT. The same for a skill. Nothing is saved. */
export interface NativeSkillDraft {
  name: string | null;
  description: string | null;
  instructions: string;
  argumentHint: string | null;
}

/** One of a skill's own files. Only UTF-8 text within `limits.fileBytes` is opened or replaced. */
export interface NativeSkillFile {
  /** `references/…` or `scripts/…`. */
  path: string;
  bytes: number;
  text: boolean;
  tooLarge: boolean;
  /** SHA-256 of the bytes, sent back as `baseDigest`; null for a file over the limit. */
  sha256: string | null;
}

/** GET_NATIVE_SKILL: one skill for the editor. */
export interface NativeSkillDetail {
  name: string;
  source: NativeItemSource;
  plugin: string | null;
  editable: boolean;
  /** The user's skill folder; null for the app's and a plugin's. */
  path: string | null;
  description: string;
  /** As the loader reads it: a file with CRLF line ends keeps them here. A save compares with LF. */
  instructions: string;
  modelInvocable: boolean;
  userInvocable: boolean;
  argumentHint: string | null;
  allowedTools: string[];
  problem: NativeUserFileProblem | null;
  enabled: boolean;
  text: string | null;
  /** SHA-256 of the exact `SKILL.md`: an update or a delete sends it back as `baseDigest`. */
  sha256: string | null;
  replaces: NativeReplaced;
  files: NativeSkillFile[];
  /** More files exist than a skill may have; the rest are not listed. */
  filesTruncated?: boolean;
  /** Links in the folder that were skipped, never followed. */
  linksSkipped?: number;
  limits: { files: number; depth: number; fileBytes: number; skillBytes: number };
}

/** The skill editor's form. Both invocations off is refused. */
export interface NativeSkillFields {
  description: string;
  instructions: string;
  /** Absent means true. */
  modelInvocable?: boolean;
  /** Absent means true. */
  userInvocable?: boolean;
  argumentHint?: string | null;
  /** Shown only: it never approves anything. */
  allowedTools?: string[];
}

export type NativeSkillCreateRequest = { name: string } & (NativeSkillFields | NativeRawText);

export type NativeSkillUpdateRequest = { name: string; newName?: string; baseDigest: string } & (
  | NativeSkillFields
  | NativeRawText
);

/** CREATE_NATIVE_SKILL and UPDATE_NATIVE_SKILL. */
export interface NativeSkillSaved {
  skill: NativeSkillDetail;
  skills: NativeSkillList;
  replaces: NativeReplaced;
  renamed?: { from: string; to: string };
}

export interface NativeSkillDeleted {
  skills: NativeSkillList;
  restored: NativeReplaced;
}

/** Why an import left a path out: a name outside the plain set, too deep, too large, or not part of a skill. */
export type NativeSkillImportSkip = 'name' | 'depth' | 'too_large' | 'not_copied';

export type NativeSkillImported =
  | NativeDialogCancelled
  | ({ status: 'ok'; skipped: Array<{ path: string; reason: NativeSkillImportSkip }> } & NativeSkillSaved);

/** GET_NATIVE_SKILL_FILE. */
export interface NativeSkillFileContent {
  name: string;
  path: string;
  content: string;
  sha256: string;
  bytes: number;
}

/**
 * UPDATE_NATIVE_SKILL_FILE: `content` writes text, `newPath` moves the file, both do both. Replacing
 * text needs `baseDigest`; a move without new text checks it only when sent; a new file takes none.
 */
export interface NativeSkillFileUpdateRequest {
  name: string;
  path: string;
  content?: string;
  newPath?: string;
  baseDigest?: string;
}

export interface NativeSkillFileSaved {
  skill: NativeSkillDetail;
  file: { path: string; sha256: string | null };
}

export type NativeSkillAddSkip = 'name' | 'limit' | 'too_large' | 'link' | 'unreadable' | 'exists';

export type NativeSkillFilesAdded =
  | NativeDialogCancelled
  | {
      status: 'ok';
      added: string[];
      skipped: Array<{ name: string; reason: NativeSkillAddSkip }>;
      skill: NativeSkillDetail;
    };

/** NATIVE_AGENTS_UPDATED and NATIVE_SKILLS_UPDATED: reload; `name` when one item changed. */
export interface NativeUserContentUpdated {
  name?: string;
}

/**
 * An agent or skill editor's refusal that one field caused starts with `[field <name>] ` (the core's
 * `frontmatter::field_error`): `name`, `description`, `instructions`, `tools`, `readOnly`, `color`,
 * `icon`, `invocation`, `modelInvocable`, `userInvocable`, `argumentHint`, `allowedTools`, `path` or
 * `content`. Any other refusal has no prefix.
 */
export const FIELD_ERROR_PREFIX = /^\[field ([A-Za-z]+)\] /;

/** Splits an editor's refusal into the field it concerns (null when none) and the sentence to show. */
export function parseFieldError(error: string): { field: string | null; message: string } {
  const match = FIELD_ERROR_PREFIX.exec(error);
  return match ? { field: match[1], message: error.slice(match[0].length) } : { field: null, message: error };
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
  /**
   * `app`: the app ships it. It is on until turned off, has no digest to confirm and cannot be
   * deleted. `user`: a folder the user installed.
   */
  source?: 'app' | 'user';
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
  servers?: NativePluginServer[];
  /**
   * Of one of the app's plugins: where it stands on this computer, or null while it is off. Only
   * `ready` and `active` mean it works now; the detail says what is missing or what failed.
   */
  readiness?: { state: NativePluginReadiness; detail: string | null } | null;
  /** Of one of the app's plugins: where it comes from, as its manifest pins it. */
  sourceInfo?: { url?: string; commit?: string; package?: string; license?: string } | null;
  /** What its own install left to say (a step that failed); empty when nothing. */
  installNotes?: string[];
  /** What it needs on this computer. */
  runtime?: {
    node: string | null;
    browser: string | null;
    python: { package: string; version: string } | null;
    bin: string[];
  };
  /** Ponytail only: the level in effect and the levels there are. */
  level?: string;
  levels?: string[];
}

export type NativePluginReadiness =
  | 'ready' | 'active' | 'waiting' | 'preparing' | 'missing' | 'unsupported' | 'failed';

/** One MCP server of a plugin. The app's own have an id, and are offered to chats while it is on. */
export interface NativePluginServer {
  name: string;
  config?: { command?: string; url?: string };
  enabled: boolean;
  id?: string;
  /** It reaches a service on the internet. */
  online?: boolean;
  /** The files one of a chat's folders must hold for it to start there. */
  when?: string[];
  /** The key it sends to its own service; only whether one is saved, never the key. */
  credential?: { id: string; optional: boolean; saved: boolean };
}

export interface NativePluginList {
  folder: string;
  plugins: NativePlugin[];
  /** Why the choices file cannot be used, when it cannot. */
  notice: string | null;
}

/** One hook the app ships. `title` and `description` are English, for a locale without its own text. */
export interface NativeAppHook {
  id: string;
  event: string;
  /** The tools it looks at. */
  tools: string[];
  title: string;
  description: string;
  enabled: boolean;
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
  /** The hooks the app ships: checks built into it, each on until the user turns it off. */
  appHooks?: NativeAppHook[];
  /** Why the choices of the app's own hooks cannot be used, when they cannot; all of them are then on. */
  appHooksNotice?: string | null;
  /** Events and handlers this runtime skips; not an error. */
  unsupported: Array<{ event: string; type: string }>;
  /** The native tool names a matcher can select. */
  toolNames: string[];
  defaultTimeout: number;
  /** The platform's default shell name, shown as the placeholder of the shell field. */
  defaultShell: string;
}
