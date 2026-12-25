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

const github: NativePlugin = {
  name: 'github',
  source: 'app',
  state: 'on',
  sha256: 'app-digest',
  servers: [{ name: 'github', id: '00000000-0000-4000-8001-000000000009', online: true, when: [], enabled: true,
    credential: { id: 'token', optional: false, saved: false } }],
  readiness: { state: 'waiting', detail: 'github waits for its key: add it below.' },
};

const serena: NativePlugin = {
  name: 'serena',
  source: 'app',
  state: 'on',
  sha256: 'app-digest',
  servers: [{ name: 'serena', id: '00000000-0000-4000-8001-000000000004', online: false, when: ['pom.xml'], enabled: true }],
  readiness: { state: 'ready', detail: null },
  runtime: { node: null, browser: null, python: { package: 'serena-agent', version: '2.1.0' }, bin: [] },
};

const contextMode: NativePlugin = {
  name: 'context-mode',
  source: 'app',
  state: 'on',
  version: '2.2.4',
  sha256: 'app-digest',
  skills: ['context-mode-doctor', 'context-mode-stats'],
  hooks: [
    { event: 'SessionStart', matcher: null, command: 'node start.mjs' },
    { event: 'PreToolUse', matcher: '*', command: 'node check.mjs' },
  ],
  hooksEnabled: true,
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

/** A plugin of the user's with one of everything. */
const theirs: NativePlugin = {
  ...mine,
  skills: ['sample-review'],
  hooks: [{ event: 'PreToolUse', matcher: null, command: 'node check.mjs' }],
  servers: [{ name: 'tools', config: { command: 'C:\\tools\\server.exe' }, enabled: false }],
};

/** The list item of the plugin with this name. */
function item(name: string) {
  return screen.getByRole('heading', { name }).closest('li') as HTMLElement;
}

/** The line that holds what the plugin of this name keeps out of sight. */
function line(name: string) {
  return within(item(name)).getByRole('button', { name: new RegExp(`^${name}: `) });
}

/** The core's answer to the list and to each named message. */
function answer(plugins: NativePlugin[], more: Partial<Record<MessageType, NativePlugin[]>> = {}) {
  bridge.send.mockImplementation(async (type: MessageType) => {
    if (type === MessageType.GET_NATIVE_PLUGINS) return list(plugins);
    if (more[type]) return list(more[type]);
    throw new Error(`unexpected ${type}`);
  });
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
    // Its skills as names under their label, once its line is opened.
    expect(within(row).queryByText('git-commit')).not.toBeInTheDocument();
    fireEvent.click(line('git'));
    expect(within(row).getByText('Skills')).toBeInTheDocument();
    expect(within(row).getByText('git-commit')).toBeInTheDocument();
    expect(within(row).getByText('git-pull-request')).toBeInTheDocument();
    // A plugin's skills reach every agent; the rest of it the built-in agent only.
    expect(screen.getByRole('heading', { name: 'Plugins' })).toBeInTheDocument();
    expect(document.querySelector('[data-applies-to]')).toHaveAttribute('title',
      'Chats on the built-in agent use all of a plugin; chats on other agents use only its skills.');
    expect(within(row).queryByRole('button', { name: /^Delete/ })).not.toBeInTheDocument();
    // The user's own plugin is in a group of its own, keeps its delete and its own description.
    const installed = screen.getByRole('group', { name: 'Installed by you' });
    const installedRow = within(installed).getByText('Everything once').closest('li') as HTMLElement;
    expect(within(installedRow).getByRole('button', { name: 'Delete: sample' })).toBeInTheDocument();
    expect(within(shipped).queryByText('Everything once')).not.toBeInTheDocument();
  });

  it('keeps what a plugin holds behind one closed line that counts it', async () => {
    answer([contextMode, context7, ponytail]);
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'context-mode' });
    expect(line('context-mode')).toHaveTextContent('2 skills · 2 hooks · 1 MCP server');
    expect(line('context7')).toHaveTextContent('1 skill · 1 MCP server · key optional');
    expect(line('ponytail')).toHaveTextContent('Level: Full');
    const row = item('context-mode');
    // What needs the reader is not behind it.
    expect(within(row).getByText('Node.js 24.15.0 or later is not installed on this computer.')).toBeInTheDocument();
    expect(within(row).queryByText('node start.mjs')).not.toBeInTheDocument();
    expect(line('context-mode')).toHaveAttribute('aria-expanded', 'false');

    fireEvent.click(line('context-mode'));
    expect(line('context-mode')).toHaveAttribute('aria-expanded', 'true');
    expect(within(row).getByText('context-mode-doctor')).toBeInTheDocument();
    expect(within(row).getByText('node start.mjs')).toBeInTheDocument();
    expect(within(row).getByText('plugin_context-mode_context-mode')).toBeInTheDocument();
    // Only its own.
    expect(within(item('context7')).queryByText('Source')).not.toBeInTheDocument();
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
    answer([context7, contextMode], {
      [MessageType.CHECK_NATIVE_PLUGINS]: [context7, { ...contextMode, readiness: { state: 'ready', detail: null } }],
    });
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'context-mode' });
    const row = item('context-mode');
    expect(within(row).getByText('Missing a requirement')).toHaveAttribute('data-readiness', 'missing');
    expect(within(row).queryByText('Ready')).not.toBeInTheDocument();
    expect(within(row).getByText('Node.js 24.15.0 or later is not installed on this computer.')).toBeInTheDocument();
    fireEvent.click(line('context-mode'));
    expect(within(row).getByText(/Node\.js 24\.15\.0 or later$/)).toBeInTheDocument();
    const working = item('context7');
    expect(within(working).getByText('Ready')).toBeInTheDocument();
    fireEvent.click(line('context7'));
    expect(within(working).getByText(/upstash\/context7 · 17839096a0ef/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => expect(within(item('context-mode')).getByText('Ready')).toBeInTheDocument());
  });

  it('saves a plugin key on blur and never shows it', async () => {
    answer([context7], {
      [MessageType.SET_NATIVE_PLUGIN_KEY]: [{ ...context7, servers: [{ ...context7.servers![0], credential: { id: 'apiKey', optional: true, saved: true } }] }],
    });
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'context7' });
    fireEvent.click(line('context7'));
    expect(screen.getByText('Optional: it works without a key.')).toBeInTheDocument();
    const field = screen.getByLabelText('Key');
    fireEvent.change(field, { target: { value: ' ctx7-test ' } });
    fireEvent.blur(field);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_PLUGIN_KEY, { name: 'context7', id: 'apiKey', value: 'ctx7-test' }));
    await waitFor(() => expect(screen.getByLabelText('Key')).toHaveAttribute('placeholder', 'Saved in the credential store'));
    expect(screen.getByLabelText('Key')).toHaveValue('');
    expect(line('context7')).toHaveTextContent('1 skill · 1 MCP server · key saved');
  });

  it('saves the key being typed when its line is closed', async () => {
    answer([context7], { [MessageType.SET_NATIVE_PLUGIN_KEY]: [context7] });
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'context7' });
    fireEvent.click(line('context7'));
    const field = screen.getByLabelText('Key');
    field.focus();
    fireEvent.change(field, { target: { value: 'ctx7-test' } });
    // A web view that does not move the focus to a button it clicks.
    fireEvent.click(line('context7'));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SET_NATIVE_PLUGIN_KEY, { name: 'context7', id: 'apiKey', value: 'ctx7-test' }));
    expect(screen.queryByLabelText('Key')).not.toBeInTheDocument();
  });

  it('keeps the field of a key it cannot start without in sight until one is saved', async () => {
    const saved: NativePlugin = {
      ...github,
      servers: [{ ...github.servers![0], credential: { id: 'token', optional: false, saved: true } }],
      readiness: { state: 'ready', detail: null },
    };
    answer([github], { [MessageType.SET_NATIVE_PLUGIN_KEY]: [saved] });
    render(<PluginsPanel />);
    const field = await screen.findByLabelText('Key');
    expect(line('github')).toHaveAttribute('aria-expanded', 'false');
    expect(line('github')).toHaveTextContent(/1 MCP server$/);
    fireEvent.change(field, { target: { value: 'gh-test' } });
    fireEvent.blur(field);
    await waitFor(() => expect(line('github')).toHaveTextContent('1 MCP server · key saved'));
    expect(screen.queryByLabelText('Key')).not.toBeInTheDocument();
    // The one saved can still be replaced or removed.
    fireEvent.click(line('github'));
    expect(screen.getByLabelText('Key')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Remove key' })).toBeInTheDocument();
  });

  it('asks for no key while the plugin is off', async () => {
    answer([{ ...github, state: 'off', readiness: null }]);
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'github' });
    expect(screen.queryByLabelText('Key')).not.toBeInTheDocument();
    expect(line('github')).toHaveTextContent('1 MCP server · key needed');
  });

  it('shows Install again beside what went wrong, else with the other facts', async () => {
    answer([{ ...serena, readiness: { state: 'missing', detail: '`uv tool install` failed: no network' } }], {
      [MessageType.REINSTALL_NATIVE_PLUGIN]: [serena],
    });
    render(<PluginsPanel />);
    fireEvent.click(await screen.findByRole('button', { name: 'Install again' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.REINSTALL_NATIVE_PLUGIN, { name: 'serena' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Install again' })).not.toBeInTheDocument());
    fireEvent.click(line('serena'));
    expect(screen.getByRole('button', { name: 'Install again' })).toBeInTheDocument();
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
    answer([withHooks], { [MessageType.ENABLE_NATIVE_PLUGIN_HOOKS]: [{ ...withHooks, hooksEnabled: true }] });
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
    await waitFor(() => expect(line('sample')).toHaveTextContent('1 command · 3 hooks'));
    fireEvent.click(line('sample'));
    expect(within(item('sample')).getByText('These hooks are allowed.')).toBeInTheDocument();
  });

  it('keeps what a plugin of the user\'s runs and starts in sight until they agreed to it', async () => {
    const on: NativePlugin = { ...theirs, state: 'on' };
    const allowed: NativePlugin = { ...on, hooksEnabled: true };
    answer([theirs], {
      [MessageType.SET_NATIVE_PLUGIN_ENABLED]: [on],
      [MessageType.ENABLE_NATIVE_PLUGIN_HOOKS]: [allowed],
      [MessageType.CHECK_NATIVE_PLUGINS]: [{ ...allowed, servers: [{ ...theirs.servers![0], enabled: true }] }],
    });
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'sample' });
    const row = item('sample');
    const inSight = () => ['node check.mjs', 'C:\\tools\\server.exe'].map(text => within(row).queryByText(text) !== null);
    // Off: the switch is what they agree with, so both are there to read.
    expect(inSight()).toEqual([true, true]);
    expect(line('sample')).toHaveTextContent(/: 1 skill · 1 command$/);
    // On, its hooks still waiting for their own yes.
    fireEvent.click(screen.getByRole('switch', { name: 'sample' }));
    const allow = await within(row).findByRole('button', { name: 'Allow these hooks' });
    expect(inSight()).toEqual([true, true]);
    // Allowed: its server is still off, and only its note says where to turn it on. The keyboard
    // goes on from the line the commands went into, as the button pressed is gone.
    allow.focus();
    fireEvent.click(allow);
    await waitFor(() => expect(line('sample')).toHaveTextContent('1 skill · 1 command · 1 hook'));
    expect(line('sample')).toHaveFocus();
    expect(inSight()).toEqual([false, true]);
    expect(within(row).getByText(/^Turn them on under .*MCP servers\.$/)).toBeInTheDocument();
    // On there too: nothing is left to agree to.
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await waitFor(() => expect(line('sample')).toHaveTextContent('1 skill · 1 command · 1 hook · 1 MCP server'));
    expect(inSight()).toEqual([false, false]);
  });

  it('keeps the keyboard on the switch being saved, sends it once and holds the others back', async () => {
    answer([ponytail, theirs]);
    render(<PluginsPanel />);
    const pressed = await screen.findByRole('switch', { name: 'sample' });
    let done!: (value: unknown) => void;
    bridge.send.mockImplementation(() => new Promise(resolve => { done = resolve; }));
    bridge.send.mockClear();
    fireEvent.click(pressed);
    // A browser takes the focus from a switch that is disabled.
    expect(pressed).toBeEnabled();
    expect(screen.getByRole('switch', { name: 'ponytail' })).toBeDisabled();
    fireEvent.click(pressed);
    expect(bridge.send).toHaveBeenCalledTimes(1);
    done(list([ponytail, { ...theirs, state: 'on' }]));
    await waitFor(() => expect(pressed).toHaveAttribute('aria-checked', 'true'));
  });

  it('saves Ponytail\'s level to the global file', async () => {
    answer([ponytail]);
    render(<PluginsPanel />);
    await screen.findByRole('heading', { name: 'ponytail' });
    fireEvent.click(line('ponytail'));
    const level = screen.getByRole('combobox', { name: 'Level' });
    chooseValue(level, 'ultra');
    await waitFor(() => expect(settings.updateSettingWithScope).toHaveBeenCalledWith(
      'ponytailMode', 'ultra', 'global', { throwOnError: true }));
  });
});
