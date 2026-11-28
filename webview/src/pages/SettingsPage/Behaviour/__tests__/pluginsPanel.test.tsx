import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import { MessageType, type NativePlugin } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
const settings = vi.hoisted(() => ({ updateSettingWithScope: vi.fn() }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => settings }));

import { PluginsPanel } from '../PluginsPanel';
import { chooseValue } from '@/components/Select/__tests__/choose';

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

const context7: NativePlugin = {
  name: 'context7',
  source: 'app',
  state: 'on',
  version: '4.0.3',
  sha256: 'app-digest',
  skills: ['context7'],
  servers: [{ name: 'context7', id: '00000000-0000-4000-8001-000000000007', online: true, when: [], enabled: true,
    credential: { id: 'apiKey', optional: true, saved: false } }],
  readiness: { state: 'ready', detail: null },
  sourceInfo: { url: 'https://github.com/upstash/context7', commit: '17839096a0efe61b4b8a88cc20a8147784234cfa', license: 'MIT' },
  runtime: { node: null, browser: null, python: null, bin: [] },
};

const contextMode: NativePlugin = {
  name: 'context-mode',
  source: 'app',
  state: 'on',
  version: '2.2.4',
  sha256: 'app-digest',
  servers: [{ name: 'plugin_context-mode_context-mode', id: '00000000-0000-4000-8001-000000000001', online: false, when: [], enabled: true }],
  readiness: { state: 'missing', detail: 'Node.js 24.15.0 or later is not installed on this computer.' },
  runtime: { node: '24.15.0', browser: null, python: null, bin: [] },
};

const ponytail: NativePlugin = {
  name: 'ponytail',
  source: 'app',
  state: 'on',
  version: '5.3.3',
  sha256: 'app-digest',
  readiness: { state: 'ready', detail: null },
  level: 'full',
  levels: ['off', 'lite', 'full', 'ultra'],
};

function list(plugins: NativePlugin[]) {
  return { folder: 'C:\\Users\\someone\\.ai-bridge\\plugins', plugins, notice: null };
}

beforeEach(() => {
  bridge.isConnected = true;
  settings.updateSettingWithScope.mockReset();
  settings.updateSettingWithScope.mockResolvedValue(undefined);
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

  it('says what an app plugin lacks here instead of calling it ready', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_PLUGINS) return list([context7, contextMode]);
      if (type === MessageType.CHECK_NATIVE_PLUGINS) return list([context7, { ...contextMode, readiness: { state: 'ready', detail: null } }]);
      throw new Error(`unexpected ${type}`);
    });
    render(<PluginsPanel />);
    const row = (await screen.findByText(/^context-mode 2\.2\.4/)).closest('li') as HTMLElement;
    expect(within(row).getByText('Missing a requirement')).toHaveAttribute('data-readiness', 'missing');
    expect(within(row).queryByText('Ready')).not.toBeInTheDocument();
    expect(within(row).getByText('Node.js 24.15.0 or later is not installed on this computer.')).toBeInTheDocument();
    expect(within(row).getByText(/Node\.js 24\.15\.0 or later$/)).toBeInTheDocument();
    const theirs = screen.getByText(/^context7 4\.0\.3/).closest('li') as HTMLElement;
    expect(within(theirs).getByText('Ready')).toBeInTheDocument();
    expect(within(theirs).getByText(/upstash\/context7 · 17839096a0ef/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => expect(within(screen.getByText(/^context-mode 2\.2\.4/).closest('li') as HTMLElement)
      .getByText('Ready')).toBeInTheDocument());
  });

  it('saves a plugin key on blur and never shows it', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_PLUGINS) return list([context7]);
      if (type === MessageType.SET_NATIVE_PLUGIN_KEY) return list([{ ...context7, servers: [{ ...context7.servers![0], credential: { id: 'apiKey', optional: true, saved: true } }] }]);
      throw new Error(`unexpected ${type}`);
    });
    render(<PluginsPanel />);
    expect(await screen.findByText('Optional: it works without a key.')).toBeInTheDocument();
    const field = screen.getByLabelText('Key');
    fireEvent.change(field, { target: { value: ' ctx7-test ' } });
    fireEvent.blur(field);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_PLUGIN_KEY, { name: 'context7', id: 'apiKey', value: 'ctx7-test' }));
    await waitFor(() => expect(screen.getByLabelText('Key')).toHaveAttribute('placeholder', 'Saved in the credential store'));
    expect(screen.getByLabelText('Key')).toHaveValue('');
  });

  it('saves Ponytail\'s level to the global file', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_PLUGINS) return list([ponytail]);
      throw new Error(`unexpected ${type}`);
    });
    render(<PluginsPanel />);
    const level = await screen.findByRole('combobox', { name: 'Level' });
    chooseValue(level, 'ultra');
    await waitFor(() => expect(settings.updateSettingWithScope).toHaveBeenCalledWith(
      'ponytailMode', 'ultra', 'global', { throwOnError: true }));
  });
});
