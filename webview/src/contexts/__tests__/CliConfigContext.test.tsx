import { StrictMode } from 'react';
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { focusManager, onlineManager, type QueryClient } from '@tanstack/react-query';
import { MessageType } from '@/shared';
import type { CliConfigControlResponse } from '@/types/slashCommand';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send, handlers } = vi.hoisted(() => ({
  send: vi.fn(),
  handlers: new Map<string, Set<() => void>>(),
}));
let isConnected = true;
let workingDirectory: string | null = 'C:\\Projects\\AI Bridge';

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({
    isConnected,
    send,
    subscribe: (type: string, handler: () => void) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => { handlers.get(type)!.delete(handler); };
    },
  }),
}));

/** The backend broadcast [type] to every page. */
function push(type: string) {
  for (const handler of handlers.get(type) ?? []) handler();
}
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory }),
}));
// These are CLI-catalogue tests: a page with no settings provider would otherwise read the
// clean-install harness (the built-in agent), whose chats have no CLI account to follow.
vi.mock('@/hooks/useChatHarness', () => ({ resolveChatHarness: () => 'claude' }));

import { CliConfigProvider, useCliConfig } from '../CliConfigContext';

function config(command: string): CliConfigControlResponse {
  return {
    type: 'control_response',
    response: {
      subtype: 'success',
      request_id: 'config_init',
      response: {
        commands: [{ name: command, description: command, argumentHint: '' }],
        agents: [],
        models: [],
        output_style: 'default',
        available_output_styles: [],
        account: { email: '', subscriptionType: '' },
        pid: 123,
      },
    },
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

let current: ReturnType<typeof useCliConfig>;
function Probe() {
  current = useCliConfig();
  return <span>{current.controlResponse?.response.response.commands[0]?.name ?? 'pending'}</span>;
}

function mount(client: QueryClient, strict = false) {
  const content = <CliConfigProvider><Probe /></CliConfigProvider>;
  return render(strict ? <StrictMode>{content}</StrictMode> : content, {
    wrapper: makeQueryWrapper(client),
  });
}

describe('CliConfigProvider startup and explicit refresh', () => {
  let client: QueryClient;

  beforeEach(() => {
    client = createTestQueryClient();
    send.mockReset();
    isConnected = true;
    workingDirectory = 'C:\\Projects\\AI Bridge';
    send.mockResolvedValue({ controlResponse: config('initial') });
  });

  afterEach(() => {
    cleanup();
    client.clear();
    focusManager.setFocused(undefined);
    onlineManager.setOnline(true);
  });

  it('uses the shared backend cache on startup and deduplicates StrictMode mounts', async () => {
    mount(client, true);
    await waitFor(() => expect(current.controlResponse).toEqual(config('initial')));
    expect(send).toHaveBeenCalledExactlyOnceWith(MessageType.GET_CLI_CONFIG, {
      workingDir: workingDirectory,
      refresh: false,
    });
  });

  it('revalidates a remounted view without forcing a new CLI initialization', async () => {
    const first = mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    first.unmount();
    const next = deferred<{ controlResponse: CliConfigControlResponse }>();
    send.mockReturnValueOnce(next.promise);
    const second = mount(client);

    expect(second.getByText('initial')).toBeInTheDocument();
    expect(current.isLoading).toBe(false);
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: false });
    await act(async () => { next.resolve({ controlResponse: config('cached-backend') }); });
    await waitFor(() => expect(second.getByText('cached-backend')).toBeInTheDocument());
  });

  it('forces an explicit refresh only for the active project', async () => {
    const otherKey = [MessageType.GET_CLI_CONFIG, 'D:\\OtherProject'];
    client.setQueryData(otherKey, config('other'));
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    send.mockResolvedValueOnce({ controlResponse: config('new-skill') });

    await act(async () => { await current.refresh(); });

    expect(send).toHaveBeenLastCalledWith(MessageType.GET_CLI_CONFIG, {
      workingDir: workingDirectory,
      refresh: true,
    });
    await waitFor(() => expect(current.controlResponse).toEqual(config('new-skill')));
    expect(client.getQueryData(otherKey)).toEqual(config('other'));
    expect(client.getQueryState(otherKey)?.isInvalidated).toBe(false);
  });

  it('joins rapid refreshes while the startup probe is pending and leaves no force flag', async () => {
    const pending = deferred<{ controlResponse: CliConfigControlResponse }>();
    send.mockReturnValueOnce(pending.promise);
    const first = mount(client);
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));

    await act(async () => {
      const one = current.refresh();
      const two = current.refresh();
      expect(send).toHaveBeenCalledTimes(1);
      pending.resolve({ controlResponse: config('initial') });
      await Promise.all([one, two]);
    });
    first.unmount();
    mount(client);

    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: false });
  });

  it('leaves a catalog under 30 s old alone when the palette opens', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    const loadedAt = client.getQueryState([MessageType.GET_CLI_CONFIG, workingDirectory])!.dataUpdatedAt;
    vi.spyOn(Date, 'now').mockReturnValue(loadedAt + 29_000);

    try {
      await act(async () => { await current.revalidate(); });
    } finally {
      vi.mocked(Date.now).mockRestore();
    }

    expect(send).toHaveBeenCalledTimes(1);
  });

  it('refetches an older catalog on palette open without forcing a CLI respawn', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    const loadedAt = client.getQueryState([MessageType.GET_CLI_CONFIG, workingDirectory])!.dataUpdatedAt;
    send.mockResolvedValueOnce({ controlResponse: config('new-skill') });
    vi.spyOn(Date, 'now').mockReturnValue(loadedAt + 31_000);

    try {
      await act(async () => { await current.revalidate(); });
    } finally {
      vi.mocked(Date.now).mockRestore();
    }

    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: false });
    await waitFor(() => expect(current.controlResponse).toEqual(config('new-skill')));
  });

  it('does not cancel and duplicate an explicit probe when refresh repeats', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    const pending = deferred<{ controlResponse: CliConfigControlResponse }>();
    send.mockReturnValueOnce(pending.promise);

    await act(async () => {
      const one = current.refresh();
      const two = current.refresh();
      expect(send).toHaveBeenCalledTimes(2);
      expect(send.mock.calls[1][1].refresh).toBe(true);
      pending.resolve({ controlResponse: config('new-skill') });
      await Promise.all([one, two]);
    });
    await waitFor(() => expect(current.controlResponse).toEqual(config('new-skill')));
    expect(send).toHaveBeenCalledTimes(2);
  });

  it('keeps catalog data on a failed refresh and allows the next explicit retry', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    send.mockRejectedValueOnce(new Error('bridge disconnected'));

    await act(async () => { await current.refresh(); });
    expect(current.controlResponse).toEqual(config('initial'));

    send.mockResolvedValueOnce({ controlResponse: config('recovered') });
    await act(async () => { await current.refresh(); });
    await waitFor(() => expect(current.controlResponse).toEqual(config('recovered')));
    expect(send.mock.calls.slice(1).map((call) => call[1].refresh)).toEqual([true, true]);
  });

  it('uses a separate project cache without showing the previous catalog during navigation', async () => {
    const view = mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    workingDirectory = 'D:\\OtherProject';
    const pending = deferred<{ controlResponse: CliConfigControlResponse }>();
    send.mockReturnValueOnce(pending.promise);
    view.rerender(<CliConfigProvider><Probe /></CliConfigProvider>);

    expect(current.controlResponse).toBeNull();
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: false });
    await act(async () => { pending.resolve({ controlResponse: config('other') }); });
    await waitFor(() => expect(current.controlResponse).toEqual(config('other')));
    await act(async () => { await current.refresh(); });
    expect(send.mock.calls[2][1]).toEqual({ workingDir: workingDirectory, refresh: true });
  });

  it('does not initialize before bridge connection or probe again on focus and network changes', async () => {
    isConnected = false;
    const view = mount(client);
    expect(send).not.toHaveBeenCalled();
    isConnected = true;
    view.rerender(<CliConfigProvider><Probe /></CliConfigProvider>);
    await waitFor(() => expect(current.isLoading).toBe(false));

    await act(async () => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
      onlineManager.setOnline(false);
      onlineManager.setOnline(true);
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it('does not duplicate startup for initial settings loads or saves that keep the identity', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    const settingsKey = [MessageType.GET_SETTINGS, 'merged', workingDirectory];
    const nativeKey = [MessageType.GET_CLAUDE_SETTINGS, 'merged', workingDirectory];
    await act(async () => {
      client.setQueryData(settingsKey, { settings: { cliPath: null, reasoningEffort: 'low' } });
      client.setQueryData(nativeKey, { settings: { env: { REGION: 'one', PROFILE: 'two' }, model: 'opus' } });
      client.setQueryData(settingsKey, { settings: { cliPath: null, reasoningEffort: 'max', theme: 'dark' } });
      client.setQueryData(nativeKey, { settings: { env: { PROFILE: 'two', REGION: 'one' }, model: 'sonnet' } });
      await Promise.resolve();
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it.each([
    [MessageType.GET_SETTINGS, { settings: { cliPath: null } }, { settings: { cliPath: 'C:\\Claude\\claude.exe' } }],
    [MessageType.GET_SETTINGS, { settings: {} }, { settings: { env: { CLAUDE_CONFIG_DIR: 'C:\\Profiles\\Two' } } }],
    [MessageType.GET_CLAUDE_SETTINGS, { settings: { env: { REGION: 'one' } } }, { settings: { env: { REGION: 'two' } } }],
  ])('refreshes the catalog when the effective %s identity changes', async (type, initial, changed) => {
    const key = [type, 'merged', workingDirectory];
    client.setQueryData(key, initial);
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    send.mockResolvedValueOnce({ controlResponse: config('new-identity') });

    await act(async () => { client.setQueryData(key, changed); });

    await waitFor(() => expect(current.controlResponse).toEqual(config('new-identity')));
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: true });
  });

  // A login, logout or switch, in the GUI's terminal or any other.
  it('refreshes the catalog when the backend reports a CLI account change', async () => {
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    send.mockResolvedValueOnce({ controlResponse: config('new-account') });

    await act(async () => { push(MessageType.CLI_ACCOUNT_CHANGED); });

    await waitFor(() => expect(current.controlResponse).toEqual(config('new-account')));
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[1][1]).toEqual({ workingDir: workingDirectory, refresh: true });
  });

  it('refreshes after an older in-flight probe when the CLI account changes mid-initialize', async () => {
    const initial = deferred<{ controlResponse: CliConfigControlResponse }>();
    send.mockReturnValueOnce(initial.promise);
    mount(client);
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    send.mockResolvedValueOnce({ controlResponse: config('new-account') });

    await act(async () => {
      push(MessageType.CLI_ACCOUNT_CHANGED);
      expect(send).toHaveBeenCalledTimes(1);
      initial.resolve({ controlResponse: config('old-account') });
    });

    await waitFor(() => expect(current.controlResponse).toEqual(config('new-account')));
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[1][1].refresh).toBe(true);
  });

  it('ignores identity updates belonging to other projects', async () => {
    const key = [MessageType.GET_SETTINGS, 'merged', 'D:\\OtherProject'];
    client.setQueryData(key, { settings: { cliPath: null } });
    mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    await act(async () => {
      client.setQueryData(key, { settings: { cliPath: 'D:\\Claude\\claude.exe' } });
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it('stops listening for account changes when it unmounts', async () => {
    const { unmount } = mount(client);
    await waitFor(() => expect(current.isLoading).toBe(false));
    expect(handlers.get(MessageType.CLI_ACCOUNT_CHANGED)?.size).toBe(1);
    unmount();
    expect(handlers.get(MessageType.CLI_ACCOUNT_CHANGED)?.size).toBe(0);
  });
});
