import { createContext, useCallback, useContext, useState } from 'react';

/**
 * Which step groups and tool cards the reader opened or closed, per chat, so leaving
 * a chat and coming back finds them as they were.
 *
 * Only the reader's own choices are kept, not the defaults: a card nobody touched
 * follows its default, which a later result can still change (a failed call opens).
 * It is a view preference of this webview, like the scroll position, so it lives in
 * localStorage and nothing is written to the chat itself.
 */
const STORAGE_KEY = 'aibridge:chat-open-state';
/** Older chats give way first; a chat that was opened last is written last. */
const MAX_CHATS = 50;
const MAX_ENTRIES_PER_CHAT = 500;
const WRITE_DELAY_MS = 300;

type Choices = Record<string, boolean>;

let chats: Map<string, Choices> | null = null;
let writeTimer: ReturnType<typeof setTimeout> | undefined;

function load(): Map<string, Choices> {
  if (chats) return chats;
  chats = new Map();
  try {
    const stored = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null') as unknown;
    if (stored && typeof stored === 'object' && !Array.isArray(stored)) {
      for (const [chat, choices] of Object.entries(stored)) {
        if (choices && typeof choices === 'object' && !Array.isArray(choices)) chats.set(chat, choices as Choices);
      }
    }
  } catch {
    // Unreadable or unavailable: every card follows its default.
  }
  return chats;
}

function write(): void {
  writeTimer = undefined;
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(Object.fromEntries(load())));
  } catch {
    // Quota or privacy mode: the choices still hold for this visit.
  }
}

export function recallOpen(chat: string | null, entry: string): boolean | null {
  if (!chat) return null;
  return load().get(chat)?.[entry] ?? null;
}

export function rememberOpen(chat: string | null, entry: string, open: boolean): void {
  if (!chat) return;
  const all = load();
  const choices = all.get(chat) ?? {};
  delete choices[entry];
  choices[entry] = open;
  const keys = Object.keys(choices);
  if (keys.length > MAX_ENTRIES_PER_CHAT) delete choices[keys[0]];
  // Delete and set: the Map's order is what decides which chat goes first.
  all.delete(chat);
  all.set(chat, choices);
  if (all.size > MAX_CHATS) all.delete(all.keys().next().value as string);
  writeTimer ??= setTimeout(write, WRITE_DELAY_MS);
}

/** Test seam: the module keeps its choices between renders on purpose. */
export function resetRememberedOpenForTests(): void {
  chats = null;
  if (writeTimer !== undefined) clearTimeout(writeTimer);
  writeTimer = undefined;
}

/** The chat the rows below belong to. Null: a chat with no id yet remembers nothing. */
export const OpenStateChatContext = createContext<string | null>(null);

/**
 * The reader's choice for one card: null until they make one. A card outlives its
 * row only here, so a row that is drawn again (a revisit, a reclaimed row) reads it back.
 */
export function useRememberedOpen(entry: string | undefined): [boolean | null, (open: boolean) => void] {
  const chat = useContext(OpenStateChatContext);
  const [choice, setChoice] = useState<boolean | null>(() => (entry ? recallOpen(chat, entry) : null));
  const choose = useCallback((open: boolean) => {
    setChoice(open);
    if (entry) rememberOpen(chat, entry, open);
  }, [chat, entry]);
  return [choice, choose];
}
