import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { Route } from '@/router';
import { FIXED_SHORTCUTS, setShortcutOverrides, shortcutMatches } from '@/shortcuts/registry';
import { SettingKey } from '@/types/settings';
import { OPEN_SETTINGS_EVENT, type OpenSettingsDetail } from '@/utils/openSettingsAt';

const context = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  updateSettingWithScope: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => context }));

/** Voice control as the core has it: null before it answered. */
const voice = vi.hoisted(() => ({ here: false, shortcut: null as string | null }));
vi.mock('@/pages/VoiceControlPage/openVoiceControl', () => ({ hasVoiceControl: () => voice.here }));
vi.mock('@/pages/VoiceControlPage/useVoiceSettings', () => ({
  useVoiceSettings: () => ({ data: voice.shortcut === null ? undefined : { config: { shortcut: voice.shortcut } } }),
}));

import { ShortcutsPanel } from '../ShortcutsPanel';

const press = (init: KeyboardEventInit) => {
  act(() => {
    window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
  });
};

const rebindButton = (name: string) => screen.getByRole('button', { name: new RegExp(`^Change the key for ${name}`) });

/** The setting a click asks the app to open. */
const openedBy = (button: HTMLElement) => {
  const opened: OpenSettingsDetail[] = [];
  const listen = (event: Event) => { opened.push((event as CustomEvent<OpenSettingsDetail>).detail); };
  window.addEventListener(OPEN_SETTINGS_EVENT, listen);
  fireEvent.click(button);
  window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
  return opened;
};

beforeEach(() => {
  voice.here = false;
  voice.shortcut = null;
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
    expect(screen.getByRole('alert')).toHaveTextContent('Show or hide the sidebar');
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

  it('offers Reset only where a key differs from its default, and Reset all only while one does', () => {
    const { rerender } = render(<ShortcutsPanel />);
    expect(screen.queryByRole('button', { name: /^Reset/ })).toBeNull();
    // The default itself, written by hand, is no difference.
    context.settings = { [SettingKey.SHORTCUTS]: { 'new-chat': 'Mod+N' } };
    rerender(<ShortcutsPanel />);
    expect(screen.queryByRole('button', { name: /^Reset/ })).toBeNull();
    context.settings = { [SettingKey.SHORTCUTS]: { 'new-chat': 'Mod+I' } };
    rerender(<ShortcutsPanel />);
    expect(screen.getAllByRole('button', { name: /^Reset/ }).map(button => button.getAttribute('aria-label') ?? button.textContent))
      .toEqual(['Reset all', 'Reset New chat']);
  });

  it('leaves the focus on a key when the Reset under it goes', () => {
    context.settings = { [SettingKey.SHORTCUTS]: { 'command-palette': 'Mod+Shift+Y', 'new-chat': 'Mod+I' } };
    render(<ShortcutsPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'Reset New chat' }));
    expect(rebindButton('New chat')).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Reset all' }));
    expect(rebindButton('Command palette')).toHaveFocus();
  });

  it('shows the send key as it is now, with the way to its setting', () => {
    const { rerender } = render(<ShortcutsPanel />);
    const change = () => rebindButton('Send the message');
    expect(change()).toHaveAccessibleName('Change the key for Send the message, now Enter');
    expect(change().closest('li')).toHaveTextContent('Send the messageEnterChange');
    context.settings = { [SettingKey.USE_CTRL_ENTER_TO_SEND]: true };
    rerender(<ShortcutsPanel />);
    expect(change().closest('li')).toHaveTextContent('Send the messageCtrl+EnterChange');
    expect(openedBy(change())).toEqual([{ route: Route.SETTINGS_CHAT, settingId: 'send-key' }]);
    expect(rebindButton('New chat')).toHaveTextContent('Ctrl+N');
  });

  it('shows the key the core has for voice control, where there is voice control', () => {
    const { rerender } = render(<ShortcutsPanel />);
    expect(screen.queryByText('Voice control')).toBeNull();
    voice.here = true;
    rerender(<ShortcutsPanel />);
    const change = () => rebindButton('Voice control');
    // Before the core answered the row has its place, and the way to the setting.
    expect(change().closest('li')).toHaveTextContent('Voice control…Change');
    voice.shortcut = 'Ctrl+Alt+J';
    rerender(<ShortcutsPanel />);
    expect(change().closest('li')).toHaveTextContent('Voice controlCtrl+Alt+JChange');
    expect(openedBy(change())).toEqual([{ route: Route.SETTINGS_VOICE, settingId: 'voice-shortcut' }]);
    // Taken away on its own page.
    voice.shortcut = '';
    rerender(<ShortcutsPanel />);
    expect(change().closest('li')).toHaveTextContent('Voice controlNoneChange');
    // Both can be changed, so neither is a fixed key that no action may take.
    const fixed = FIXED_SHORTCUTS.flatMap(({ combos }) => combos);
    for (const key of ['Enter', 'Mod+Alt+J']) expect(fixed).not.toContain(key);
  });

  it('will not reset to a default another action has since taken', () => {
    context.settings = { [SettingKey.SHORTCUTS]: { 'new-chat': 'Mod+I', 'toggle-rail': 'Mod+N' } };
    render(<ShortcutsPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'Reset New chat' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Show or hide the sidebar');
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
