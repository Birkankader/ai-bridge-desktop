import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { AppChecksPanel } from '../AppChecksPanel';

const lockFiles = {
  id: 'lock-files', event: 'PreToolUse', tools: ['write_file', 'edit_file', 'apply_patch'],
  title: 'English title from the core', description: 'English description from the core', enabled: true,
};
// An id this window has no text for: the core's own words are shown.
const newer = {
  id: 'from-a-newer-core', event: 'PreToolUse', tools: ['run_command'],
  title: 'A check this window does not know', description: 'Its description', enabled: false,
};

const list = (overrides: Record<string, unknown> = {}) => ({
  folder: 'C:\\data', path: 'C:\\data\\native-hooks.json', state: 'empty', sha256: null, notice: null, hooks: [], unsupported: [],
  toolNames: [], defaultTimeout: 60, defaultShell: 'powershell', appHooks: [lockFiles, newer], appHooksNotice: null, ...overrides,
});

const switchOf = (name: string) => screen.findByRole('switch', { name });

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: { enabled?: boolean }) => {
    if (type === MessageType.GET_NATIVE_HOOKS) return list();
    if (type === MessageType.SET_NATIVE_APP_HOOK_ENABLED) return list({ appHooks: [{ ...lockFiles, enabled: payload.enabled }, newer] });
    throw new Error(`unexpected ${type}`);
  });
});

describe('the checks that run in every mode', () => {
  it('lists each check with its switch, in this window\'s words where it has them', async () => {
    render(<AppChecksPanel />);
    expect(screen.getByRole('heading', { name: 'Checks that run in every mode' })).toBeInTheDocument();
    expect(await switchOf('Keep lock files to the package manager')).toHaveAttribute('aria-checked', 'true');
    expect(await switchOf('A check this window does not know')).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByText('Its description')).toBeInTheDocument();
    expect(screen.queryByText('English title from the core')).not.toBeInTheDocument();
  });

  it('turns one off with its switch and shows what the core answers', async () => {
    render(<AppChecksPanel />);
    fireEvent.click(await switchOf('Keep lock files to the package manager'));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_APP_HOOK_ENABLED, { id: 'lock-files', enabled: false }));
    await waitFor(async () => expect(await switchOf('Keep lock files to the package manager')).toHaveAttribute('aria-checked', 'false'));
  });

  it('keeps the keyboard on the switch being saved and sends the change once', async () => {
    render(<AppChecksPanel />);
    const check = await switchOf('Keep lock files to the package manager');
    let done!: (value: unknown) => void;
    bridge.send.mockImplementation(() => new Promise(resolve => { done = resolve; }));
    bridge.send.mockClear();
    fireEvent.click(check);
    // A browser takes the focus from a switch that is disabled.
    expect(check).toBeEnabled();
    fireEvent.click(check);
    expect(bridge.send).toHaveBeenCalledTimes(1);
    done(list({ appHooks: [{ ...lockFiles, enabled: false }, newer] }));
    await waitFor(() => expect(check).toHaveAttribute('aria-checked', 'false'));
  });

  it('says why the saved choice does not count, and why a change failed', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_HOOKS) return list({ appHooksNotice: 'native-app-hooks.json cannot be read.' });
      throw new Error('The choice could not be saved.');
    });
    render(<AppChecksPanel />);
    expect(await screen.findByText('native-app-hooks.json cannot be read.')).toBeInTheDocument();
    fireEvent.click(await switchOf('Keep lock files to the package manager'));
    expect(await screen.findByRole('alert')).toHaveTextContent('The choice could not be saved.');
    // Still on, as the core still has it.
    expect(await switchOf('Keep lock files to the package manager')).toHaveAttribute('aria-checked', 'true');
  });

  it('asks for nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<AppChecksPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
    expect(screen.queryByRole('switch')).not.toBeInTheDocument();
  });
});
