import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook } from '@testing-library/react';
import type { QueryClient } from '@tanstack/react-query';
import { createTestQueryClient, makeQueryWrapper } from '../queries/__tests__/testQueryClient';
import { MessageType, type HarnessStatus } from '@/shared';

const hoisted = vi.hoisted(() => ({
  send: vi.fn(),
  handlers: new Map<string, Set<(message: unknown) => void>>(),
  workingDir: '/project' as string | null,
}));

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({
    send: hoisted.send,
    subscribe: (type: string, handler: (message: unknown) => void) => {
      const set = hoisted.handlers.get(type) ?? new Set();
      set.add(handler);
      hoisted.handlers.set(type, set);
      return () => set.delete(handler);
    },
  }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: hoisted.workingDir }) }));

import { INSTALLED_AGENTS_KEY, useHarnessStatuses, useOfferedAgents } from '../useHarnessStatuses';

const STATUSES: HarnessStatus[] = [
  { harness: 'claude', installed: true, installable: false },
  { harness: 'opencode', installed: false, installable: true },
  { harness: 'deepseek', installed: false, installable: true },
];
const statusCalls = () => hoisted.send.mock.calls.filter(([type]) => type === MessageType.GET_HARNESS_STATUS);
// The query tells its observers on a timer of its own, after the answer's promise settles.
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0)); });

let client: QueryClient;
beforeEach(() => {
  client = createTestQueryClient();
  hoisted.handlers.clear();
  hoisted.workingDir = '/project';
  window.localStorage.clear();
  hoisted.send.mockReset();
  hoisted.send.mockResolvedValue({ status: 'ok', harnesses: STATUSES });
});
afterEach(cleanup);

describe('useHarnessStatuses', () => {
  it('asks once for every part of the window that wants to know, for the folder on screen', async () => {
    const { result } = renderHook(() => [useHarnessStatuses(), useHarnessStatuses(), useOfferedAgents([])], { wrapper: makeQueryWrapper(client) });
    await settle();
    expect(statusCalls()).toHaveLength(1);
    expect(statusCalls()[0][1]).toEqual({ workingDir: '/project' });
    expect([...result.current[0].installed!].sort()).toEqual(['claude', 'native']);
    expect(result.current[1].statuses).toEqual(STATUSES);
  });

  it('remembers what it found, and reads that before its own answer comes', async () => {
    const first = renderHook(() => useHarnessStatuses(), { wrapper: makeQueryWrapper(client) });
    await settle();
    expect(JSON.parse(window.localStorage.getItem(INSTALLED_AGENTS_KEY)!)).toEqual(['claude']);
    first.unmount();

    client = createTestQueryClient();
    hoisted.send.mockReturnValue(new Promise(() => {}));
    const { result } = renderHook(() => useHarnessStatuses(), { wrapper: makeQueryWrapper(client) });
    expect(result.current.checking).toBe(true);
    // Not this window's answer: nothing on it counts as known missing.
    expect(result.current.statuses).toBeNull();
    expect([...result.current.installed!].sort()).toEqual(['claude', 'native']);
  });

  it('knows nothing with no answer and nothing remembered', () => {
    hoisted.send.mockReturnValue(new Promise(() => {}));
    const { result } = renderHook(() => useHarnessStatuses(), { wrapper: makeQueryWrapper(client) });
    expect(result.current.installed).toBeNull();
  });

  it('keeps what it remembered when a check fails', async () => {
    window.localStorage.setItem(INSTALLED_AGENTS_KEY, JSON.stringify(['deepseek']));
    hoisted.send.mockResolvedValue({ status: 'error' });
    const { result } = renderHook(() => useHarnessStatuses(), { wrapper: makeQueryWrapper(client) });
    await settle();
    expect(result.current.error).toBe(true);
    expect(result.current.statuses).toBeNull();
    expect([...result.current.installed!].sort()).toEqual(['deepseek', 'native']);
    expect(window.localStorage.getItem(INSTALLED_AGENTS_KEY)).toBe('["deepseek"]');
  });

  it('asks again once when an install ends, however many parts listen', async () => {
    renderHook(() => [useHarnessStatuses(), useHarnessStatuses()], { wrapper: makeQueryWrapper(client) });
    await settle();
    expect(statusCalls()).toHaveLength(1);
    hoisted.send.mockResolvedValue({ status: 'ok', harnesses: STATUSES.map((status) => ({ ...status, installed: true })) });
    await act(async () => {
      for (const handler of hoisted.handlers.get(MessageType.HARNESS_INSTALL_STATUS) ?? []) handler({ payload: { harness: 'opencode', status: 'installed' } });
    });
    await settle();
    expect(statusCalls()).toHaveLength(2);
    expect(JSON.parse(window.localStorage.getItem(INSTALLED_AGENTS_KEY)!)).toEqual(['claude', 'opencode', 'deepseek']);
  });

  it('asks nothing while turned off', async () => {
    const { result } = renderHook(() => useHarnessStatuses({ enabled: false }), { wrapper: makeQueryWrapper(client) });
    await settle();
    expect(statusCalls()).toHaveLength(0);
    expect(result.current.checking).toBe(false);
  });
});

describe('useOfferedAgents', () => {
  it('offers the built-in agent, the ones found and the ones it must keep, and never drops one within a visit', async () => {
    let keep: string[] = ['deepseek'];
    const { result, rerender } = renderHook(() => useOfferedAgents(keep), { wrapper: makeQueryWrapper(client) });
    expect(result.current.offered).toEqual(['native', 'deepseek']);
    await settle();
    expect(result.current.offered).toEqual(['native', 'claude', 'deepseek']);
    keep = [];
    rerender();
    expect(result.current.offered).toEqual(['native', 'claude', 'deepseek']);
  });
});
