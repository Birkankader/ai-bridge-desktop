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

/** The list item of the plugin with this name. */
function item(name: string) {
  return screen.getByRole('heading', { name }).closest('li') as HTMLElement;
}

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
  it('lists the plugins the app ships apart, in the window\'s language, and offers no delete for them', async () => {
    render(<PluginsPanel />);
    const shipped = await screen.findByRole('group', { name: 'From AI Bridge' });
    const row = within(shipped).getByRole('heading', { name: 'git' }).closest('li') as HTMLElement;
    expect(within(row).getByText('1.0.0')).toBeInTheDocument();
    // The window's own text of the plugin it knows, not the core's English.
    expect(within(row).getByText(/^Git workflows:/)).toBeInTheDocument();
    expect(within(row).queryByText('English description from the core')).not.toBeInTheDocument();
    // Its skills as names under their label.
    expect(within(row).getByText('Skills')).toBeInTheDocument();
    expect(within(row).getByText('git-commit')).toBeInTheDocument();
    expect(within(row).getByText('git-pull-request')).toBeInTheDocument();
    // A plugin's skills reach every agent; the rest of it the built-in agent only.
    expect(screen.getByRole('heading', { name: 'Plugins' })).toBeInTheDocument();
    expect(document.querySelector('[data-applies-to]')).toHaveAttribute('title',
      'Chats on the built-in agent use all of a plugin; chats on other agents use only its skills.');
    expect(within(row).queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
    // The user's own plugin is in a group of its own, keeps its delete and its own description.
    const installed = screen.getByRole('group', { name: 'Installed by you' });
    const theirs = within(installed).getByText('Everything once').closest('li') as HTMLElement;
    expect(within(theirs).getByRole('button', { name: 'Delete' })).toBeInTheDocument();
    expect(within(shipped).queryByText('Everything once')).not.toBeInTheDocument();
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
    await screen.findByRole('heading', { name: 'context-mode' });
    const row = item('context-mode');
    expect(within(row).getByText('Missing a requirement')).toHaveAttribute('data-readiness', 'missing');
    expect(within(row).queryByText('Ready')).not.toBeInTheDocument();
    expect(within(row).getByText('Node.js 24.15.0 or later is not installed on this computer.')).toBeInTheDocument();
    expect(within(row).getByText(/Node\.js 24\.15\.0 or later$/)).toBeInTheDocument();
    const theirs = item('context7');
    expect(within(theirs).getByText('Ready')).toBeInTheDocument();
    expect(within(theirs).getByText(/upstash\/context7 · 17839096a0ef/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => expect(within(item('context-mode')).getByText('Ready')).toBeInTheDocument());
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

  it('says when a plugin\'s hooks run in words, with the tools a list names and each command', async () => {
    const withHooks: NativePlugin = {
      ...mine,
      state: 'on',
      hooks: [
        { event: 'SessionStart', matcher: null, command: 'node start.mjs' },
        { event: 'PreToolUse', matcher: '^(Bash|Read|mcp__.*)$', command: 'node check.mjs' },
        { event: 'PostToolUse', matcher: 'Edit[0-9]+', command: 'node after.mjs' },
      ],
      hooksEnabled: false,
    };
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_PLUGINS) return list([withHooks]);
      if (type === MessageType.ENABLE_NATIVE_PLUGIN_HOOKS) return list([{ ...withHooks, hooksEnabled: true }]);
      throw new Error(`unexpected ${type}`);
    });
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'sample' });
    const row = item('sample');
    expect(within(row).getByText('When a chat starts')).toHaveAttribute('title', 'SessionStart');
    expect(within(row).getByText('node start.mjs')).toBeInTheDocument();
    expect(within(row).getByText('Before a tool runs')).toHaveAttribute('title', 'PreToolUse');
    expect(within(row).getByText('Bash, Read, mcp__.*')).toBeInTheDocument();
    // A matcher that is not a list of names is shown as written.
    expect(within(row).getByText('Edit[0-9]+')).toBeInTheDocument();
    expect(within(row).getByText('They run as you, outside the sandbox.')).toBeInTheDocument();
    fireEvent.click(within(row).getByRole('button', { name: 'Allow these hooks' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.ENABLE_NATIVE_PLUGIN_HOOKS, { name: 'sample', sha256: 'user-digest' }));
    expect(await within(item('sample')).findByText('These hooks are allowed.')).toBeInTheDocument();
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
