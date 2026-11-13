/**
 * What the getting-started list on the welcome screen remembers: the steps the user has done that
 * cannot be read from the app's own state later (a mode once picked, a team once chosen), and that
 * the list was closed.
 *
 * In `localStorage`, which every window of the app shares, so a step done in one window is done in
 * all. It is a convenience of this install: nothing else reads it, and losing it only brings the
 * list back.
 */
import { useSyncExternalStore } from 'react';

export const GETTING_STARTED_KEY = 'aibridge:gettingStarted';

/** The steps that stay done once they were seen done. `connect` is read from the provider each time. */
export const STICKY_STEPS = ['folder', 'message', 'plan', 'team'] as const;
export type StickyStep = (typeof STICKY_STEPS)[number];

export interface GettingStartedState {
  done: readonly StickyStep[];
  /** The user closed the list, or finished it. */
  hidden: boolean;
}

const EMPTY: GettingStartedState = { done: [], hidden: false };

function parse(raw: string | null): GettingStartedState {
  if (!raw) return EMPTY;
  try {
    const value = JSON.parse(raw) as { done?: unknown; hidden?: unknown } | null;
    if (!value || typeof value !== 'object') return EMPTY;
    const done = Array.isArray(value.done) ? STICKY_STEPS.filter(step => (value.done as unknown[]).includes(step)) : [];
    return { done, hidden: value.hidden === true };
  } catch {
    return EMPTY;
  }
}

function read(): GettingStartedState {
  try {
    return parse(window.localStorage.getItem(GETTING_STARTED_KEY));
  } catch {
    return EMPTY;
  }
}

/** `undefined` until the storage was read. */
let state: GettingStartedState | undefined;
const listeners = new Set<() => void>();

function current(): GettingStartedState {
  state ??= read();
  return state;
}

function write(next: GettingStartedState) {
  state = next;
  try {
    window.localStorage.setItem(GETTING_STARTED_KEY, JSON.stringify(next));
  } catch {
    // A window that cannot store it keeps it until it closes.
  }
  for (const listener of listeners) listener();
}

/** Another window wrote: read again. */
function onStorage(event: StorageEvent) {
  if (event.key !== null && event.key !== GETTING_STARTED_KEY) return;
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

/** The user did this step. Costs nothing when it was already done, so callers need not ask first. */
export function markGettingStarted(step: StickyStep): void {
  const now = current();
  if (now.done.includes(step)) return;
  write({ ...now, done: [...now.done, step] });
}

/** Close the list for good: the X on it, or its last step. */
export function hideGettingStarted(): void {
  const now = current();
  if (!now.hidden) write({ ...now, hidden: true });
}

export function useGettingStarted(): GettingStartedState {
  return useSyncExternalStore(subscribe, current);
}

/** For tests: forget what was read. */
export function resetGettingStartedForTests(): void {
  state = undefined;
}
