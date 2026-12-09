import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

type Handler = (message: IPCMessage) => void;
const handlers = new Map<string, Handler>();
const sendRaw = vi.fn<(type: string, payload?: Record<string, unknown>) => boolean>(() => true);
const send = vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>();
const subscribe = vi.fn((type: string, handler: Handler) => {
  handlers.set(type, handler);
  return () => handlers.delete(type);
});
const bridge = { isConnected: true, send, sendRaw, subscribe };
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { LEASE_RENEW_MS, readChatMessages, useOfficeChat } from '../useOfficeChat';

let visibility: DocumentVisibilityState = 'visible';

function setVisibility(state: DocumentVisibilityState) {
  visibility = state;
  document.dispatchEvent(new Event('visibilitychange'));
}

function push(messages: unknown[]) {
  handlers.get('OFFICE_CHAT')?.({ type: 'OFFICE_CHAT', payload: { messages } } as unknown as IPCMessage);
}

function leases(): unknown[] {
  return sendRaw.mock.calls.filter(([type]) => type === 'WATCH_OFFICE_CHAT').map(([, payload]) => payload?.watching);
}

describe('useOfficeChat', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    handlers.clear();
    sendRaw.mockClear();
    send.mockReset();
    visibility = 'visible';
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => visibility });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('holds a lease while the page is in view, renews it, and ends it when hidden or closed', () => {
    const { unmount } = renderHook(() => useOfficeChat(() => undefined));
    expect(leases()).toEqual([true]);
    act(() => {
      vi.advanceTimersByTime(LEASE_RENEW_MS);
    });
    expect(leases()).toEqual([true, true]);
    act(() => setVisibility('hidden'));
    expect(leases()).toEqual([true, true, false]);
    act(() => {
      vi.advanceTimersByTime(LEASE_RENEW_MS * 3);
    });
    expect(leases()).toEqual([true, true, false]);
    act(() => setVisibility('visible'));
    expect(leases()).toEqual([true, true, false, true]);
    unmount();
    expect(leases()).toEqual([true, true, false, true, false]);
  });

  it('hands each line to the page once, the user\'s own included', async () => {
    const heard = vi.fn();
    const { result } = renderHook(() => useOfficeChat(heard));
    const mine = { id: 7, user: 'ayse', text: 'selam', at: 1 };
    send.mockResolvedValueOnce({ message: mine });
    await act(async () => {
      await expect(result.current.say('selam')).resolves.toEqual({ message: mine });
    });
    expect(send).toHaveBeenCalledWith('SEND_OFFICE_CHAT', { text: 'selam' });
    // The same line comes again as a push, with another one.
    act(() => push([mine, { id: 8, user: 'can', text: 'merhaba', at: 2 }, { id: 'bad' }]));
    act(() => push([{ id: 8, user: 'can', text: 'merhaba', at: 2 }]));
    expect(heard.mock.calls.map(([message]) => message.id)).toEqual([7, 8]);

    send.mockResolvedValueOnce({ refused: 'tooFast', reason: 'slow down' });
    await act(async () => {
      await expect(result.current.say('again')).resolves.toEqual({ refused: 'tooFast' });
    });
    expect(heard).toHaveBeenCalledTimes(2);
  });

  it('reads only the messages it understands', () => {
    expect(readChatMessages(null)).toEqual([]);
    expect(readChatMessages({ messages: 'no' })).toEqual([]);
    expect(readChatMessages({ messages: [{ id: 1, user: 'a', text: 'b', at: 2, later: true }, { id: 2 }] }))
      .toEqual([{ id: 1, user: 'a', text: 'b', at: 2, later: true }]);
  });
});
