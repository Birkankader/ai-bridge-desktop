import { useSyncExternalStore } from 'react';

/**
 * The folder whose change is being explained on screen, or null. Asked for from the summary beside
 * the chat and from the Git view, drawn by the chat page (`ChangeExplanationHost`).
 */
let folder: string | null = null;
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function set(next: string | null): void {
  if (folder === next) return;
  folder = next;
  for (const listener of listeners) listener();
}

/** Open the explanation of what is not in the main branch yet, in the repository [next] is in. */
export function openChangeExplanation(next: string): void {
  set(next);
}

export function closeChangeExplanation(): void {
  set(null);
}

export function useChangeExplanation(): string | null {
  return useSyncExternalStore(subscribe, () => folder);
}
