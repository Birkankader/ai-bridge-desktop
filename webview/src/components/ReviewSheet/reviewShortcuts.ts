import { isMac } from '@/config/environment';
import { isReviewSheetOpen } from './reviewSheetStore';

/**
 * What the keyboard can ask of an open review sheet.
 *
 *   accept         Ctrl+Enter (Cmd+Enter): accept what is kept, as the footer button does
 *   reject         Ctrl+Backspace (Cmd+Backspace): open "Reject and explain"
 *   next-file      Alt+Down: the next file or proposal
 *   previous-file  Alt+Up: the previous one
 *
 * The bindings are registered in the command palette's keyboard registry like
 * every other shortcut; they arrive at the sheet as {@link REVIEW_SHEET_COMMAND_EVENT},
 * the way the rail's toggle does, so there is one path from a key to the sheet.
 */
export type ReviewSheetCommand = 'accept' | 'reject' | 'next-file' | 'previous-file';

/** Every command, in the order the keyboard registry binds them. */
export const REVIEW_SHEET_COMMANDS: readonly ReviewSheetCommand[] = ['accept', 'reject', 'next-file', 'previous-file'];

/** Dispatched on `window` with the command as `detail`. */
export const REVIEW_SHEET_COMMAND_EVENT = 'review-sheet:command';

/** The command [e] stands for, or null. Only meaningful while the sheet is open (see {@link matchReviewShortcut}). */
export function reviewShortcutFor(e: KeyboardEvent): ReviewSheetCommand | null {
  const mod = e.metaKey || e.ctrlKey;
  if (mod && !e.shiftKey && !e.altKey && e.key === 'Enter') return 'accept';
  if (mod && !e.shiftKey && !e.altKey && e.key === 'Backspace') return 'reject';
  if (e.altKey && !mod && !e.shiftKey && e.key === 'ArrowDown') return 'next-file';
  if (e.altKey && !mod && !e.shiftKey && e.key === 'ArrowUp') return 'previous-file';
  return null;
}

/** Whether keys typed here are text: the shortcuts that collide with editing leave these alone. */
function isEditable(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
}

/**
 * The command a global key event should trigger, or null.
 *
 * Null while the sheet is closed, so the keys keep their ordinary meaning in the
 * conversation behind it; and null inside a text field, where Ctrl+Backspace
 * deletes a word and Alt+Arrow moves the caret. The text fields inside the
 * sheet handle their own Ctrl+Enter. And null outside the panel: the conversation stays usable beside
 * a review, so a key pressed in it means what it means there, and a Ctrl+Enter meant for a button in
 * the chat never accepts an edit. A key with no element behind it (focus on the page) still counts.
 */
export function matchReviewShortcut(e: KeyboardEvent): ReviewSheetCommand | null {
  if (!isReviewSheetOpen()) return null;
  const command = reviewShortcutFor(e);
  if (command === null) return null;
  if (isEditable(e.target)) return null;
  if (e.target instanceof Element && e.target !== document.body && !e.target.closest('[data-review-sheet]')) return null;
  return command;
}

/** Ask the open sheet to do [command]. */
export function dispatchReviewCommand(command: ReviewSheetCommand): void {
  window.dispatchEvent(new CustomEvent<ReviewSheetCommand>(REVIEW_SHEET_COMMAND_EVENT, { detail: command }));
}

/** [command]'s key binding as written on screen. */
export function reviewShortcutLabel(command: ReviewSheetCommand): string {
  const mod = isMac() ? '⌘' : 'Ctrl+';
  const alt = isMac() ? '⌥' : 'Alt+';
  switch (command) {
    case 'accept':
      return `${mod}Enter`;
    case 'reject':
      return `${mod}${isMac() ? '⌫' : 'Backspace'}`;
    case 'next-file':
      return `${alt}↓`;
    case 'previous-file':
      return `${alt}↑`;
  }
}
