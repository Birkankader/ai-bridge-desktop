import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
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
});
