import { describe, expect, it } from 'vitest';
import { isNewChatShortcut, isNewWindowShortcut, isSearchShortcut } from '../railState';

const key = (init: KeyboardEventInit) => new KeyboardEvent('keydown', init);

describe('the shell key bindings', () => {
  it('Ctrl/Cmd+N is a new chat, Ctrl/Cmd+Shift+N a new window, and neither is the other', () => {
    expect(isNewChatShortcut(key({ key: 'n', ctrlKey: true }))).toBe(true);
    expect(isNewChatShortcut(key({ key: 'n', metaKey: true }))).toBe(true);
    expect(isNewChatShortcut(key({ key: 'N', ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(isNewChatShortcut(key({ key: 'n' }))).toBe(false);

    expect(isNewWindowShortcut(key({ key: 'N', ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isNewWindowShortcut(key({ key: 'n', ctrlKey: true }))).toBe(false);
  });

  it('Ctrl/Cmd+Shift+K is the chat search, and only that: Ctrl/Cmd+K is the command palette', () => {
    expect(isSearchShortcut(key({ key: 'K', ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isSearchShortcut(key({ key: 'k', metaKey: true, shiftKey: true }))).toBe(true);
    expect(isSearchShortcut(key({ key: 'k', ctrlKey: true }))).toBe(false);
    expect(isSearchShortcut(key({ key: 'k', ctrlKey: true, shiftKey: true, altKey: true }))).toBe(false);
    expect(isSearchShortcut(key({ key: 'k' }))).toBe(false);
  });
});
