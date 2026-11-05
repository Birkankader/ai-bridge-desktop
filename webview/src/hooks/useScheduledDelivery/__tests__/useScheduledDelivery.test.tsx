import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { MessageType } from '@/shared';

const ctx = { currentSessionId: 'sess-a' as string | null, inputMode: 'ask_before_edit' };
type Handler = (message: { type: string; payload: Record<string, unknown>; timestamp: number }) => void;
const handlers = new Map<string, Handler>();
const subscribeMock = vi.fn((type: string, handler: Handler) => {
  handlers.set(type, handler);
  return () => { handlers.delete(type); };
});
const sendRawMock = vi.fn();
const sendMessageMock = vi.fn<(...args: unknown[]) => Promise<boolean>>();
const navigateToSessionMock = vi.fn((sessionId: string) => { ctx.currentSessionId = sessionId; });
function emit(payload: Record<string, unknown>) {
  const handler = handlers.get(MessageType.DELIVER_SCHEDULED_MESSAGE);
  if (!handler) throw new Error('no delivery handler');
  act(() => handler({ type: MessageType.DELIVER_SCHEDULED_MESSAGE, payload, timestamp: 0 }));
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}
const flush = () => act(async () => { await Promise.resolve(); });
const delivery = (id = 'r1', sessionId = 'sess-a') => ({ id, sessionId, message: `message ${id}` });

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ sendRaw: sendRawMock, subscribe: subscribeMock }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ ...ctx, navigateToSession: navigateToSessionMock }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ sendMessage: sendMessageMock }),
}));
import { useScheduledDelivery } from '../useScheduledDelivery';

beforeEach(() => {
  vi.clearAllMocks();
  handlers.clear();
  sendRawMock.mockReset();
  sendMessageMock.mockReset().mockResolvedValue(true);
  ctx.currentSessionId = 'sess-a';
  ctx.inputMode = 'ask_before_edit';
});

describe('useScheduledDelivery', () => {
  it('subscribes once and unsubscribes on unmount', () => {
    const { unmount } = renderHook(() => useScheduledDelivery());
    expect(subscribeMock).toHaveBeenCalledWith(MessageType.DELIVER_SCHEDULED_MESSAGE, expect.any(Function));
    unmount();
    expect(handlers.size).toBe(0);
  });

  it('waits for admitted SEND before notifying delivery with no request awaiting an ACK', async () => {
    const admission = deferred<boolean>();
    sendMessageMock.mockReturnValueOnce(admission.promise);
    renderHook(() => useScheduledDelivery());
    emit(delivery());
    expect(sendMessageMock).toHaveBeenCalledWith('message r1', 'ask_before_edit', undefined, undefined, { scheduledMessageId: 'r1' });
    expect(sendRawMock).not.toHaveBeenCalled();
    await act(async () => { admission.resolve(true); });
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, { id: 'r1', sessionId: 'sess-a' });
  });

  it.each([true, false, undefined])('switches to the correct session despite a stale needsSessionSwitch hint (%s)', async (hint) => {
    const { rerender } = renderHook(() => useScheduledDelivery());
    emit({ ...delivery('r2', 'sess-b'), needsSessionSwitch: hint });
    expect(navigateToSessionMock).toHaveBeenCalledExactlyOnceWith('sess-b');
    expect(sendMessageMock).not.toHaveBeenCalled();
    act(() => rerender());
    await flush();
    expect(sendMessageMock).toHaveBeenCalledExactlyOnceWith('message r2', 'ask_before_edit', undefined, undefined, { scheduledMessageId: 'r2' });
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, { id: 'r2', sessionId: 'sess-b' });
  });

  it('does not navigate when the requested session is already current', async () => {
    renderHook(() => useScheduledDelivery());
    emit({ ...delivery(), needsSessionSwitch: true });
    await flush();
    expect(navigateToSessionMock).not.toHaveBeenCalled();
    expect(sendMessageMock).toHaveBeenCalledOnce();
  });

  it('ignores duplicate pushes during navigation and admission, then retries only the notification', async () => {
    const admission = deferred<boolean>();
    sendMessageMock.mockReturnValueOnce(admission.promise);
    const { rerender } = renderHook(() => useScheduledDelivery());
    const payload = delivery('r3', 'sess-b');
    emit(payload);
    emit(payload);
    act(() => rerender());
    emit(payload);
    expect(sendMessageMock).toHaveBeenCalledOnce();
    expect(sendRawMock).not.toHaveBeenCalled();
    await act(async () => { admission.resolve(true); });
    emit(payload);
    expect(sendMessageMock).toHaveBeenCalledOnce();
    expect(sendRawMock).toHaveBeenCalledTimes(2);
  });

  it('sends two runs of one repeating reservation, told apart by their occurrence', async () => {
    renderHook(() => useScheduledDelivery());
    emit({ ...delivery(), occurrence: '2031-01-01T06:00:00.000Z' });
    await flush();
    emit({ ...delivery(), occurrence: '2031-01-02T06:00:00.000Z' });
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    expect(sendRawMock).toHaveBeenNthCalledWith(1, MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'r1', sessionId: 'sess-a', occurrence: '2031-01-01T06:00:00.000Z',
    });
    expect(sendRawMock).toHaveBeenNthCalledWith(2, MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'r1', sessionId: 'sess-a', occurrence: '2031-01-02T06:00:00.000Z',
    });
  });

  it('lets go of an older run once a later one is admitted, so the record does not grow with every run', async () => {
    renderHook(() => useScheduledDelivery());
    emit({ ...delivery(), occurrence: '2031-01-01T06:00:00.000Z' });
    await flush();
    emit({ ...delivery(), occurrence: '2031-01-02T06:00:00.000Z' });
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    // The later run is still remembered: its repeated push only answers again.
    emit({ ...delivery(), occurrence: '2031-01-02T06:00:00.000Z' });
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    // The older one is not (it can never be pushed again, so nothing keeps its key).
    emit({ ...delivery(), occurrence: '2031-01-01T06:00:00.000Z' });
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(3);
  });

  it('sends one run once when its push repeats, and answers again with the same occurrence', async () => {
    renderHook(() => useScheduledDelivery());
    const run = { ...delivery(), occurrence: 'now:abc' };
    emit(run);
    await flush();
    emit(run);
    await flush();
    expect(sendMessageMock).toHaveBeenCalledOnce();
    expect(sendRawMock).toHaveBeenCalledTimes(2);
    expect(sendRawMock).toHaveBeenLastCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'r1', sessionId: 'sess-a', occurrence: 'now:abc',
    });
  });

  it('echoes the occurrence on a refused send too', async () => {
    sendMessageMock.mockResolvedValueOnce(false);
    renderHook(() => useScheduledDelivery());
    emit({ ...delivery(), occurrence: 'now:abc' });
    await flush();
    expect(sendRawMock).toHaveBeenCalledExactlyOnceWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'r1', sessionId: 'sess-a', occurrence: 'now:abc', delivered: false,
    });
  });

  it.each(['false', 'rejected'])('retains the reservation on %s admission and allows a later redelivery', async (failure) => {
    if (failure === 'false') sendMessageMock.mockResolvedValueOnce(false);
    else sendMessageMock.mockRejectedValueOnce(new Error('bridge disconnected'));
    renderHook(() => useScheduledDelivery());
    emit(delivery());
    await flush();
    expect(sendRawMock).toHaveBeenCalledExactlyOnceWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'r1', sessionId: 'sess-a', delivered: false,
    });
    emit(delivery());
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    expect(sendRawMock).toHaveBeenLastCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, { id: 'r1', sessionId: 'sess-a' });
  });

  it('does not confuse successful admission in one session with an identical reservation id elsewhere', async () => {
    const { rerender } = renderHook(() => useScheduledDelivery());
    emit(delivery());
    await flush();
    emit(delivery('r1', 'sess-b'));
    act(() => rerender());
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    expect(sendRawMock).toHaveBeenLastCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, { id: 'r1', sessionId: 'sess-b' });
  });

  it('retains both reservations when another delivery arrives before admission finishes', async () => {
    const admission = deferred<boolean>();
    sendMessageMock.mockReturnValueOnce(admission.promise);
    const { rerender } = renderHook(() => useScheduledDelivery());
    emit(delivery('first'));
    emit(delivery('second', 'sess-b'));
    expect(sendMessageMock).toHaveBeenCalledOnce();
    expect(navigateToSessionMock).not.toHaveBeenCalled();
    await act(async () => { admission.resolve(true); });
    expect(navigateToSessionMock).toHaveBeenCalledWith('sess-b');
    act(() => rerender());
    await flush();
    expect(sendMessageMock).toHaveBeenCalledTimes(2);
    expect(sendRawMock).toHaveBeenCalledTimes(2);
  });

  it('never resends an admitted prompt when its one-way notification throws', async () => {
    sendRawMock.mockImplementationOnce(() => { throw new Error('connection lost'); });
    renderHook(() => useScheduledDelivery());
    emit(delivery());
    await flush();
    emit(delivery());
    expect(sendMessageMock).toHaveBeenCalledOnce();
    expect(sendRawMock).toHaveBeenCalledTimes(2);
  });

  it('acknowledges the original target if the user navigates while admission is pending', async () => {
    const admission = deferred<boolean>();
    sendMessageMock.mockReturnValueOnce(admission.promise);
    const { rerender } = renderHook(() => useScheduledDelivery());
    emit(delivery());
    ctx.currentSessionId = 'other-chat';
    act(() => rerender());
    await act(async () => { admission.resolve(true); });
    expect(sendRawMock).toHaveBeenCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, { id: 'r1', sessionId: 'sess-a' });
    expect(navigateToSessionMock).not.toHaveBeenCalled();
  });

  it.each([undefined, '', '   ', 42])('ignores malformed or empty message %s', (message) => {
    renderHook(() => useScheduledDelivery());
    emit({ id: 'r4', sessionId: 'sess-a', message });
    expect(sendMessageMock).not.toHaveBeenCalled();
    expect(sendRawMock).not.toHaveBeenCalled();
  });
});
