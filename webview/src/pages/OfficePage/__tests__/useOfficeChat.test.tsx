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

import {
  HISTORY_MAX,
  LEASE_RENEW_MS,
  mergeLines,
  readChatInteractions,
  readChatMessages,
  useOfficeChat,
  useOfficeChatHistory,
} from '../useOfficeChat';

let visibility: DocumentVisibilityState = 'visible';

function setVisibility(state: DocumentVisibilityState) {
  visibility = state;
  document.dispatchEvent(new Event('visibilitychange'));
}

function push(messages: unknown[], recent = false) {
  const payload = recent ? { messages, recent: true } : { messages };
  handlers.get('OFFICE_CHAT')?.({ type: 'OFFICE_CHAT', payload } as unknown as IPCMessage);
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

  it("hands each interaction to the page once, apart from the lines, the user's own included", async () => {
    const heard = vi.fn();
    const done = vi.fn();
    const { result } = renderHook(() => useOfficeChat(heard, done));
    const mine = { id: 9, user: 'ayse', kind: 'drink', target: 'cooler', at: 5 };
    send.mockResolvedValueOnce({ interaction: mine });
    await act(async () => {
      await expect(result.current.interact('drink', 'cooler')).resolves.toEqual({ interaction: mine });
    });
    expect(send).toHaveBeenCalledWith('INTERACT_IN_OFFICE', { kind: 'drink', target: 'cooler' });
    act(() => push([mine, { id: 10, user: 'can', kind: 'watch', target: 'window.0', at: 6 }, { id: 11, user: 'can', text: 'hey', at: 7 }]));
    expect(done.mock.calls.map(([interaction]) => interaction.id)).toEqual([9, 10]);
    expect(heard.mock.calls.map(([message]) => message.id)).toEqual([11]);

    send.mockResolvedValueOnce({ refused: 'tooFast', reason: 'slow down' });
    await act(async () => {
      await expect(result.current.interact('drink', 'cooler')).resolves.toEqual({ refused: 'tooFast' });
    });
    expect(done).toHaveBeenCalledTimes(2);
  });

  it('keeps the lines of a recent push as history: they are never bubbles, then or later', () => {
    const heard = vi.fn();
    renderHook(() => useOfficeChat(heard));
    const before = { id: 3, user: 'can', text: 'said before', at: 1 };
    act(() => push([before], true));
    act(() => push([before, { id: 4, user: 'can', text: 'now', at: 2 }]));
    expect(heard.mock.calls.map(([message]) => message.id)).toEqual([4]);
  });

  it('tells an interaction from a line', () => {
    const payload = { messages: [{ id: 1, user: 'a', text: 'b', at: 2 }, { id: 2, user: 'a', kind: 'watch', target: 'window.1', at: 3 }, { id: 3 }] };
    expect(readChatMessages(payload).map(message => message.id)).toEqual([1]);
    expect(readChatInteractions(payload)).toEqual([{ id: 2, user: 'a', kind: 'watch', target: 'window.1', at: 3 }]);
  });

  it('reads only the messages it understands', () => {
    expect(readChatMessages(null)).toEqual([]);
    expect(readChatMessages({ messages: 'no' })).toEqual([]);
    expect(readChatMessages({ messages: [{ id: 1, user: 'a', text: 'b', at: 2, later: true }, { id: 2 }] }))
      .toEqual([{ id: 1, user: 'a', text: 'b', at: 2, later: true }]);
  });
});

describe('useOfficeChatHistory', () => {
  beforeEach(() => {
    handlers.clear();
    send.mockReset();
  });

  const line = (id: number, user = 'can') => ({ id, user, text: `line ${id}`, at: id });

  it('starts with what the core heard, adds what comes, and counts what others said while closed', async () => {
    send.mockResolvedValueOnce({ messages: [line(2), line(1)] });
    const { result, rerender } = renderHook(
      ({ open }) => useOfficeChatHistory('http://office:7420', 'ayse', open),
      { initialProps: { open: false } },
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenCalledWith('GET_OFFICE_CHAT');
    expect(result.current.lines.map(l => l.id)).toEqual([1, 2]);
    expect(result.current.unread).toBe(0);

    // A line again, the user's own, an interaction and a line of someone else's.
    act(() => push([line(2), line(3, 'ayse'), { id: 4, user: 'can', kind: 'drink', target: 'cooler', at: 4 }, line(5)]));
    expect(result.current.lines.map(l => l.id)).toEqual([1, 2, 3, 5]);
    expect(result.current.unread).toBe(1);
    // What the server kept from before is history, not news.
    act(() => push([line(0)], true));
    expect(result.current.lines.map(l => l.id)).toEqual([0, 1, 2, 3, 5]);
    expect(result.current.unread).toBe(1);

    rerender({ open: true });
    expect(result.current.unread).toBe(0);
    act(() => push([line(6)]));
    expect(result.current.unread).toBe(0);
    rerender({ open: false });
    act(() => push([line(7)]));
    expect(result.current.unread).toBe(1);
  });

  it('is emptied while the office is off and read again for another server', async () => {
    send.mockResolvedValue({ messages: [line(1)] });
    const { result, rerender } = renderHook(
      ({ source }: { source: string | null }) => useOfficeChatHistory(source, 'ayse', false),
      { initialProps: { source: 'http://a' as string | null } },
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(result.current.lines).toHaveLength(1);
    rerender({ source: null });
    expect(result.current.lines).toEqual([]);
    expect(send).toHaveBeenCalledTimes(1);
    rerender({ source: 'http://b' });
    await act(async () => {
      await Promise.resolve();
    });
    expect(send).toHaveBeenCalledTimes(2);
    expect(result.current.lines).toHaveLength(1);
  });

  it('keeps each line once, in the order said, the newest at most', () => {
    expect(mergeLines([line(3), line(1)], [line(2), line(3)]).map(l => l.id)).toEqual([1, 2, 3]);
    const many = Array.from({ length: HISTORY_MAX + 5 }, (_, i) => line(i));
    const kept = mergeLines([], many);
    expect(kept).toHaveLength(HISTORY_MAX);
    expect(kept[0].id).toBe(5);
  });
});
