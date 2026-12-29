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
export interface ChangesDockRequest extends ChangesDockAsk {
  key: number;
}

export interface ChangesDockAsk {
  view?: ReviewSessionView;
  focusPath?: string;
  /** The Git view's folder, for an environment of several. */
  folder?: string;
  /** What the Git view does once it is there: ready to write a message, reviewing, or with the pull request's form open. */
  action?: 'commit' | 'review' | 'pullRequest';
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
export function showChangesInDock(request: ChangesDockAsk = {}): void {
  current = { ...request, key: ++counter };
  for (const listener of listeners) listener();
  setPanelOpen('changes', true);
}

/** The action the last request asked for, once: a tab drawn again later does not do it again. */
export function takeChangesAction(): ChangesDockAsk['action'] | null {
  const action = current?.action ?? null;
  if (current && action) current = { ...current, action: undefined };
  return action;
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
