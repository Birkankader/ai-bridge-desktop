import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';
import { Dialog } from '@/components/Dialog';
import {
  composerPanelShortcutFor,
  composerPanelShortcutLabel,
  isCommandPanelShortcut,
  isMentionPanelShortcut,
  requestComposerPanel,
  takeComposerPanelRequest,
} from '../composerPanelRequest';

afterEach(cleanup);

function key(init: KeyboardEventInit): KeyboardEvent {
  return new KeyboardEvent('keydown', init);
}

describe('the composer panel shortcuts', () => {
  it('binds Ctrl/Cmd+P to the file picker and Ctrl/Cmd+Shift+P to the commands', () => {
    expect(isMentionPanelShortcut(key({ key: 'p', ctrlKey: true }))).toBe(true);
    expect(isMentionPanelShortcut(key({ key: 'P', metaKey: true }))).toBe(true);
    expect(isMentionPanelShortcut(key({ key: 'p', ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(isCommandPanelShortcut(key({ key: 'p', ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isCommandPanelShortcut(key({ key: 'p', ctrlKey: true }))).toBe(false);
    expect(isMentionPanelShortcut(key({ key: 'p' }))).toBe(false);
    expect(composerPanelShortcutFor(key({ key: 'p', ctrlKey: true, shiftKey: true }))).toBe('slash');
    expect(composerPanelShortcutFor(key({ key: 'p', ctrlKey: true }))).toBe('mention');
    expect(composerPanelShortcutFor(key({ key: 'k', ctrlKey: true }))).toBeNull();
  });

  it('does not fire inside a dialog', () => {
    const view = render(<Dialog label="Answer something" onClose={vi.fn()}><p>body</p></Dialog>);
    expect(composerPanelShortcutFor(key({ key: 'p', ctrlKey: true }))).toBeNull();
    expect(composerPanelShortcutFor(key({ key: 'p', ctrlKey: true, shiftKey: true }))).toBeNull();
    view.unmount();
    expect(composerPanelShortcutFor(key({ key: 'p', ctrlKey: true }))).toBe('mention');
  });

  it('writes the binding where shortcuts are listed', () => {
    expect(composerPanelShortcutLabel('mention')).toMatch(/P$/);
    expect(composerPanelShortcutLabel('slash')).toMatch(/Shift\+P$/);
  });

  it('leaves the request for the composer to take once', () => {
    requestComposerPanel('slash');
    expect(takeComposerPanelRequest()).toBe('slash');
    expect(takeComposerPanelRequest()).toBeNull();
  });
});
