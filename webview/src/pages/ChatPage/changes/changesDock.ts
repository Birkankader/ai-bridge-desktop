import { useSyncExternalStore } from 'react';
import type { ReviewSessionView } from '@/components/ReviewSheet/reviewSheetStore';
import { setPanelOpen } from '../panels/panelState';

/**
 * What the Changes tab of the side dock was last asked to show: a view and a file in it.
 *
 * The changes bar above the composer asks, the tab draws: they are far apart in the tree, as the
 * panels and the top bar's menu are, so this is a small store like `panelState`. `key` changes on
 * every request, so asking for the same file twice still selects it again after the user moved on.
 */
export interface ChangesDockRequest {
  view?: ReviewSessionView;
  focusPath?: string;
  key: number;
}

let current: ChangesDockRequest | null = null;
let counter = 0;
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The last request, or null before any. */
export function changesDockRequest(): ChangesDockRequest | null {
  return current;
}

/** Open the Changes tab on [view] (the conversation's files by default), with [focusPath] selected. */
export function showChangesInDock(request: { view?: ReviewSessionView; focusPath?: string } = {}): void {
  current = { ...request, key: ++counter };
  for (const listener of listeners) listener();
  setPanelOpen('changes', true);
}

export function useChangesDockRequest(): ChangesDockRequest | null {
  return useSyncExternalStore(subscribe, changesDockRequest, changesDockRequest);
}

/** For tests: no request. */
export function resetChangesDock(): void {
  current = null;
  counter = 0;
  for (const listener of listeners) listener();
}
