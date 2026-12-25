import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import type { ReactNode } from 'react';
import { MessageType, ScheduledMessageKind, type ScheduledMessage } from '@/shared';

// ── Mutable context read by the mocked hooks ─────────────────────────────────
const ctx = { currentSessionId: 'sess-a' as string | null };

type Handler = (message: { type: string; payload: Record<string, unknown>; timestamp: number }) => void;
const handlers = new Map<string, Handler>();
const unsubscribe = vi.fn();
const subscribeMock = vi.fn((type: string, handler: Handler) => {
  handlers.set(type, handler);
  return unsubscribe;
});
const sendMock = vi.fn((type: string, _payload?: Record<string, unknown>) => {
  if (type === MessageType.GET_SCHEDULED_MESSAGES) {
    return Promise.resolve({ schedules: initialSchedules });
  }
  return Promise.resolve({});
});
let initialSchedules: ScheduledMessage[] = [];

function emit(type: string, payload: Record<string, unknown>) {
  const h = handlers.get(type);
  if (!h) throw new Error(`no handler for ${type}`);
  act(() => h({ type, payload, timestamp: 0 }));
}

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: sendMock, subscribe: subscribeMock, isConnected: true }),
}));
const { toastErrorMock } = vi.hoisted(() => ({ toastErrorMock: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: { error: toastErrorMock } }));
vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string, o?: { error?: string }) => (o?.error ? `${key}: ${o.error}` : key) }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: ctx.currentSessionId }),
}));

import {
  ScheduledMessagesProvider,
  useScheduledMessages,
} from '../ScheduledMessagesContext';

function wrapper({ children }: { children: ReactNode }) {
  return <ScheduledMessagesProvider>{children}</ScheduledMessagesProvider>;
}

function res(id: string, sessionId = 'sess-a'): ScheduledMessage {
  return {
    id,
    sessionId,
    sendAt: '2031-01-01T00:00:00.000Z',
    message: `msg ${id}`,
    kind: ScheduledMessageKind.USER_SCHEDULED,
    createdAt: '2030-12-31T00:00:00.000Z',
  };
}

beforeEach(() => {
  handlers.clear();
  sendMock.mockClear();
  toastErrorMock.mockClear();
  subscribeMock.mockClear();
  ctx.currentSessionId = 'sess-a';
  initialSchedules = [];
});

describe('ScheduledMessagesContext', () => {
  it('requests GET_SCHEDULED_MESSAGES for the current session on mount', () => {
    renderHook(() => useScheduledMessages(), { wrapper });
    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_SCHEDULED_MESSAGES, { sessionId: 'sess-a' });
  });

  it('seeds reservations from the GET response', async () => {
    initialSchedules = [res('r1'), res('r2')];
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    // The GET promise resolves on a microtask; flush it.
    await act(async () => { await Promise.resolve(); });
    expect(result.current.reservations.map((r) => r.id)).toEqual(['r1', 'r2']);
  });

  it('updates reservations from a SCHEDULED_MESSAGE_UPDATED for this session', () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    emit(MessageType.SCHEDULED_MESSAGE_UPDATED, { sessionId: 'sess-a', schedules: [res('r9')] });
    expect(result.current.reservations.map((r) => r.id)).toEqual(['r9']);
  });

  it('ignores a SCHEDULED_MESSAGE_UPDATED for a different session', () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    emit(MessageType.SCHEDULED_MESSAGE_UPDATED, { sessionId: 'sess-OTHER', schedules: [res('x')] });
    expect(result.current.reservations).toEqual([]);
  });

  it('cancel(id) sends CANCEL_SCHEDULED_MESSAGE for the session', () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    act(() => result.current.cancel('r1'));
    expect(sendMock).toHaveBeenCalledWith(MessageType.CANCEL_SCHEDULED_MESSAGE, {
      sessionId: 'sess-a',
      id: 'r1',
    });
  });

  it('runNow(id) sends RUN_SCHEDULED_MESSAGE and shows the core\'s reason when it is refused', async () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    act(() => result.current.runNow('r1'));
    expect(sendMock).toHaveBeenCalledWith(MessageType.RUN_SCHEDULED_MESSAGE, {
      sessionId: 'sess-a',
      id: 'r1',
    });
    expect(toastErrorMock).not.toHaveBeenCalled();

    sendMock.mockImplementationOnce(() => Promise.reject(new Error('No window can send it now.')));
    await act(async () => result.current.runNow('r1'));
    expect(toastErrorMock).toHaveBeenCalledWith(
      'scheduledMessages.runNowFailed: No window can send it now.',
    );
  });

  it('setPaused says why when it is refused', async () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    sendMock.mockImplementationOnce(() => Promise.reject(new Error('nope')));
    await act(async () => result.current.setPaused('r1', true));
    expect(toastErrorMock).toHaveBeenCalledWith('scheduledMessages.pauseFailed: nope');
  });

  it('setPaused(id, paused) sends UPDATE_SCHEDULED_MESSAGE with paused', () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    act(() => result.current.setPaused('r1', true));
    expect(sendMock).toHaveBeenCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, {
      sessionId: 'sess-a',
      id: 'r1',
      paused: true,
    });
    act(() => result.current.setPaused('r1', false));
    expect(sendMock).toHaveBeenLastCalledWith(MessageType.UPDATE_SCHEDULED_MESSAGE, {
      sessionId: 'sess-a',
      id: 'r1',
      paused: false,
    });
  });

  it('opens the panel on arrival at the chat it was asked for, and only that once', () => {
    ctx.currentSessionId = null;
    const { result, rerender } = renderHook(() => useScheduledMessages(), { wrapper });
    act(() => result.current.openPanelIn('sess-b'));
    expect(result.current.panelOpen).toBe(false);
    ctx.currentSessionId = 'sess-b';
    rerender();
    expect(result.current.panelOpen).toBe(true);
    // Another chat, and a later way back to the same one, open as any chat does.
    ctx.currentSessionId = 'sess-a';
    rerender();
    expect(result.current.panelOpen).toBe(false);
    ctx.currentSessionId = 'sess-b';
    rerender();
    expect(result.current.panelOpen).toBe(false);
  });

  it('forgets the chat it was asked for when the window goes to another one', () => {
    ctx.currentSessionId = null;
    const { result, rerender } = renderHook(() => useScheduledMessages(), { wrapper });
    act(() => result.current.openPanelIn('sess-b'));
    ctx.currentSessionId = 'sess-a';
    rerender();
    ctx.currentSessionId = 'sess-b';
    rerender();
    expect(result.current.panelOpen).toBe(false);
  });

  it('does not overwrite a live reservation with an older pending GET response', async () => {
    let resolveGet!: (value: { schedules: ScheduledMessage[] }) => void;
    sendMock.mockImplementationOnce(() => new Promise((resolve) => { resolveGet = resolve; }));
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    emit(MessageType.SCHEDULED_MESSAGE_UPDATED, { sessionId: 'sess-a', schedules: [res('live')] });
    await act(async () => resolveGet({ schedules: [] }));
    expect(result.current.reservations.map((item) => item.id)).toEqual(['live']);
  });

  it('ignores a previous session GET that resolves after switching sessions', async () => {
    let resolveOld!: (value: { schedules: ScheduledMessage[] }) => void;
    sendMock.mockImplementationOnce(() => new Promise((resolve) => { resolveOld = resolve; }));
    const { result, rerender } = renderHook(() => useScheduledMessages(), { wrapper });
    ctx.currentSessionId = 'sess-b';
    initialSchedules = [res('new', 'sess-b')];
    await act(async () => rerender());
    await act(async () => resolveOld({ schedules: [res('old')] }));
    expect(result.current.reservations.map((item) => item.id)).toEqual(['new']);
  });

  it('open/close panel and start/stop edit toggle their state', () => {
    const { result } = renderHook(() => useScheduledMessages(), { wrapper });
    expect(result.current.panelOpen).toBe(false);
    act(() => result.current.openPanel());
    expect(result.current.panelOpen).toBe(true);
    act(() => result.current.closePanel());
    expect(result.current.panelOpen).toBe(false);

    const r = res('r1');
    act(() => result.current.startEdit(r));
    expect(result.current.editing?.id).toBe('r1');
    act(() => result.current.stopEdit());
    expect(result.current.editing).toBeNull();
  });
});
