import { useSyncExternalStore } from 'react';
import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';

/**
 * What the review sheet has been asked to show.
 *
 * `proposal`: one pending file edit (or write), waiting for the user's answer.
 * `session`: the edits the agent already made in this conversation, read-only.
 *
 * `key` changes on every request, so asking for the same thing twice still
 * remounts the sheet's content (a fresh fetch, fresh decisions) instead of
 * showing a stale copy.
 *
 * A session review opens on one of its views: what the conversation changed as a
 * whole (`conversation`), turn by turn (`turns`), or what `git diff` says of the
 * working tree (`tree`), which also sees what commands changed.
 */
export type ReviewSessionView = 'conversation' | 'turns' | 'tree';

export type ReviewSheetRequest =
  | { mode: 'proposal'; toolUseId: string; key: number }
  | { mode: 'session'; files: SessionFileChange[]; focusPath?: string; view?: ReviewSessionView; key: number };

/**
 * The sheet's open state lives outside React.
 *
 * Whoever opens a review is not the one who draws it: the changes bar, the
 * permission prompt's file link and the unprompted open all sit inside the
 * conversation, while the sheet is mounted once in the app shell above it. A
 * context would need a provider above both, and the shell is the only piece
 * that owns that place; a store lets the shell mount a host with one line and
 * lets every caller (including code outside React, such as a hook's async
 * continuation) open it, and do nothing where no host is mounted.
 */
let current: ReviewSheetRequest | null = null;
let counter = 0;
const listeners = new Set<() => void>();

function emit(): void {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function snapshot(): ReviewSheetRequest | null {
  return current;
}

/** Show the review of a pending edit, wherever it was asked for. */
export function openProposal(toolUseId: string): void {
  if (!toolUseId) return;
  current = { mode: 'proposal', toolUseId, key: ++counter };
  emit();
}

/** Show the edits Claude already made, with [focusPath] selected when it is one of them, on [view]. */
export function openSessionChanges(files: SessionFileChange[], focusPath?: string, view?: ReviewSessionView): void {
  current = { mode: 'session', files, focusPath, view, key: ++counter };
  emit();
}

/** Show the working tree's own diff beside the conversation's changes, with [focusPath] selected. */
export function openWorkingTreeChanges(files: SessionFileChange[], focusPath?: string): void {
  current = { mode: 'session', files, focusPath, view: 'tree', key: ++counter };
  emit();
}

/**
 * The conversation moved on while its review is open beside it: the list follows, keeping the view
 * and the file on screen. A request for something else is left alone, and so is a closed sheet.
 */
export function syncSessionChanges(files: SessionFileChange[]): void {
  if (current?.mode !== 'session' || current.files === files) return;
  current = { ...current, files };
  emit();
}

/** Close the sheet. Nothing is answered by closing: a pending question stays open. */
export function closeReviewSheet(): void {
  if (current === null) return;
  current = null;
  emit();
}

/** Whether a review is on screen right now. Read by the keyboard bindings, which live outside React. */
export function isReviewSheetOpen(): boolean {
  return current !== null;
}

/** The request on screen, or null while the sheet is closed. */
export function useReviewSheetRequest(): ReviewSheetRequest | null {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

/** Test seam: forget any request, so cases do not leak into each other. */
export function resetReviewSheet(): void {
  current = null;
  counter = 0;
  emit();
}
