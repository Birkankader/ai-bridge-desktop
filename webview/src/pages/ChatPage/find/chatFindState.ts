/**
 * Whether find in chat is open in this window.
 *
 * A module store, not a context: every message row reads it, and a context change
 * would reconcile all of them on a key press. Rows subscribe with
 * `useSyncExternalStore` and only one value ever changes.
 */
const listeners = new Set<() => void>();
let open = false;

export function isChatFindOpen(): boolean {
  return open;
}

export function setChatFindOpen(next: boolean): void {
  if (open === next) return;
  open = next;
  listeners.forEach(listener => listener());
}

export function subscribeChatFind(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
