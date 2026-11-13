/**
 * The release notes of the version that is running, kept from the moment its update was installed.
 *
 * The update feed says what is new in the version it offers, and the app that reads that is the
 * old one: the new one starts knowing nothing. So when an install reaches the installer, the notes
 * are put here, and the new version finds them at its first start and shows them once.
 *
 * In `localStorage`, which every window of the app shares: the window that shows them marks them
 * seen for the others. Notes for another version than the running one are never shown (an install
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
  /** They were shown once. */
  seen: boolean;
}

function parse(raw: string | null): WhatsNewEntry | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as Partial<WhatsNewEntry> | null;
    if (!value || typeof value.version !== 'string' || typeof value.notes !== 'string' || !value.notes.trim()) return null;
    return {
      version: value.version,
      notes: value.notes.slice(0, MAX_NOTES_LENGTH),
      date: typeof value.date === 'string' ? value.date : undefined,
      seen: value.seen === true,
    };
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

/** Keep the notes of the update that is being installed. An update without notes keeps nothing. */
export function rememberUpdateNotes(update: { version: string; notes?: string; date?: string }): void {
  const notes = update.notes?.trim();
  if (!update.version || !notes) return;
  const kept = current();
  // A second window reporting the same install must not bring back notes that were read.
  if (kept && kept.version === update.version && kept.notes === notes.slice(0, MAX_NOTES_LENGTH)) return;
  write({ version: update.version, notes: notes.slice(0, MAX_NOTES_LENGTH), date: update.date, seen: false });
}

/** A feed may write `v0.14.0` where the app says `0.14.0`. */
function plain(version: string): string {
  return version.trim().replace(/^v/i, '');
}

/** The notes of [version], when they were kept. */
export function whatsNewFor(version: string | null): WhatsNewEntry | null {
  const kept = current();
  return kept && version !== null && plain(kept.version) === plain(version) ? kept : null;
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
