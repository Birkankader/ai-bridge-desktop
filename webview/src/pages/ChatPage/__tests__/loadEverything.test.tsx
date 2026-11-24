import { describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useLoadEverything, type OlderPages } from '../loadEverything';

describe('useLoadEverything', () => {
  it('asks for older pages one after another until none is left', async () => {
    // Three pages older than what is loaded; each request moves the cursor one page back.
    // The hook reads the latest state it was rendered with; the page arriving is modelled by
    // changing that state in place, as a render would hand it a new one.
    const cursors = ['p3', 'p2', 'p1'];
    const state: OlderPages = { sessionId: 's1', hasMoreOlder: true, oldestLoadedUuid: 'p3', loadOlder: async () => {} };
    const loadOlder = vi.fn(async (_sessionId: string, before: string) => {
      const next = cursors[cursors.indexOf(before) + 1];
      state.oldestLoadedUuid = next ?? 'first';
      state.hasMoreOlder = next !== undefined;
    });
    state.loadOlder = loadOlder;
    const { result } = renderHook(() => useLoadEverything(state));

    await act(async () => { await result.current(); });

    expect(loadOlder.mock.calls.map(call => call[1])).toEqual(['p3', 'p2', 'p1']);
  });

  it('asks for nothing when the whole chat is loaded', async () => {
    const loadOlder = vi.fn();
    const { result } = renderHook(() => useLoadEverything({ sessionId: 's1', hasMoreOlder: false, oldestLoadedUuid: 'first', loadOlder }));
    await act(async () => { await result.current(); });
    expect(loadOlder).not.toHaveBeenCalled();
  });

  it('throws when a page never arrives, instead of waiting for ever', async () => {
    vi.useFakeTimers();
    try {
      const loadOlder = vi.fn(async () => {});
      const { result } = renderHook(() => useLoadEverything({ sessionId: 's1', hasMoreOlder: true, oldestLoadedUuid: 'p1', loadOlder }));
      const done = result.current();
      const failed = expect(done).rejects.toThrow('an older page did not arrive');
      await vi.runAllTimersAsync();
      await failed;
      expect(loadOlder).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
