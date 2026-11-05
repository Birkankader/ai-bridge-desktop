import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type RuntimeTaskSnapshot } from '@/shared';
import { useRuntimeTask } from '../useRuntimeTask';

const mocks = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(), listener: null as null | ((message: IPCMessage) => void), connected: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: mocks.connected }) }));
const queued = { id: 'q1', sessionId: 'new-session', workingDir: '/project', state: 'queued' as const, createdAt: 0 };

describe('runtime task state', () => {
  beforeEach(() => {
    vi.clearAllMocks(); mocks.connected = true;
    mocks.subscribe.mockImplementation((_type, listener) => { mocks.listener = listener; return () => {}; });
    mocks.send.mockResolvedValue({ limit: 2, tasks: [] });
  });
  const push = async (snapshot: RuntimeTaskSnapshot) => { await act(async () => { mocks.listener?.({ type: MessageType.TASK_QUEUE_CHANGED, payload: { ...snapshot }, timestamp: 0 }); }); };

  it('restores queued work on reconnect without requesting CPU samples', async () => {
    mocks.send.mockResolvedValue({ limit: 2, tasks: [queued] });
    const { result } = renderHook(() => useRuntimeTask('new-session'));
    await act(async () => { await Promise.resolve(); });
    expect(result.current.task).toEqual(queued);
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_RUNTIME_TASKS, { sessionId: 'new-session' });
    expect(mocks.send).not.toHaveBeenCalledWith(MessageType.GET_RUNTIME_RESOURCES);
  });

  it('asks for nothing until there is a session', async () => {
    const { rerender } = renderHook(({ sessionId }) => useRuntimeTask(sessionId), { initialProps: { sessionId: null as string | null } });
    await act(async () => { await Promise.resolve(); });
    expect(mocks.send).not.toHaveBeenCalled();
    expect(mocks.subscribe).toHaveBeenCalledWith(MessageType.TASK_QUEUE_CHANGED, expect.any(Function));

    rerender({ sessionId: 'new-session' });
    await act(async () => { await Promise.resolve(); });
    expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.GET_RUNTIME_TASKS, { sessionId: 'new-session' });
  });

  it('keeps a new session queued until admission and clears it on cancel', async () => {
    const { result, rerender } = renderHook(({ sessionId }) => useRuntimeTask(sessionId), { initialProps: { sessionId: '' } });
    await push({ limit: 1, tasks: [queued] });
    expect(result.current.task).toBeNull();
    rerender({ sessionId: 'new-session' }); expect(result.current.task?.state).toBe('queued');
    await push({ limit: 1, tasks: [{ ...queued, state: 'running' }] }); expect(result.current.task?.state).toBe('running');
    await push({ limit: 1, tasks: [], changedTask: { ...queued, state: 'cancelled' } });
    expect(result.current.task).toBeNull(); expect(result.current.changedTask?.state).toBe('cancelled');
  });

  it('does not overwrite a newer queue event with a stale initial request', async () => {
    let finish!: (snapshot: RuntimeTaskSnapshot) => void;
    mocks.send.mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    const { result } = renderHook(() => useRuntimeTask('new-session'));
    await push({ limit: 1, tasks: [queued] });
    await act(async () => { finish({ limit: 2, tasks: [] }); });
    expect(result.current.task).toEqual(queued);
  });

  it('exposes the pending send alongside the active turn instead of hiding either', async () => {
    const active = { ...queued, id: 'active', state: 'running' as const };
    const pending = { ...queued, userMessageId: 'msg-next' };
    const { result } = renderHook(() => useRuntimeTask('new-session'));
    await push({ limit: 1, tasks: [active, pending] });
    expect(result.current.task).toEqual(active);
    expect(result.current.pendingTask).toEqual(pending);
  });

  it('restores all queued previews and preserves backend ordering', async () => {
    const first = { ...queued, userMessageId: 'first' }, second = { ...queued, id: 'q2', userMessageId: 'second' };
    mocks.send.mockResolvedValue({ limit: 2, tasks: [second, first], queuedMessages: [
      { sessionId: 'new-session', userMessageId: 'first', content: 'First' },
      { sessionId: 'new-session', userMessageId: 'second', content: 'Second' },
    ] });
    const { result } = renderHook(() => useRuntimeTask('new-session'));
    await act(async () => { await Promise.resolve(); });
    expect(result.current.pendingTasks.map(task => task.userMessageId)).toEqual(['second', 'first']);
    expect(result.current.queuedMessages.map(message => message.content)).toEqual(['First', 'Second']);
  });
  describe('load failure', () => {
    beforeEach(() => { vi.spyOn(console, 'warn').mockImplementation(() => {}); });
    afterEach(() => { vi.restoreAllMocks(); });

    it('exposes the error when GET_RUNTIME_TASKS is rejected', async () => {
      mocks.send.mockRejectedValue(new Error('No bridge available'));
      const { result } = renderHook(() => useRuntimeTask('new-session'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.loadError).toBe('No bridge available');
    });

    it('re-requests the tasks on reloadRuntimeTasks and clears the error on success', async () => {
      mocks.send.mockRejectedValueOnce(new Error('boom'));
      const { result } = renderHook(() => useRuntimeTask('new-session'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.loadError).toBe('boom');
      expect(mocks.send).toHaveBeenCalledTimes(1);

      mocks.send.mockResolvedValue({ limit: 2, tasks: [queued] });
      await act(async () => { result.current.reloadRuntimeTasks(); });
      await act(async () => { await Promise.resolve(); });

      expect(mocks.send).toHaveBeenCalledTimes(2);
      expect(mocks.send).toHaveBeenLastCalledWith(MessageType.GET_RUNTIME_TASKS, { sessionId: 'new-session' });
      expect(result.current.loadError).toBeNull();
      expect(result.current.task).toEqual(queued);
    });

    it('hides the previous error as soon as a reload starts', async () => {
      mocks.send.mockRejectedValueOnce(new Error('boom'));
      const { result } = renderHook(() => useRuntimeTask('new-session'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.loadError).toBe('boom');

      mocks.send.mockImplementation(() => new Promise(() => {}));
      act(() => { result.current.reloadRuntimeTasks(); });
      expect(result.current.loadError).toBeNull();
    });

    it('ignores a rejection that arrives after unmount', async () => {
      let fail!: (error: Error) => void;
      mocks.send.mockImplementation(() => new Promise((_resolve, reject) => { fail = reject; }));
      const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
      const { unmount } = renderHook(() => useRuntimeTask('new-session'));
      unmount();
      await act(async () => { fail(new Error('late')); await Promise.resolve(); });
      expect(console.warn).not.toHaveBeenCalled();
      expect(consoleError).not.toHaveBeenCalled();
    });

    it('clears the error on disconnect (the connection banner owns that state)', async () => {
      mocks.send.mockRejectedValue(new Error('boom'));
      const { result, rerender } = renderHook(() => useRuntimeTask('new-session'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.loadError).toBe('boom');

      mocks.connected = false;
      rerender();
      expect(result.current.loadError).toBeNull();
    });

    it('does not show an error for a successful request that carries no tasks', async () => {
      mocks.send.mockResolvedValue({});
      const { result } = renderHook(() => useRuntimeTask('new-session'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.loadError).toBeNull();
    });
  });
  describe('messages held from before a restart', () => {
    const held = (id: string, sessionId = 'chat') => ({ sessionId, userMessageId: id, content: id, queuedAt: 'q', heldAt: 'h' });
    let listeners: Map<string, (message: IPCMessage) => void>;
    const emit = async (type: string, payload: Record<string, unknown>) => {
      await act(async () => { listeners.get(type)?.({ type, payload, timestamp: 0 }); });
    };
    beforeEach(() => {
      listeners = new Map();
      mocks.subscribe.mockImplementation((type: string, listener: (message: IPCMessage) => void) => { listeners.set(type, listener); return () => {}; });
    });

    it('reads them with the tasks and follows the pushes for its own chat only', async () => {
      mocks.send.mockResolvedValue({ limit: 2, tasks: [], heldMessages: [held('a'), held('b')] });
      const { result } = renderHook(() => useRuntimeTask('chat'));
      await act(async () => { await Promise.resolve(); });
      expect(result.current.heldMessages.map(item => item.userMessageId)).toEqual(['a', 'b']);
      await emit(MessageType.NATIVE_HELD_MESSAGES, { sessionId: 'another', heldMessages: [] });
      expect(result.current.heldMessages).toHaveLength(2);
      await emit(MessageType.NATIVE_HELD_MESSAGES, { sessionId: 'chat', heldMessages: [held('b')] });
      expect(result.current.heldMessages.map(item => item.userMessageId)).toEqual(['b']);
      await emit(MessageType.NATIVE_HELD_MESSAGES, { sessionId: 'chat', heldMessages: [] });
      expect(result.current.heldMessages).toEqual([]);
    });

    it('has none when the core lists none, and none of another chat after a switch', async () => {
      mocks.send.mockResolvedValueOnce({ limit: 2, tasks: [], heldMessages: [held('a')] });
      const { result, rerender } = renderHook(({ id }) => useRuntimeTask(id), { initialProps: { id: 'chat' } });
      await act(async () => { await Promise.resolve(); });
      expect(result.current.heldMessages).toHaveLength(1);
      mocks.send.mockResolvedValue({ limit: 2, tasks: [] });
      rerender({ id: 'other' });
      await act(async () => { await Promise.resolve(); });
      expect(result.current.heldMessages).toEqual([]);
    });
  });

});
