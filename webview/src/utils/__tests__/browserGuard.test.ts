import { describe, expect, it } from 'vitest';
import { blocksBrowserDefault, isBrowserShortcut, isBrowserZoomKey, isTerminalTarget } from '../browserGuard';

function key(name: string, modifiers: { ctrl?: boolean; shift?: boolean; meta?: boolean } = {}) {
  return {
    key: name,
    code: name,
    ctrlKey: modifiers.ctrl ?? false,
    shiftKey: modifiers.shift ?? false,
    metaKey: modifiers.meta ?? false,
  };
}

describe('browser shortcuts the app keeps from the webview', () => {
  it('blocks the browser function keys', () => {
    for (const name of ['F3', 'F5', 'F7']) {
      expect(isBrowserShortcut(key(name))).toBe(true);
    }
    expect(isBrowserShortcut(key('F11'))).toBe(false);
  });

  it('blocks reload, view source, find, save, history, downloads and open', () => {
    for (const name of ['r', 'u', 'g', 'j', 'h', 'o', 's', 'f']) {
      expect(isBrowserShortcut(key(name, { ctrl: true }))).toBe(true);
      expect(isBrowserShortcut(key(name.toUpperCase(), { ctrl: true }))).toBe(true);
    }
  });

  it('blocks the shifted DevTools and inspect combinations', () => {
    for (const name of ['i', 'j', 'c', 'r', 's']) {
      expect(isBrowserShortcut(key(name, { ctrl: true, shift: true }))).toBe(true);
    }
  });

  it('leaves the editing keys and the app shortcuts alone', () => {
    for (const name of ['a', 'c', 'v', 'x', 'z']) {
      expect(isBrowserShortcut(key(name, { ctrl: true }))).toBe(false);
    }
    // The app binds Ctrl+P / Ctrl+Shift+P to the composer panels, Ctrl+N to a
    // new chat and Ctrl+, to settings.
    for (const name of ['p', 'n', ',']) {
      expect(isBrowserShortcut(key(name, { ctrl: true }))).toBe(false);
      expect(isBrowserShortcut(key(name, { ctrl: true, shift: true }))).toBe(false);
    }
    // A plain letter, and the browser's own unmodified Backspace, are the page's.
    expect(isBrowserShortcut(key('a'))).toBe(false);
    expect(isBrowserShortcut(key('Backspace'))).toBe(false);
  });

  it('treats Command as the primary modifier too', () => {
    expect(isBrowserShortcut(key('r', { meta: true }))).toBe(true);
    expect(isBrowserShortcut(key('c', { meta: true }))).toBe(false);
  });

  it('blocks the browser zoom keys, leaving the app to do its own zoom', () => {
    for (const name of ['+', '=', '-', '_', '0']) {
      expect(isBrowserZoomKey(key(name, { ctrl: true }))).toBe(true);
    }
    expect(isBrowserZoomKey({ key: 'NumpadAdd', code: 'NumpadAdd', ctrlKey: true, metaKey: false })).toBe(true);
    expect(isBrowserZoomKey(key('0'))).toBe(false);
    expect(blocksBrowserDefault(key('r', { ctrl: true }))).toBe(true);
    expect(blocksBrowserDefault(key('c', { ctrl: true }))).toBe(false);
  });

  it('lets the terminal panel own its keys, Ctrl+Shift+C/V included', () => {
    const panel = document.createElement('div');
    panel.dataset.terminalPanel = '';
    const inside = document.createElement('textarea');
    panel.appendChild(inside);
    document.body.appendChild(panel);
    try {
      // Ctrl+Shift+C is DevTools to the browser and copy to the terminal.
      expect(isTerminalTarget(inside)).toBe(true);
      expect(isTerminalTarget(document.body)).toBe(false);
      expect(isTerminalTarget(null)).toBe(false);
    } finally {
      panel.remove();
    }
  });
});
