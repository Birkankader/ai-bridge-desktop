import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { RuntimeTask } from '@/shared/runtime-resources';
import { RESTORE_TO_COMPOSER_EVENT, type RestoreToComposerDetail } from '@/pages/ChatPage/ChatInput/composerEvents';
import { STOPPED_RETURN_TIMEOUT_MS, useStoppedMessageReturn } from '../useStoppedMessageReturn';

type Handler = (message: { payload?: Record<string, unknown> }) => void;

function fakeBridge(answer: (payload: Record<string, unknown>) => Promise<unknown>) {
  const handlers = new Map<string, Set<Handler>>();
  const send = vi.fn((type: MessageType, payload?: Record<string, unknown>) => {
    if (type !== MessageType.WITHDRAW_STOPPED_MESSAGE) return Promise.reject(new Error('unexpected'));
    return answer(payload ?? {});
  });
  const bridge = {
    send: send as unknown as <T>(type: MessageType, payload?: Record<string, unknown>) => Promise<T>,
    subscribe: (type: MessageType, handler: Handler) => {
      const set = handlers.get(type) ?? new Set();
      set.add(handler);
      handlers.set(type, set);
      return () => { set.delete(handler); };
    },
  };
  const changed = async (task: Partial<RuntimeTask>) => {
    await act(async () => {
      for (const handler of handlers.get(MessageType.TASK_QUEUE_CHANGED) ?? []) {
        handler({ payload: { limit: 2, tasks: [], changedTask: { id: 't', sessionId: 's1', workingDir: '/w', createdAt: 0, ...task } } });
      }
      await Promise.resolve();
      await Promise.resolve();
    });
  };
  return { bridge, send, changed };
}

describe('useStoppedMessageReturn', () => {
  let restored: RestoreToComposerDetail[];
  const listen = (event: Event) => restored.push((event as CustomEvent<RestoreToComposerDetail>).detail);
  beforeEach(() => {
    restored = [];
    window.addEventListener(RESTORE_TO_COMPOSER_EVENT, listen);
  });
  afterEach(() => {
    window.removeEventListener(RESTORE_TO_COMPOSER_EVENT, listen);
    vi.useRealTimers();
  });

  it('puts a turn the core took back into the composer', async () => {
    const { bridge, send, changed } = fakeBridge(async () => ({ status: 'ok', content: 'Fix the bug', attachments: [{ type: 'file', fileName: 'a.txt', absolutePath: '/c/a.txt' }] }));
    const { result } = renderHook(() => useStoppedMessageReturn(bridge));
    act(() => result.current.track({ sessionId: 's1', workingDir: '/w', ids: ['u1'], queued: [] }));
    await changed({ userMessageId: 'u1', state: 'stopping', startedAt: 1 });
    expect(send).not.toHaveBeenCalled();
    await changed({ userMessageId: 'u1', state: 'cancelled', startedAt: 1 });
    expect(send).toHaveBeenCalledWith(MessageType.WITHDRAW_STOPPED_MESSAGE, { sessionId: 's1', workingDir: '/w', messageId: 'u1' });
    expect(restored).toEqual([{ sessionId: 's1', text: 'Fix the bug', attachments: [{ type: 'file', fileName: 'a.txt', absolutePath: '/c/a.txt' }] }]);
  });

  it('leaves a turn the model had answered where it is', async () => {
    const { bridge, changed } = fakeBridge(() => Promise.reject(new Error('The model had already answered (text_delta).')));
    const { result } = renderHook(() => useStoppedMessageReturn(bridge));
    act(() => result.current.track({ sessionId: 's1', workingDir: '/w', ids: ['u1'], queued: [] }));
    await changed({ userMessageId: 'u1', state: 'cancelled', startedAt: 1 });
    expect(restored).toEqual([]);
  });

  it('returns the running turn and the cancelled queue together, in the order they were sent', async () => {
    const { bridge, send, changed } = fakeBridge(async () => ({ content: 'first', attachments: [] }));
    const { result } = renderHook(() => useStoppedMessageReturn(bridge));
    const image = { type: 'image' as const, fileName: 'p.png', mimeType: 'image/png', base64: 'AAAA' };
    act(() => result.current.track({
      sessionId: 's1', workingDir: '/w', ids: ['u1', 'u2', 'u3'],
      queued: [
        { sessionId: 's1', userMessageId: 'u2', content: 'second', attachments: [image] },
        { sessionId: 's1', userMessageId: 'u3', content: 'third' },
      ],
    }));
    // The queue is cancelled at once; the running turn ends after it.
    await changed({ userMessageId: 'u3', state: 'cancelled' });
    await changed({ userMessageId: 'u2', state: 'cancelled' });
    expect(restored).toEqual([]);
    await changed({ userMessageId: 'u1', state: 'cancelled', startedAt: 1 });
    expect(send).toHaveBeenCalledTimes(1);
    expect(restored).toEqual([{ sessionId: 's1', text: 'first\n\nsecond\n\nthird', attachments: [image] }]);
  });

  it('ignores other chats and gives up on what never settles', async () => {
    vi.useFakeTimers();
    const { bridge, changed } = fakeBridge(async () => ({ content: 'mine', attachments: [] }));
    const { result } = renderHook(() => useStoppedMessageReturn(bridge));
    act(() => result.current.track({
      sessionId: 's1', workingDir: '/w', ids: ['u1', 'u2'],
      queued: [{ sessionId: 's1', userMessageId: 'u2', content: 'queued' }],
    }));
    await changed({ userMessageId: 'u2', state: 'cancelled', sessionId: 'other' });
    await changed({ userMessageId: 'u2', state: 'cancelled' });
    // u1 is never heard of again: what did settle still comes back.
    act(() => { vi.advanceTimersByTime(STOPPED_RETURN_TIMEOUT_MS); });
    expect(restored).toEqual([{ sessionId: 's1', text: 'queued', attachments: [] }]);
  });

  it('stops waiting for a send that was refused', async () => {
    const { bridge, changed } = fakeBridge(async () => ({ content: 'running', attachments: [] }));
    const { result } = renderHook(() => useStoppedMessageReturn(bridge));
    act(() => result.current.track({
      sessionId: 's1', workingDir: '/w', ids: ['u1', 'u2'],
      queued: [{ sessionId: 's1', userMessageId: 'u2', content: 'refused' }],
    }));
    await changed({ userMessageId: 'u1', state: 'cancelled', startedAt: 1 });
    expect(restored).toEqual([]);
    act(() => result.current.drop('s1', 'u2'));
    expect(restored).toEqual([{ sessionId: 's1', text: 'running', attachments: [] }]);
  });
});
