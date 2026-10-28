import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';
import { closeReviewSheet, openProposal, openSessionChanges } from './reviewSheetStore';

/** The three ways a caller drives the review sheet. */
export interface ReviewSheetControls {
  /** Show the pending edit behind [toolUseId], to be accepted or rejected. */
  openProposal(toolUseId: string): void;
  /**
   * Show the edits Claude already made in this conversation. A pending file
   * (one still waiting for an answer) jumps to the proposal instead.
   */
  openSessionChanges(files: SessionFileChange[], focusPath?: string): void;
  /** Close the sheet. Does not answer anything. */
  close(): void;
}

// One object for the life of the page: callers put it in dependency lists.
const controls: ReviewSheetControls = {
  openProposal,
  openSessionChanges,
  close: closeReviewSheet,
};

/**
 * Open and close the review sheet from anywhere in the app.
 *
 * Stable across renders. With no {@link ReviewSheetHost} mounted (a window
 * without the shell, a component under test) the calls change nothing visible.
 */
export function useReviewSheet(): ReviewSheetControls {
  return controls;
}
