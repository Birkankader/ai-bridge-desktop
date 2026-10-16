import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook } from '@testing-library/react';
import { usePageActivity, PANEL_VISIBILITY_EVENT } from '../usePageActivity';
import { useRetainedSnapshot } from '../useRetainedSnapshot';
import { useNow } from '@/hooks/useNow';

let hidden = false;
beforeEach(() => {
  hidden = false;
  vi.useFakeTimers();
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden);
});
afterEach(() => {
  cleanup();
  delete (window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean }).__AI_BRIDGE_PANEL_VISIBLE__;
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('presentation activity', () => {
  it('combines browser and native visibility and removes the last subscriber', () => {
    const remove = vi.spyOn(window, 'removeEventListener');
    const hook = renderHook(() => usePageActivity());
    expect(hook.result.current).toBe(true);
    act(() => {
      hidden = true;
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(hook.result.current).toBe(false);
    act(() => {
      hidden = false;
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(hook.result.current).toBe(true);
    hook.unmount();
    expect(remove).toHaveBeenCalledWith(PANEL_VISIBILITY_EVENT, expect.any(Function));
    expect(vi.getTimerCount()).toBe(0);
  });

  it('retains presentation while hidden, switches identities safely and catches up without queued work', () => {
    const hook = renderHook(({ value, paused, session }) => useRetainedSnapshot(value, paused, session), {
      initialProps: { value: 'first', paused: false, session: 'one' },
    });
    hook.rerender({ value: 'background update', paused: true, session: 'one' });
    expect(hook.result.current).toBe('first');
    hook.rerender({ value: 'another conversation', paused: true, session: 'two' });
    expect(hook.result.current).toBe('another conversation');
    hook.rerender({ value: 'latest', paused: false, session: 'two' });
    expect(hook.result.current).toBe('latest');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('shares one second clock, stops while hidden and restores elapsed time on wake', () => {
    const hook = renderHook(() => [useNow(true), useNow(true)]);
    expect(vi.getTimerCount()).toBe(1);
    const before = hook.result.current[0];
    act(() => {
      hidden = true;
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(vi.getTimerCount()).toBe(0);
    act(() => vi.advanceTimersByTime(60_000));
    act(() => {
      hidden = false;
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(hook.result.current[0]).toBeGreaterThanOrEqual(before + 60_000);
    expect(hook.result.current[0]).toBe(hook.result.current[1]);
    expect(vi.getTimerCount()).toBe(1);
    hook.unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
