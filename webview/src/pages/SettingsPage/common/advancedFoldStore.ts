/**
 * Which settings pages have their Advanced box open: a list of fold ids, `category` for a page's
 * own rows and `category:agent` for one agent's rows on the agents page.
 *
 * In `localStorage`, which every window of the app shares. Only the user's own click on the box's
 * heading writes it; a search result that opens the box does not. It is a convenience of this
 * install: nothing else reads it, and losing it only folds the boxes again.
 */
import { useSyncExternalStore } from 'react';

export const ADVANCED_OPEN_KEY = 'aibridge:settingsAdvancedOpen';

const NONE: readonly string[] = [];

function parse(raw: string | null): readonly string[] {
  if (!raw) return NONE;
  try {
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) ? value.filter((id): id is string => typeof id === 'string') : NONE;
  } catch {
    return NONE;
  }
}

function read(): readonly string[] {
  try {
    return parse(window.localStorage.getItem(ADVANCED_OPEN_KEY));
  } catch {
    return NONE;
  }
}

/** `undefined` until the storage was read. */
let state: readonly string[] | undefined;
const listeners = new Set<() => void>();

function current(): readonly string[] {
  state ??= read();
  return state;
}

/** Another window wrote: read again. */
function onStorage(event: StorageEvent) {
  if (event.key !== null && event.key !== ADVANCED_OPEN_KEY) return;
  state = undefined;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  if (listeners.size === 0) window.addEventListener('storage', onStorage);
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener('storage', onStorage);
  };
}

/** The user opened or closed the box `id`. */
export function rememberAdvancedOpen(id: string, open: boolean): void {
  const now = current();
  if (now.includes(id) === open) return;
  const next = open ? [...now, id] : now.filter((other) => other !== id);
  state = next;
  try {
    window.localStorage.setItem(ADVANCED_OPEN_KEY, JSON.stringify(next));
  } catch {
    // A window that cannot store it keeps it until it closes.
  }
  for (const listener of listeners) listener();
}

/** Whether the user left the box `id` open. */
export function useAdvancedOpen(id: string): boolean {
  return useSyncExternalStore(subscribe, current).includes(id);
}

/** For tests: forget what was read. */
export function resetAdvancedFoldForTests(): void {
  state = undefined;
}
