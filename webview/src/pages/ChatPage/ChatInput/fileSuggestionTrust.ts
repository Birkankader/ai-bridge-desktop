import { useSyncExternalStore } from 'react';

/** A project's own `fileSuggestion` command the user has not trusted, as an `@` search reported it. */
export interface FileSuggestionOffer {
  workingDir: string;
  command: string;
  /** The digest the core gave for this text: Trust sends it back, so only what was shown is trusted. */
  sha256: string;
}

let offer: FileSuggestionOffer | null = null;
const listeners = new Set<() => void>();
/** Questions closed until the window reloads, by folder and digest: a question should not nag. */
const closed = new Set<string>();
const keyOf = (value: FileSuggestionOffer) => `${value.workingDir}\n${value.sha256}`;

function emit() {
  for (const listener of listeners) listener();
}

/**
 * What one `LIST_PROJECT_FILES` answer said about the searched project's own command: its
 * `untrustedFileSuggestion`, or nothing once the project names none or the user trusted it.
 */
export function reportFileSuggestion(workingDir: string, untrusted: unknown) {
  const value = untrusted as { command?: unknown; sha256?: unknown } | null | undefined;
  if (!value || typeof value.command !== 'string' || typeof value.sha256 !== 'string') {
    if (offer?.workingDir === workingDir) {
      offer = null;
      emit();
    }
    return;
  }
  const next = { workingDir, command: value.command, sha256: value.sha256 };
  if (closed.has(keyOf(next)) || (offer && keyOf(offer) === keyOf(next))) return;
  offer = next;
  emit();
}

/** The user closed the question: not asked again for this text until the window reloads. */
export function closeFileSuggestionOffer() {
  if (!offer) return;
  closed.add(keyOf(offer));
  offer = null;
  emit();
}

/** The command was trusted: nothing left to ask. */
export function clearFileSuggestionOffer() {
  offer = null;
  emit();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useFileSuggestionOffer(): FileSuggestionOffer | null {
  return useSyncExternalStore(subscribe, () => offer);
}

/** Tests only: forget every question and every close. */
export function resetFileSuggestionOffers() {
  offer = null;
  closed.clear();
  emit();
}
