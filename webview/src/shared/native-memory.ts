/**
 * One entry of the built-in agent's memory (`~/.ai-bridge/native-memory.json`), as the file holds it.
 * Fields this version does not know are kept by the core and may arrive too.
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

/** What `GET_NATIVE_MEMORY` and every change to memory answer. Memory has no size limit. */
export interface NativeMemoryView {
  /** On unless the user turned it off. */
  enabled: boolean;
  entries: NativeMemoryEntry[];
  /** The size the entries have in a chat's prompt. */
  bytes: number;
  /** Set when the file could not be read: memory is off, and the file is kept as it is. */
  notice?: string;
}
