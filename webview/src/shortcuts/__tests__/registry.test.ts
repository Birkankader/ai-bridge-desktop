import { afterEach, describe, expect, it } from 'vitest';
import {
  SHORTCUTS,
  comboFromEvent,
  comboLabel,
  isDefaultCombo,
  setShortcutCapturing,
  setShortcutOverrides,
  shortcutAria,
  shortcutCombo,
  shortcutLabel,
  shortcutMatches,
  validateRebind,
} from '../registry';

const key = (init: KeyboardEventInit) => new KeyboardEvent('keydown', init);

afterEach(() => {
  setShortcutOverrides({});
  setShortcutCapturing(false);
});

describe('matching a key', () => {
  it('answers to Ctrl or Cmd, and to exactly the modifiers it names', () => {
    expect(shortcutMatches('new-chat', key({ key: 'n', ctrlKey: true }))).toBe(true);
    expect(shortcutMatches('new-chat', key({ key: 'N', metaKey: true }))).toBe(true);
    expect(shortcutMatches('new-chat', key({ key: 'n' }))).toBe(false);
    expect(shortcutMatches('new-chat', key({ key: 'N', ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(shortcutMatches('new-chat', key({ key: 'n', ctrlKey: true, altKey: true }))).toBe(false);
    expect(shortcutMatches('new-window', key({ key: 'N', ctrlKey: true, shiftKey: true }))).toBe(true);
  });

  it('reads a shifted character as the key it is on', () => {
    expect(shortcutMatches('rotate-model', key({ key: '>', ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(shortcutMatches('rotate-model', key({ key: '.', ctrlKey: true, shiftKey: true }))).toBe(true);
  });

  it('finds the backtick key by where it is on a layout that puts something else there', () => {
    expect(shortcutMatches('toggle-terminal', key({ key: '`', ctrlKey: true }))).toBe(true);
    expect(shortcutMatches('toggle-terminal', key({ key: '"', code: 'Backquote', ctrlKey: true }))).toBe(true);
  });

  it('finds a letter by its place on a layout with no latin letters, and never on one that has them', () => {
    expect(shortcutMatches('new-chat', key({ key: 'т', code: 'KeyN', ctrlKey: true }))).toBe(true);
    // Dvorak's X is on the key QWERTY calls B: this is cut, not the rail.
    expect(shortcutMatches('toggle-rail', key({ key: 'x', code: 'KeyB', ctrlKey: true }))).toBe(false);
  });

  it('names a key that is not a character by its own name', () => {
    expect(shortcutMatches('next-chat', key({ key: 'PageDown', ctrlKey: true }))).toBe(true);
    expect(shortcutMatches('previous-chat', key({ key: 'PageDown', ctrlKey: true }))).toBe(false);
    expect(shortcutMatches('focus-composer', key({ key: 'l', ctrlKey: true }))).toBe(true);
  });

  it('never answers AltGr typing a character or an input method composing one', () => {
    const altGr = key({ key: 'k', ctrlKey: true, altKey: true });
    Object.defineProperty(altGr, 'getModifierState', { value: (name: string) => name === 'AltGraph' });
    setShortcutOverrides({ 'new-chat': 'Mod+Alt+K' });
    expect(shortcutMatches('new-chat', altGr)).toBe(false);
    expect(comboFromEvent(altGr)).toBeNull();
    expect(shortcutMatches('command-palette', key({ key: 'k', ctrlKey: true, isComposing: true }))).toBe(false);
  });
});

describe('rebinding', () => {
  it('moves the binding, frees the old key and changes what is written on screen', () => {
    expect(shortcutMatches('command-palette', key({ key: 'k', ctrlKey: true }))).toBe(true);
    setShortcutOverrides({ 'command-palette': 'Mod+I' });
    expect(shortcutMatches('command-palette', key({ key: 'k', ctrlKey: true }))).toBe(false);
    expect(shortcutMatches('command-palette', key({ key: 'i', ctrlKey: true }))).toBe(true);
    expect(shortcutLabel('command-palette')).toBe('Ctrl+I');
    expect(isDefaultCombo('command-palette')).toBe(false);
    setShortcutOverrides({});
    expect(shortcutCombo('command-palette')).toBe('Mod+K');
    expect(isDefaultCombo('command-palette')).toBe(true);
  });

  it('refuses a key another action holds, and names it', () => {
    expect(validateRebind('new-chat', 'Mod+B', {})).toEqual({ ok: false, reason: 'in-use', other: 'toggle-rail' });
    expect(validateRebind('new-chat', 'Mod+J', { 'toggle-rail': 'Mod+J' })).toEqual({ ok: false, reason: 'in-use', other: 'toggle-rail' });
    // The key an action gave up is free.
    expect(validateRebind('new-chat', 'Mod+B', { 'toggle-rail': 'Mod+J' })).toEqual({ ok: true });
    // An action does not conflict with itself.
    expect(validateRebind('new-chat', 'Mod+N', {})).toEqual({ ok: true });
  });

  it('refuses a key with a fixed meaning, the editing keys, and a key that would fire while typing', () => {
    expect(validateRebind('new-chat', 'Mod+Enter', {})).toEqual({ ok: false, reason: 'fixed', other: 'review-accept' });
    expect(validateRebind('new-chat', 'Mod+0', {})).toEqual({ ok: false, reason: 'fixed', other: 'zoom' });
    // Alt+Enter stops the running reply and sends: the composer owns it, so no action can take it.
    expect(validateRebind('new-chat', 'Alt+Enter', {})).toEqual({ ok: false, reason: 'fixed', other: 'interrupt-send' });
    expect(validateRebind('new-chat', 'Mod+C', {})).toEqual({ ok: false, reason: 'reserved' });
    expect(validateRebind('new-chat', 'K', {})).toEqual({ ok: false, reason: 'needs-modifier' });
    expect(validateRebind('new-chat', 'Shift+K', {})).toEqual({ ok: false, reason: 'needs-modifier' });
    expect(validateRebind('new-chat', 'F2', {})).toEqual({ ok: true });
    expect(validateRebind('new-chat', 'Alt+J', {})).toEqual({ ok: true });
  });

  it('every default is valid and none collides with another or with a fixed key', () => {
    for (const { id, combo } of SHORTCUTS) {
      expect(validateRebind(id, combo, {}), `${id} ${combo}`).toEqual({ ok: true });
    }
  });

  it('leaves out what a hand-edited file gets wrong and keeps the default there', () => {
    setShortcutOverrides({
      nonsense: 'Mod+J',
      'new-chat': 'Mod+C',
      'new-window': 'Mod+B',
      'toggle-rail': 7,
      'search-chats': 'Mod+Shift+J',
    });
    expect(shortcutCombo('new-chat')).toBe('Mod+N');
    expect(shortcutCombo('new-window')).toBe('Mod+Shift+N');
    expect(shortcutCombo('toggle-rail')).toBe('Mod+B');
    expect(shortcutCombo('search-chats')).toBe('Mod+Shift+J');
    setShortcutOverrides(null);
    expect(shortcutCombo('search-chats')).toBe('Mod+Shift+K');
  });

  it('answers to nothing while Settings waits for the new keys', () => {
    setShortcutCapturing(true);
    expect(shortcutMatches('new-chat', key({ key: 'n', ctrlKey: true }))).toBe(false);
    setShortcutCapturing(false);
    expect(shortcutMatches('new-chat', key({ key: 'n', ctrlKey: true }))).toBe(true);
  });
});

describe('reading a pressed key and writing a binding', () => {
  it('reads a combination in the one written form', () => {
    expect(comboFromEvent(key({ key: 'k', ctrlKey: true, shiftKey: true }))).toBe('Mod+Shift+K');
    expect(comboFromEvent(key({ key: 'K', metaKey: true, altKey: true }))).toBe('Mod+Alt+K');
    expect(comboFromEvent(key({ key: '>', code: 'Period', ctrlKey: true, shiftKey: true }))).toBe('Mod+Shift+.');
    expect(comboFromEvent(key({ key: 'F2' }))).toBe('F2');
    expect(comboFromEvent(key({ key: 'ArrowDown', altKey: true }))).toBe('Alt+ArrowDown');
    expect(comboFromEvent(key({ key: ' ', ctrlKey: true }))).toBe('Mod+Space');
  });

  it('waits while only a modifier is held', () => {
    expect(comboFromEvent(key({ key: 'Control', ctrlKey: true }))).toBeNull();
    expect(comboFromEvent(key({ key: 'Shift', shiftKey: true }))).toBeNull();
  });

  it('writes the plus key as a key', () => {
    expect(comboLabel('Mod++')).toBe('Ctrl++');
  });

  it('writes an arrow key as its arrow', () => {
    expect(comboLabel('Alt+ArrowDown')).toBe('Alt+↓');
  });

  it('gives assistive technology both keys Mod stands for', () => {
    expect(shortcutAria('search-chats')).toBe('Control+Shift+K Meta+Shift+K');
  });
});
