import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

type Listener = (message: { payload?: Record<string, unknown> }) => void;
const listeners = new Map<string, Listener>();
const send = vi.fn();
// One function for the whole file: the hook resubscribes when `subscribe` changes.
const subscribe = (type: string, cb: Listener) => {
  listeners.set(type, cb);
  return () => { listeners.delete(type); };
};
let connected = true;
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, subscribe, isConnected: connected }),
}));

import { useProjectsList, metaFor, displayNameOf } from '../useProjectsList';

const CHATS = { name: 'AI Bridge Chats', path: String.raw`C:\Users\me\AI Bridge Chats`, sessionCount: 1, lastModified: '2026-10-28T10:00:00Z', createdAt: '2026-10-01T10:00:00Z' };
const PROJECT = { name: 'ai-bridge', path: String.raw`C:\Users\me\ai-bridge`, sessionCount: 3, lastModified: '2026-10-27T10:00:00Z', createdAt: '2026-09-01T10:00:00Z' };

beforeEach(() => {
  localStorage.clear();
  listeners.clear();
  send.mockReset();
  send.mockResolvedValue({});
  connected = true;
});

describe('useProjectsList', () => {
  it('asks once connected and settles on the PROJECTS_LIST push, with everything that rides along', async () => {
    const { result } = renderHook(() => useProjectsList());
    expect(result.current.isLoading).toBe(true);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.GET_PROJECTS, {}));
    expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true);

    act(() => {
      listeners.get(MessageType.PROJECTS_LIST)!({
        payload: { projects: [PROJECT], homeDir: String.raw`C:\Users\me`, userName: 'me', favoritePaths: [PROJECT.path], projectMeta: [{ path: PROJECT.path, name: 'Bridge' }] },
      });
    });

    expect(result.current.isLoading).toBe(false);
    expect(result.current.projects).toEqual([PROJECT]);
    expect(result.current.homeDir).toBe(String.raw`C:\Users\me`);
    expect(result.current.userName).toBe('me');
    expect(result.current.favoritePaths).toEqual([PROJECT.path]);
    expect(result.current.projectMeta).toEqual([{ path: PROJECT.path, name: 'Bridge' }]);
    // One answer is enough: the subscription is released.
    expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(false);
  });

  it.each([[false, [PROJECT]], [true, [CHATS, PROJECT]]])('leaves out the folder of the chats without a project, but for the rail (%s)', async (withChatFolder, offered) => {
    localStorage.setItem('aibridge:rail:chatDir', 'c:/users/me/AI Bridge Chats');
    const { result } = renderHook(() => useProjectsList(true, { withChatFolder }));
    await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));
    act(() => { listeners.get(MessageType.PROJECTS_LIST)!({ payload: { projects: [CHATS, PROJECT] } }); });
    expect(result.current.projects).toEqual(offered);
  });

  it('has no user name until the push brings one, and treats an empty or missing one as none', async () => {
    const { result } = renderHook(() => useProjectsList());
    expect(result.current.userName).toBeNull();
    await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));

    act(() => { listeners.get(MessageType.PROJECTS_LIST)!({ payload: { projects: [], userName: '' } }); });
    expect(result.current.userName).toBeNull();
    expect(result.current.isLoading).toBe(false);
  });

  it('subscribes before it asks, so the answer cannot arrive unheard', async () => {
    const order: string[] = [];
    send.mockImplementation(() => { order.push(listeners.has(MessageType.PROJECTS_LIST) ? 'subscribed-then-send' : 'send-first'); return Promise.resolve({}); });
    renderHook(() => useProjectsList());
    await waitFor(() => expect(order).toEqual(['subscribed-then-send']));
  });

  it('does nothing while disabled, and asks when it is enabled', async () => {
    const { result, rerender } = renderHook(({ enabled }) => useProjectsList(enabled), { initialProps: { enabled: false } });
    expect(result.current.isLoading).toBe(false);
    expect(send).not.toHaveBeenCalled();

    rerender({ enabled: true });
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(result.current.isLoading).toBe(true);
  });

  it('waits for the connection', () => {
    connected = false;
    renderHook(() => useProjectsList());
    expect(send).not.toHaveBeenCalled();
  });

  it('reports a request that failed, so no spinner waits for an answer that is not coming', async () => {
    send.mockRejectedValue(new Error('boom'));
    const { result } = renderHook(() => useProjectsList());
    await waitFor(() => expect(result.current.loadFailed).toBe(true));
    expect(result.current.isLoading).toBe(false);
    expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(false);
  });

  it('lets go of the subscription when it unmounts before the answer', async () => {
    const { unmount } = renderHook(() => useProjectsList());
    await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));
    unmount();
    expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(false);
  });
});

describe('alias helpers', () => {
  it('match a path however it is spelled, and prefer the alias to the folder name', () => {
    const meta = [{ path: 'c:/users/me/ai-bridge', name: 'Bridge' }];
    expect(metaFor(meta, String.raw`C:\Users\me\ai-bridge`)?.name).toBe('Bridge');
    expect(displayNameOf(PROJECT, meta)).toBe('Bridge');
    expect(displayNameOf(PROJECT, [])).toBe('ai-bridge');
    expect(displayNameOf(PROJECT, [{ path: PROJECT.path, name: '' }])).toBe('ai-bridge');
  });
});
