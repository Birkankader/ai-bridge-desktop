import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { setShortcutOverrides, shortcutMatches } from '@/shortcuts/registry';
import { SettingKey } from '@/types/settings';

const context = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  updateSettingWithScope: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => context }));

import { ShortcutsPanel } from '../ShortcutsPanel';

const press = (init: KeyboardEventInit) => {
  act(() => {
    window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
  });
};

const rebindButton = (name: string) => screen.getByRole('button', { name: new RegExp(`^Change the key for ${name}`) });

beforeEach(() => {
  context.settings = {};
  context.updateSettingWithScope.mockReset();
  context.updateSettingWithScope.mockResolvedValue(undefined);
});

afterEach(() => {
  setShortcutOverrides({});
});

describe('the keyboard shortcuts settings', () => {
  it('lists every key with its binding, and the fixed ones with no way to change them', () => {
    render(<ShortcutsPanel />);
    expect(rebindButton('New chat')).toHaveTextContent('Ctrl+N');
    expect(rebindButton('Command palette')).toHaveTextContent('Ctrl+K');
    expect(screen.getByText('Find next or previous in the chat')).toBeInTheDocument();
    expect(screen.getByText('F3')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Find next/ })).toBeNull();
  });

  it('stores a new key under the global scope, and stores nothing for a key back on its default', async () => {
    render(<ShortcutsPanel />);
    fireEvent.click(rebindButton('New chat'));
    expect(rebindButton('New chat')).toHaveTextContent('Press the keys');
    press({ key: 'i', ctrlKey: true });
    await waitFor(() => expect(context.updateSettingWithScope).toHaveBeenCalledTimes(1));
    expect(context.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.SHORTCUTS, { 'new-chat': 'Mod+I' }, 'global', { throwOnError: true });
    await waitFor(() => expect(rebindButton('New chat')).toHaveTextContent('Ctrl+N'));
  });

  it('refuses a key another action holds, names that action, saves nothing and keeps waiting', () => {
    render(<ShortcutsPanel />);
    fireEvent.click(rebindButton('New chat'));
    press({ key: 'b', ctrlKey: true });
    expect(screen.getByRole('alert')).toHaveTextContent('Show or hide the session rail');
    expect(context.updateSettingWithScope).not.toHaveBeenCalled();
    expect(rebindButton('New chat')).toHaveTextContent('Press the keys');
  });

  it('refuses a plain letter, a fixed key and an editing key', () => {
    render(<ShortcutsPanel />);
    fireEvent.click(rebindButton('New chat'));
    press({ key: 'j' });
    expect(screen.getByRole('alert')).toHaveTextContent('Ctrl, Cmd or Alt');
    press({ key: 'Enter', ctrlKey: true });
    expect(screen.getByRole('alert')).toHaveTextContent('Accept');
    press({ key: 'c', ctrlKey: true });
    expect(screen.getByRole('alert')).toHaveTextContent('text');
    expect(context.updateSettingWithScope).not.toHaveBeenCalled();
  });

  it('Escape cancels, a lone modifier waits, and no key runs its action while waiting', () => {
    const appKey = vi.fn((e: KeyboardEvent) => shortcutMatches('new-chat', e));
    window.addEventListener('keydown', appKey);
    render(<ShortcutsPanel />);
    fireEvent.click(rebindButton('New chat'));
    press({ key: 'Control', ctrlKey: true });
    expect(rebindButton('New chat')).toHaveTextContent('Press the keys');
    press({ key: 'Escape' });
    expect(rebindButton('New chat')).toHaveTextContent('Ctrl+N');
    expect(context.updateSettingWithScope).not.toHaveBeenCalled();
    // The panel's listener stopped both presses before the app's.
    expect(appKey).not.toHaveBeenCalled();
    window.removeEventListener('keydown', appKey);
    expect(shortcutMatches('new-chat', new KeyboardEvent('keydown', { key: 'n', ctrlKey: true }))).toBe(true);
  });

  it('resets one key and all of them', async () => {
    context.settings = { [SettingKey.SHORTCUTS]: { 'new-chat': 'Mod+I', 'toggle-rail': 'Mod+Shift+O' } };
    render(<ShortcutsPanel />);
    expect(rebindButton('New chat')).toHaveTextContent('Ctrl+I');
    fireEvent.click(screen.getByRole('button', { name: 'Reset New chat' }));
    await waitFor(() => expect(context.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.SHORTCUTS, { 'toggle-rail': 'Mod+Shift+O' }, 'global', { throwOnError: true }));
    fireEvent.click(screen.getByRole('button', { name: 'Reset all' }));
    await waitFor(() => expect(context.updateSettingWithScope).toHaveBeenLastCalledWith(SettingKey.SHORTCUTS, {}, 'global', { throwOnError: true }));
  });

  it('will not reset to a default another action has since taken', () => {
    context.settings = { [SettingKey.SHORTCUTS]: { 'new-chat': 'Mod+I', 'toggle-rail': 'Mod+N' } };
    render(<ShortcutsPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'Reset New chat' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Show or hide the session rail');
    expect(context.updateSettingWithScope).not.toHaveBeenCalled();
  });

  it('shows why a save failed', async () => {
    context.updateSettingWithScope.mockRejectedValue(new Error('disk full'));
    render(<ShortcutsPanel />);
    fireEvent.click(rebindButton('New chat'));
    press({ key: 'i', ctrlKey: true });
    expect(await screen.findByRole('alert')).toHaveTextContent('disk full');
  });
});
