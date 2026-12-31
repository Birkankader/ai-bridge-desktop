/**
 * The release notes of the version that is running, kept from the moment its update was installed.
 *
 * The update feed says what is new in the version it offers, and the app that reads that is the
 * old one: the new one starts knowing nothing. So the notes are put here as soon as a window learns
 * of the update, and the new version finds them at its first start and points to them until they
 * were opened or put away (the card above the user's name in the rail). Not at the
 * moment the installer takes over: on Windows it ends the process right away, and a write made then
 * did not reach the disk, so 0.42.0 started with nothing to show.
 *
 * In `localStorage`, which every window of the app shares: the window that shows them marks them
 * seen for the others. The notes of a next update are kept beside those of the running version, so
 * neither takes the place of the other however long the user leaves them unread. Notes for another version than the running one are never shown (an install
 * that failed, a version installed by hand over them). An app that was installed by hand has none:
 * nothing is asked of any server to find them.
 */
import { useSyncExternalStore } from 'react';

export const WHATS_NEW_KEY = 'aibridge:whatsNew';

/** Window event asking the app shell to show the notes of the running version again. */
export const OPEN_WHATS_NEW_EVENT = 'open-whats-new';

/** A feed's notes are a screen or two; more than this is not notes. */
const MAX_NOTES_LENGTH = 20_000;

export interface WhatsNewEntry {
  /** The version the notes describe. */
  version: string;
  /** The feed's notes, as it wrote them. */
  notes: string;
  /** When that version was published (RFC 3339), when the feed said. */
  date?: string;
  /** They were opened, or the card that points to them was closed. */
  seen: boolean;
  /** The notes of the update on offer, kept beside those of the running version. */
  next?: WhatsNewEntry;
}

function entryOf(value: Partial<WhatsNewEntry> | null | undefined): WhatsNewEntry | null {
  if (!value || typeof value.version !== 'string' || typeof value.notes !== 'string' || !value.notes.trim()) return null;
  return {
    version: value.version,
    notes: value.notes.slice(0, MAX_NOTES_LENGTH),
    date: typeof value.date === 'string' ? value.date : undefined,
    seen: value.seen === true,
  };
}

function parse(raw: string | null): WhatsNewEntry | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as Partial<WhatsNewEntry> | null;
    const kept = entryOf(value);
    const next = entryOf(value?.next);
    return kept && next ? { ...kept, next } : kept;
  } catch {
    return null;
  }
}

function read(): WhatsNewEntry | null {
  try {
    return parse(window.localStorage.getItem(WHATS_NEW_KEY));
  } catch {
    return null;
  }
}

/** `undefined` until the storage was read. */
let entry: WhatsNewEntry | null | undefined;
const listeners = new Set<() => void>();

function current(): WhatsNewEntry | null {
  if (entry === undefined) entry = read();
  return entry;
}

function notify() {
  for (const listener of listeners) listener();
}

function write(next: WhatsNewEntry) {
  entry = next;
  try {
    window.localStorage.setItem(WHATS_NEW_KEY, JSON.stringify(next));
  } catch {
    // A window that cannot store them shows them only while it lives, which an install ends.
  }
  notify();
}

/** Another window wrote: read again. */
function onStorage(event: StorageEvent) {
  if (event.key !== null && event.key !== WHATS_NEW_KEY) return;
  entry = undefined;
  notify();
}

function subscribe(listener: () => void): () => void {
  if (listeners.size === 0) window.addEventListener('storage', onStorage);
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener('storage', onStorage);
  };
}

/**
 * Keep the notes of an update on offer, for the version it installs. An update without notes keeps
 * nothing. The notes of the running version (`running`) stay: the new ones are kept beside them.
 */
export function rememberUpdateNotes(update: { version: string; notes?: string; date?: string }, running?: string | null): void {
  const notes = update.notes?.trim();
  if (!update.version || !notes) return;
  const offered: WhatsNewEntry = { version: update.version, notes: notes.slice(0, MAX_NOTES_LENGTH), date: update.date, seen: false };
  const kept = current();
  // A second window reporting the same install must not bring back notes that were read.
  if ([kept, kept?.next].some((one) => one?.version === offered.version && one.notes === offered.notes)) return;
  const own = whatsNewFor(running ?? null);
  write(own && plain(own.version) !== plain(offered.version) ? { ...own, next: offered } : offered);
}

/** A feed may write `v0.14.0` where the app says `0.14.0`. */
function plain(version: string): string {
  return version.trim().replace(/^v/i, '');
}

/** The notes of [version], when they were kept. */
export function whatsNewFor(version: string | null): WhatsNewEntry | null {
  if (version === null) return null;
  const kept = current();
  return [kept, kept?.next].find((one) => one && plain(one.version) === plain(version)) ?? null;
}

export function markWhatsNewSeen(version: string): void {
  const kept = whatsNewFor(version);
  if (kept && !kept.seen) write({ ...kept, seen: true });
}

/** {@link whatsNewFor} for a component, kept current when they are marked seen here or in another window. */
export function useWhatsNew(version: string | null): WhatsNewEntry | null {
  return useSyncExternalStore(subscribe, () => whatsNewFor(version));
}

/** Show the notes of the running version again (the guide's button, a palette entry). */
export function openWhatsNew(): void {
  window.dispatchEvent(new CustomEvent(OPEN_WHATS_NEW_EVENT));
}

/** For tests: forget what was read. */
export function resetWhatsNewForTests(): void {
  entry = undefined;
}
