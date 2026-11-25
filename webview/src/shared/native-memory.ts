/**
 * One entry of the built-in agent's memory for every chat (`~/.ai-bridge/native-memory.json`), as the
 * file holds it. Fields this version does not know are kept by the core and may arrive too.
 */
export interface NativeMemoryEntry {
  key: string;
  text: string;
  createdAt?: string | null;
  updatedAt?: string | null;
  /** `settings` when typed in Settings, `chat` when the agent saved it after an approval card. */
  source?: 'settings' | 'chat' | string | null;
  /** The chat that saved it, for `source` `chat`. */
  sessionId?: string | null;
}

/** `rule`: what the user stated or approved. `lesson`: what went wrong and what fixed it (shown as a note). */
export type NativeMemoryKind = 'rule' | 'lesson';

/** One entry of a project's memory (`~/.ai-bridge/memory/projects/<id>/<key>.md`), as its file holds it. */
export interface NativeProjectMemoryEntry {
  /** The project identity whose folder holds the file. */
  folder: string;
  key: string;
  type: NativeMemoryKind;
  /** One line: for a rule the rule, for a note the note itself. */
  summary: string;
  /** Detail a person may read; never sent to a model. */
  body: string;
  /** The error line a note was learned from. */
  trigger: string | null;
  /** The first words of the command that failed. */
  command: string | null;
  /** Folders the entry is about, relative to the project folder. */
  paths: string[];
  /** Files the entry is about, relative to the project folder: reading or changing one delivers it. */
  files?: string[];
  /** `user` (typed in Settings), `chat` (the agent's `set_memory`) or `harness` (learned by the app). */
  source: 'user' | 'chat' | 'harness' | string;
  sessionId: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  confirmedAt: string | null;
  /** How often the entry was delivered to a chat, when it ever was. */
  uses?: { count: number; lastAt: string } | null;
  /**
   * What Settings should point out: `gone` (every folder and file it names is gone), `unused` (never
   * delivered and older than 30 days), `similar` (another entry says nearly the same, named in `similarTo`).
   */
  health?: NativeMemoryHealth[];
  /** The key of the entry it says nearly the same as, with `similar`. */
  similarTo?: string;
}

/** One mark of an entry's health in Settings. */
export type NativeMemoryHealth = 'gone' | 'unused' | 'similar';

/** A project folder that has memory. */
export interface NativeMemoryProject {
  id: string;
  name: string;
  /** The paths this project was seen at. */
  paths: string[];
  entries: NativeProjectMemoryEntry[];
  /** Files of the project's memory folder that gave no entry, with the reason. */
  problems: { file: string; reason: string }[];
  /** How many replaced or removed entries the project's archive holds. */
  archived: number;
}

/** A save that needed the user's approval while nobody was there to give it. */
export interface NativeMemoryPending {
  id: string;
  tool: 'set_memory' | 'delete_memory';
  scope: 'global' | 'project';
  folders: { id: string; name: string }[];
  key: string;
  type: NativeMemoryKind;
  /** The text to save; `null` for a removal. */
  text: string | null;
  /** The text it replaces or removes, when the entry exists. */
  before: string | null;
  sessionId: string;
  createdAt: string;
}

/** One entry a `memory_saved` record names: what was written, and what UNDO_NATIVE_MEMORY_ENTRY needs. */
export interface NativeMemorySavedEntry {
  folder: string;
  folderName: string;
  key: string;
  type: NativeMemoryKind;
  summary: string;
  updatedAt: string;
}

/** One entry a `memory_recall` record delivered to the model, and why it matched. */
export interface NativeMemoryRecalledEntry {
  id: string;
  folder: string;
  key: string;
  type: NativeMemoryKind;
  summary: string;
  hash: string;
  date: string;
  match: 'command' | 'folder' | 'message' | 'file' | 'topic';
}

/** What `GET_NATIVE_MEMORY` and every change to memory answer. Memory has no size limit. */
export interface NativeMemoryView {
  /** On unless the user turned it off. */
  enabled: boolean;
  /** Memory for every chat. */
  entries: NativeMemoryEntry[];
  /** The size the every-chat entries have in a chat's prompt. */
  bytes: number;
  /** The ceiling of the memory message at the start of a chat, in bytes (1024 to 65536; 8192 unless changed). */
  promptBytes?: number;
  /** Save a note when a command failed and was then fixed. On unless turned off. */
  capture?: boolean;
  /** Let the side model word those notes. On unless turned off. */
  refine?: boolean;
  /** After a turn that showed a correction or a struggle, let the side model say what it taught. On unless turned off. */
  curate?: boolean;
  projects?: NativeMemoryProject[];
  pending?: NativeMemoryPending[];
  /** Set when the file could not be read: memory is off, and the file is kept as it is. */
  notice?: string;
}
