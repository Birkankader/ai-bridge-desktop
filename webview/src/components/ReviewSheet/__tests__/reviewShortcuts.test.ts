/**
 * The sheet's keys must not take over the keyboard while it is closed, nor
 * inside a text field.
 */
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { REVIEW_SHEET_COMMANDS, REVIEW_SHEET_COMMAND_EVENT, dispatchReviewCommand, matchReviewShortcut, reviewShortcutFor } from '../reviewShortcuts';
import { openProposal, resetReviewSheet } from '../reviewSheetStore';

const key = (init: KeyboardEventInit, target?: HTMLElement) => {
  const event = new KeyboardEvent('keydown', { bubbles: true, ...init });
  if (target) Object.defineProperty(event, 'target', { value: target });
  return event;
};

beforeEach(() => resetReviewSheet());

describe('reviewShortcutFor', () => {
  it.each([
    [{ key: 'Enter', ctrlKey: true }, 'accept'],
    [{ key: 'Enter', metaKey: true }, 'accept'],
    [{ key: 'Backspace', ctrlKey: true }, 'reject'],
    [{ key: 'ArrowDown', altKey: true }, 'next-file'],
    [{ key: 'ArrowUp', altKey: true }, 'previous-file'],
  ])('reads %j as %s', (init, command) => {
    expect(reviewShortcutFor(key(init))).toBe(command);
  });

  it.each([
    { key: 'Enter' },
    { key: 'Enter', ctrlKey: true, shiftKey: true },
    { key: 'ArrowDown' },
    { key: 'ArrowDown', altKey: true, ctrlKey: true },
    { key: 'a', ctrlKey: true },
  ])('ignores %j', (init) => {
    expect(reviewShortcutFor(key(init))).toBeNull();
  });
});

describe('matchReviewShortcut', () => {
  it('matches nothing while the sheet is closed, so the keys keep their meaning', () => {
    expect(matchReviewShortcut(key({ key: 'Enter', ctrlKey: true }))).toBeNull();
  });

  it('matches once the sheet is open', () => {
    openProposal('toolu_1');

    expect(matchReviewShortcut(key({ key: 'Enter', ctrlKey: true }))).toBe('accept');
  });

  it.each(['textarea', 'input'])('leaves a %s alone: there the keys edit text', (tag) => {
    openProposal('toolu_1');
    const field = document.createElement(tag);

    expect(matchReviewShortcut(key({ key: 'Backspace', ctrlKey: true }, field))).toBeNull();
  });
});

describe('matchReviewShortcut beside the conversation', () => {
  it('leaves a key pressed in the conversation to the conversation', () => {
    openProposal('toolu_1');
    const button = document.createElement('button');
    document.body.appendChild(button);

    expect(matchReviewShortcut(key({ key: 'Enter', ctrlKey: true }, button))).toBeNull();
    button.remove();
  });

  it('takes a key pressed in the panel, and one with focus on the page', () => {
    openProposal('toolu_1');
    const panel = document.createElement('aside');
    panel.setAttribute('data-review-sheet', '');
    const button = document.createElement('button');
    panel.appendChild(button);
    document.body.appendChild(panel);

    expect(matchReviewShortcut(key({ key: 'Enter', ctrlKey: true }, button))).toBe('accept');
    expect(matchReviewShortcut(key({ key: 'Enter', ctrlKey: true }, document.body))).toBe('accept');
    panel.remove();
  });
});

describe('dispatchReviewCommand', () => {
  it('reaches the sheet as one window event carrying the command', () => {
    const seen = vi.fn();
    const listener = (e: Event) => seen((e as CustomEvent).detail);
    window.addEventListener(REVIEW_SHEET_COMMAND_EVENT, listener);

    dispatchReviewCommand('next-file');
    window.removeEventListener(REVIEW_SHEET_COMMAND_EVENT, listener);

    expect(seen).toHaveBeenCalledWith('next-file');
  });

  it('binds every command it dispatches', () => {
    expect([...REVIEW_SHEET_COMMANDS].sort()).toEqual(['accept', 'next-file', 'previous-file', 'reject']);
  });
});
