import { StrictMode } from 'react';
import { describe, expect, it, vi, beforeEach } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { IDLE_RECONNECT_STATUS, type ReconnectStatus, type ReconnectStatusHandler } from '@/api/bridge/Connector';

// A bridge whose status the test drives, shaped like the real one: a stable snapshot
// object that is replaced (and announced) only when something changes.
const fake = vi.hoisted(() => {
  const handlers = new Set<() => void>();
  return {
    handlers,
    status: { attempt: 0, nextAttemptAt: null, connecting: false } as ReconnectStatus,
    retryNow: vi.fn(),
  };
});
const bridge = {
  get reconnectStatus() { return fake.status; },
  onReconnectStatusChange(handler: ReconnectStatusHandler) {
    const wrapped = () => handler(fake.status);
    fake.handlers.add(wrapped);
    return () => { fake.handlers.delete(wrapped); };
  },
  retryNow: fake.retryNow,
};
vi.mock('../../api/bridge/Bridge', () => ({ getBridge: () => bridge }));

import { useReconnectStatus } from '../useReconnectStatus';

function publish(next: ReconnectStatus) {
  act(() => {
    fake.status = next;
    fake.handlers.forEach((notify) => notify());
  });
}

describe('useReconnectStatus', () => {
  beforeEach(() => {
    fake.handlers.clear();
    fake.status = IDLE_RECONNECT_STATUS;
    fake.retryNow.mockReset();
  });

  it('reads the current status', () => {
    fake.status = { attempt: 2, nextAttemptAt: 5_000, connecting: false };
    const { result } = renderHook(() => useReconnectStatus());

    expect(result.current.status).toBe(fake.status);
  });

  it('re-renders when the status changes', () => {
    const { result } = renderHook(() => useReconnectStatus());
    expect(result.current.status).toEqual({ attempt: 0, nextAttemptAt: null, connecting: false });

    const next = { attempt: 1, nextAttemptAt: 1_000, connecting: false };
    publish(next);

    expect(result.current.status).toBe(next);
  });

  it('does not re-render, or loop, while the snapshot is unchanged', () => {
    let renders = 0;
    const { rerender } = renderHook(() => { renders += 1; return useReconnectStatus(); });
    const before = renders;

    rerender();
    rerender();

    expect(renders - before).toBe(2); // one per explicit rerender, none caused by the store
  });

  it('unsubscribes on unmount, also under StrictMode', () => {
    const { unmount } = renderHook(() => useReconnectStatus(), { wrapper: StrictMode });
    expect(fake.handlers.size).toBe(1);

    unmount();

    expect(fake.handlers.size).toBe(0);
  });

  it('retryNow asks the bridge to reconnect, through one stable function', () => {
    const { result, rerender } = renderHook(() => useReconnectStatus());
    const first = result.current.retryNow;

    result.current.retryNow();
    rerender();

    expect(fake.retryNow).toHaveBeenCalledOnce();
    expect(result.current.retryNow).toBe(first);
  });
});
