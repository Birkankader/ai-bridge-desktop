import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import { MessageType, type NativePlugin } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { PluginsPanel } from '../PluginsPanel';

const git: NativePlugin = {
  name: 'git',
  source: 'app',
  state: 'on',
  version: '1.0.0',
  description: 'English description from the core',
  sha256: 'app-digest',
  commands: [],
  skills: ['git-commit', 'git-pull-request'],
  agents: [],
  hooks: [],
  hooksEnabled: false,
  servers: [],
};

const mine: NativePlugin = {
  name: 'sample',
  source: 'user',
  state: 'off',
  version: '1.2.3',
  description: 'Everything once',
  sha256: 'user-digest',
  commands: ['sample-hello'],
  skills: [],
  agents: [],
  hooks: [],
  hooksEnabled: false,
  servers: [],
};

function list(plugins: NativePlugin[]) {
  return { folder: 'C:\\Users\\someone\\.ai-bridge\\plugins', plugins, notice: null };
}

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_PLUGINS) return list([git, mine]);
    if (type === MessageType.SET_NATIVE_PLUGIN_ENABLED) return list([{ ...git, state: 'off' }, mine]);
    throw new Error(`unexpected ${type}`);
  });
});

describe('the plugins settings', () => {
  it('marks a plugin the app ships, in the window\'s language, and offers no delete for it', async () => {
    render(<PluginsPanel />);
    const badge = await screen.findByText('From AI Bridge');
    const row = badge.closest('li') as HTMLElement;
    expect(within(row).getByText(/^git 1\.0\.0/)).toBeInTheDocument();
    // The window's own text of the plugin it knows, not the core's English.
    expect(within(row).getByText(/^Git workflows:/)).toBeInTheDocument();
    expect(within(row).queryByText('English description from the core')).not.toBeInTheDocument();
    expect(within(row).getByText('git-commit · git-pull-request')).toBeInTheDocument();
    // A plugin's skills reach every agent; the rest of it the built-in agent only.
    expect(screen.getByRole('heading', { name: 'Plugins' })).toBeInTheDocument();
    expect(document.querySelector('[data-applies-to]')).toHaveAttribute('title',
      'Chats on the built-in agent use all of a plugin; chats on other agents use only its skills.');
    expect(within(row).queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
    // The user's own plugin keeps its delete and its own description.
    const theirs = screen.getByText('Everything once').closest('li') as HTMLElement;
    expect(within(theirs).getByRole('button', { name: 'Delete' })).toBeInTheDocument();
    expect(within(theirs).queryByText('From AI Bridge')).not.toBeInTheDocument();
  });

  it('turns a plugin the app ships off with its switch', async () => {
    render(<PluginsPanel />);
    const toggle = await screen.findByRole('switch', { name: 'git' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_PLUGIN_ENABLED, { name: 'git', enabled: false, sha256: 'app-digest' }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'git' })).toHaveAttribute('aria-checked', 'false'));
  });
});
