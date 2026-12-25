import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { HooksPanel } from '../HooksPanel';
import { Route } from '@/router';
import { OPEN_SETTINGS_EVENT } from '@/utils/openSettingsAt';
import { chooseValue } from '@/components/Select/__tests__/choose';

const folder = 'C:\\Users\\someone\\.ai-bridge';

function list(state: 'enabled' | 'changed' | 'notEnabled' | 'broken' | 'empty', overrides: Record<string, unknown> = {}) {
  return {
    folder,
    path: `${folder}\\native-hooks.json`,
    state,
    sha256: state === 'broken' || state === 'empty' ? null : 'shown-digest',
    notice: state === 'broken' ? 'The hooks file is not valid JSON.' : null,
    hooks: [
      {
        id: 'PreToolUse:0:0',
        event: 'PreToolUse',
        matcher: 'run_command|edit_file',
        command: 'node ~/check.mjs',
        timeout: 30,
        shell: 'powershell',
      },
    ],
    unsupported: [{ event: 'Notification', type: 'command' }],
    toolNames: ['read_file', 'run_command', 'edit_file'],
    defaultTimeout: 60,
    defaultShell: 'powershell',
    ...overrides,
  };
}

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_HOOKS) return list('enabled');
    if (type === MessageType.ENABLE_NATIVE_HOOKS) return list('enabled');
    if (type === MessageType.ADD_NATIVE_HOOK) return list('enabled');
    if (type === MessageType.DELETE_NATIVE_HOOK) return list('empty', { hooks: [] });
    if (type === MessageType.OPEN_NATIVE_HOOKS_FOLDER) return { status: 'ok', folder };
    throw new Error(`unexpected ${type}`);
  });
});

describe('the hooks settings', () => {
  it('lists each hook in full and deletes exactly the one clicked', async () => {
    render(<HooksPanel />);
    expect(await screen.findByText('node ~/check.mjs')).toBeInTheDocument();
    // The event in words with the file's name in its tooltip, the tools its matcher lists, the rest.
    expect(screen.getByText('Before a tool runs')).toHaveAttribute('title', 'PreToolUse');
    expect(screen.getByText('run_command, edit_file')).toBeInTheDocument();
    expect(screen.getByText('30 s · powershell')).toBeInTheDocument();
    expect(screen.getByText('Enabled')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Delete: node ~/check.mjs' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.DELETE_NATIVE_HOOK, { id: 'PreToolUse:0:0' }));
    // The list it got back is what is shown: the row is gone.
    await waitFor(() => expect(screen.queryByText('node ~/check.mjs')).not.toBeInTheDocument());
  });

  it('asks for a review when the file changed and enables it on the click', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_HOOKS) return list('changed');
      if (type === MessageType.ENABLE_NATIVE_HOOKS) return list('enabled');
      throw new Error(`unexpected ${type}`);
    });
    render(<HooksPanel />);
    expect(await screen.findByText(/This file changed outside Settings/)).toBeInTheDocument();
    // The translated sentence, never the raw key.
    expect(screen.queryByText(/stateChanged/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Enable these hooks' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.ENABLE_NATIVE_HOOKS, { sha256: 'shown-digest' }));
    await waitFor(() => expect(screen.getByText('Enabled')).toBeInTheDocument());
  });

  it('says a pasted file is not enabled yet and offers to enable it', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_HOOKS) return list('notEnabled');
      if (type === MessageType.ENABLE_NATIVE_HOOKS) return list('enabled');
      throw new Error(`unexpected ${type}`);
    });
    render(<HooksPanel />);
    expect(await screen.findByText(/Not enabled yet/)).toBeInTheDocument();
    expect(screen.queryByText(/stateNotEnabled/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Enable these hooks' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.ENABLE_NATIVE_HOOKS, { sha256: 'shown-digest' }));
    await waitFor(() => expect(screen.getByText('Enabled')).toBeInTheDocument());
  });

  it('shows the file as it is now when Enable is refused because it changed since', async () => {
    let reads = 0;
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_HOOKS) {
        reads += 1;
        return reads === 1
          ? list('changed')
          : list('changed', { sha256: 'newer-digest', hooks: [{ ...list('changed').hooks[0], command: 'node ~/other.mjs' }] });
      }
      if (type === MessageType.ENABLE_NATIVE_HOOKS) throw new Error('The hooks file changed since this page showed it.');
      throw new Error(`unexpected ${type}`);
    });
    render(<HooksPanel />);
    await screen.findByText('node ~/check.mjs');
    fireEvent.click(screen.getByRole('button', { name: 'Enable these hooks' }));
    // The reason stays, and the command on screen is the one in the file now.
    expect(await screen.findByText('node ~/other.mjs')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('The hooks file changed since this page showed it.');
    expect(screen.queryByText('node ~/check.mjs')).not.toBeInTheDocument();
    // A second click sends the digest of what is shown now.
    fireEvent.click(screen.getByRole('button', { name: 'Enable these hooks' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.ENABLE_NATIVE_HOOKS, { sha256: 'newer-digest' }));
  });

  it('says why a broken file runs nothing and offers no Enable button', async () => {
    bridge.send.mockImplementation(async () => list('broken', { hooks: [], unsupported: [] }));
    render(<HooksPanel />);
    expect(await screen.findByText(/No hook runs: The hooks file is not valid JSON\./)).toBeInTheDocument();
    // What is in it is not known, so it is not said to hold none.
    expect(screen.queryByText(/No hooks yet/)).not.toBeInTheDocument();
    // Nothing can be enabled while the file cannot be read.
    expect(screen.queryByRole('button', { name: 'Enable these hooks' })).not.toBeInTheDocument();
  });

  it('shows one empty line for a file with no hooks and no state line of its own', async () => {
    bridge.send.mockImplementation(async () => list('empty', { hooks: [] }));
    render(<HooksPanel />);
    expect(await screen.findByText(/No hooks yet/)).toBeInTheDocument();
    expect(screen.queryByText(/stateEmpty|No hooks file yet/)).not.toBeInTheDocument();
  });

  it('does not say there are none before it knows, or when it could not ask', async () => {
    let fail!: (reason: Error) => void;
    bridge.send.mockImplementation(() => new Promise((_, reject) => { fail = reject; }));
    render(<HooksPanel />);
    expect(screen.queryByText(/No hooks yet/)).not.toBeInTheDocument();
    fail(new Error('The hooks could not be read.'));
    expect(await screen.findByRole('alert')).toHaveTextContent('The hooks could not be read.');
    expect(screen.queryByText(/No hooks yet/)).not.toBeInTheDocument();
  });

  it('adds one hook with exactly what was typed, from a form that opens on request', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_HOOKS) return list('enabled', { hooks: [] });
      if (type === MessageType.ADD_NATIVE_HOOK) return list('enabled');
      throw new Error(`unexpected ${type}`);
    });
    render(<HooksPanel />);
    await screen.findByText(/No hooks yet/);
    // Folded until asked for, so the page is the list and not a form.
    expect(screen.queryByLabelText('Command')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Add a hook' }));
    expect(screen.getByRole('button', { name: 'Add a hook' })).toHaveAttribute('aria-expanded', 'true');
    chooseValue(screen.getByLabelText('Event'), 'PostToolUse');
    fireEvent.change(screen.getByLabelText('Matcher'), { target: { value: 'edit_file' } });
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'prettier --write .' } });
    fireEvent.change(screen.getByLabelText('Timeout (seconds)'), { target: { value: '15' } });
    fireEvent.change(screen.getByLabelText('Shell'), { target: { value: 'sh' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add hook' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.ADD_NATIVE_HOOK, {
      event: 'PostToolUse',
      matcher: 'edit_file',
      command: 'prettier --write .',
      timeout: 15,
      shell: 'sh',
    }));
    // Added: the form folds again, and the keyboard goes on from the button that opens it.
    await waitFor(() => expect(screen.queryByLabelText('Command')).not.toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'Add a hook' })).toHaveFocus();
  });

  it('lets the user review a preset before adding it through the normal grant flow', async () => {
    render(<HooksPanel />);
    await screen.findByText('node ~/check.mjs');
    fireEvent.click(screen.getByRole('button', { name: 'Add a hook' }));
    fireEvent.click(screen.getByRole('button', { name: 'Ask before file edits' }));
    expect(screen.getByLabelText('Matcher')).toHaveValue('edit_file|write_file|apply_patch');
    const command = (screen.getByLabelText('Command') as HTMLTextAreaElement).value;
    expect(command).toContain('"permissionDecision":"ask"');
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.ADD_NATIVE_HOOK, expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'Add hook' }));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.ADD_NATIVE_HOOK, {
      event: 'PreToolUse', matcher: 'edit_file|write_file|apply_patch', command, timeout: null, shell: null,
    });
  });

  it('opens the folder without replacing the list', async () => {
    render(<HooksPanel />);
    await screen.findByText('node ~/check.mjs');
    fireEvent.click(screen.getByRole('button', { name: 'Open folder' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.OPEN_NATIVE_HOOKS_FOLDER, {}));
    // The folder answer is not a hooks document: the list and its state must stay as they were.
    expect(screen.getByText('node ~/check.mjs')).toBeInTheDocument();
    expect(screen.getByText('run_command, edit_file')).toBeInTheDocument();
    expect(screen.getByText('Enabled')).toBeInTheDocument();
  });

  it('lists what is not supported here and the tool names a matcher can use', async () => {
    render(<HooksPanel />);
    expect(await screen.findByText('Not supported here')).toBeInTheDocument();
    expect(screen.getByText('Notification · command')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Add a hook' }));
    fireEvent.click(screen.getByRole('button', { name: 'Tool names for matchers' }));
    expect(screen.getByText('read_file · run_command · edit_file')).toBeInTheDocument();
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<HooksPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('keeps to the user\'s own hooks and leads to the page that has the app\'s checks', async () => {
    bridge.send.mockImplementation(async () => list('empty', {
      hooks: [], unsupported: [],
      appHooks: [{ id: 'lock-files', event: 'PreToolUse', tools: ['write_file'], title: 'title', description: 'description', enabled: true }],
    }));
    const opened: unknown[] = [];
    const listen = (event: Event) => { opened.push((event as CustomEvent).detail); };
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    render(<HooksPanel />);
    // The app's checks are not the user's hooks, so the list still says it is empty.
    expect(await screen.findByText('No hooks yet. Add one here or edit the hooks file.')).toBeInTheDocument();
    expect(screen.queryByRole('switch')).not.toBeInTheDocument();
    expect(screen.getByText('AI Bridge\'s own checks are on the Permissions page.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Go to setting' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
    expect(opened).toEqual([{ route: Route.SETTINGS_PERMISSIONS, settingId: 'app-checks' }]);
  });
});
