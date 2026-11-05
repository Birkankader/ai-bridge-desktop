import { act, renderHook, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType, type RuntimeTask } from '@/shared';
import { InputModeValues } from '@/types/chatInput';
import { useScheduledDelivery } from '@/hooks/useScheduledDelivery/useScheduledDelivery';
import { SCHEDULED_DELIVERY_USER_EVENT, type ScheduledDeliveryUserDetail } from '@/hooks/useScheduledDelivery/scheduledDeliveryEvent';
import { StreamErrorBanner } from '@/pages/ChatPage/StreamErrorBanner';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), sendRaw: vi.fn(), subscribe: vi.fn(),
  session: {
    currentSessionId: null as string | null, workingDirectory: '/project', inputMode: 'ask_before_edit', requestedInputMode: undefined,
    addNewSession: vi.fn(), setSessionState: vi.fn(), setInputMode: vi.fn(), setAutoModeAvailable: vi.fn(), syncEffectiveMode: vi.fn(), notifyAutoFallback: vi.fn(),
  },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, sendRaw: mocks.sendRaw, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
vi.mock('react-router-dom', () => ({ useLocation: () => ({ state: null }) }));

describe('chat admission queue integration', () => {
  let listeners: Map<string, Set<(message: IPCMessage) => void>>;
  let tasks: RuntimeTask[];
  let sequence: number;
  const emit = (type: string, payload: Record<string, unknown>) => listeners.get(type)?.forEach((listener) => listener({ type, payload, timestamp: Date.now() }));
  const pushTasks = (changedTask?: RuntimeTask) => emit(MessageType.TASK_QUEUE_CHANGED, { limit: 1, tasks: [...tasks], changedTask });
  const draftRef = { current: '' };
  const setInput = vi.fn((value: string) => { draftRef.current = value; });
  const Wrapper = ({ children }: { children: ReactNode }) => <ChatStreamProvider setInput={setInput} inputRef={draftRef}>{children}<StreamErrorBanner /></ChatStreamProvider>;
  beforeEach(() => {
    draftRef.current = "";
    vi.clearAllMocks(); listeners = new Map(); tasks = []; sequence = 0; mocks.session.currentSessionId = null;
    mocks.session.addNewSession.mockImplementation((id) => { mocks.session.currentSessionId = id; });
    mocks.subscribe.mockImplementation((type: string, listener: (message: IPCMessage) => void) => {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type)!.add(listener); return () => listeners.get(type)?.delete(listener);
    });
    mocks.send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.GET_RUNTIME_TASKS) return { limit: 1, tasks: [...tasks] };
      if (type === MessageType.SEND_MESSAGE) {
        const task: RuntimeTask = { id: `task-${++sequence}`, sessionId: payload!.sessionId as string, workingDir: '/project', state: 'queued', createdAt: 0 };
        tasks = [task]; pushTasks(task);
        return { queued: true, taskId: task.id };
      }
      return {};
    });
  });

  it('prewarms a new chat under the id its first send then announces', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const prewarms = () => mocks.send.mock.calls.filter(([type]) => type === MessageType.PREWARM_SESSION).map(([, payload]) => payload);
    act(() => { result.current.prewarm(); result.current.prewarm(); });
    expect(prewarms()).toHaveLength(2);
    const reserved = prewarms()[0].sessionId as string;
    expect(prewarms()[0]).toEqual({ sessionId: reserved, workingDir: '/project', inputMode: undefined, model: undefined });
    expect(prewarms()[1].sessionId).toBe(reserved);
    // Nothing was sent yet, so the chat is not announced as a session.
    expect(mocks.session.addNewSession).not.toHaveBeenCalled();
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    const sent = mocks.send.mock.calls.find(([type]) => type === MessageType.SEND_MESSAGE)?.[1];
    expect(sent).toMatchObject({ sessionId: reserved });
    expect(mocks.session.addNewSession).toHaveBeenCalledWith(reserved, 'first');
  });

  it('prewarms an open chat under its own id', () => {
    mocks.session.currentSessionId = 'open-session';
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    act(() => result.current.prewarm());
    expect(mocks.send).toHaveBeenCalledWith(MessageType.PREWARM_SESSION, expect.objectContaining({ sessionId: 'open-session' }));
  });

  it('keeps a new-session queued ACK busy without streaming, clears cancelled optimistic state and permits a resend', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(mocks.session.addNewSession).toHaveBeenCalledOnce();
    expect(result.current.isQueued).toBe(true);
    expect(result.current.isStreaming).toBe(false);
    expect(result.current.isBusy).toBe(true);
    expect(result.current.streamingMessageId).not.toBeNull();
    const cancelled = { ...tasks[0], state: 'cancelled' as const };
    await act(async () => { tasks = []; pushTasks(cancelled); });
    expect(result.current.isQueued).toBe(false);
    expect(result.current.isBusy).toBe(false);
    expect(result.current.streamingMessageId).toBeNull();
    await act(async () => { result.current.sendMessage('second', InputModeValues.ASK_BEFORE_EDIT); });
    expect(result.current.isQueued).toBe(true);
    await act(async () => { tasks = [{ ...tasks[0], state: 'running' }]; pushTasks(tasks[0]); emit(MessageType.STREAM_START, {}); });
    expect(result.current.isQueued).toBe(false);
    expect(result.current.isStreaming).toBe(true);
    await act(async () => {
      const completed = { ...tasks[0], state: 'completed' as const }; tasks = []; pushTasks(completed);
      emit(MessageType.CLI_EVENT, { type: 'result', session_id: completed.sessionId, is_error: false });
    });
    expect(result.current.isBusy).toBe(false);
    expect(result.current.isStreaming).toBe(false);
  });

  it('restores a queued task in a reopened chat without manufacturing a streaming placeholder', async () => {
    mocks.session.currentSessionId = 'restored';
    tasks = [{ id: 'restored-task', sessionId: 'restored', workingDir: '/project', state: 'queued', createdAt: 0 }];
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    expect(result.current.isQueued).toBe(true); expect(result.current.isBusy).toBe(true);
    expect(result.current.isStreaming).toBe(false); expect(result.current.streamingMessageId).toBeNull();
  });

  it('does not open an optimistic reply for a follow-up during API retry backoff', async () => {
    mocks.session.currentSessionId = 'recovering';
    tasks = [{ id: 'active', sessionId: 'recovering', workingDir: '/project', state: 'running', createdAt: 0 }];
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    act(() => { emit(MessageType.API_RECOVERY_STATUS, { phase: 'waiting', attempt: 1 }); });
    mocks.send.mockImplementationOnce(async (_type, payload) => {
      const pending: RuntimeTask = { id: 'pending', sessionId: 'recovering', workingDir: '/project', state: 'queued', createdAt: 0, userMessageId: payload.userMessageId };
      tasks = [...tasks, pending]; pushTasks(pending);
      return { queued: true, taskId: pending.id };
    });
    await act(async () => { await result.current.sendMessage('after recovery', InputModeValues.ASK_BEFORE_EDIT); });
    expect(result.current.runtimeTask?.id).toBe('active');
    expect(result.current.pendingTask?.id).toBe('pending');
    expect(result.current.isBusy).toBe(true);
    expect(result.current.streamingMessageId).toBeNull();
    expect(result.current.getMessages()).toHaveLength(1);
    expect(result.current.getMessages()[0].deliveryState).toBe('queued');
    expect(result.current.apiRecoveryStatus?.phase).toBe('waiting');
  });

  it('clears the optimistic stream when admission rejects the send', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    mocks.send.mockResolvedValueOnce({ status: 'error', error: 'Queue is full' });
    await act(async () => { expect(await result.current.sendMessage('rejected', InputModeValues.ASK_BEFORE_EDIT)).toBe(false); });
    expect(result.current.isBusy).toBe(false); expect(result.current.streamingMessageId).toBeNull();
    expect(result.current.error?.message).toBe('Queue is full');
    expect(screen.getByText('Queue is full')).toBeVisible();
    await act(async () => { expect(await result.current.sendMessage('retry', InputModeValues.ASK_BEFORE_EDIT)).toBe(true); });
    expect(result.current.error).toBeNull();
    expect(screen.queryByText('Queue is full')).not.toBeInTheDocument();
  });

  it.each(['empty', 'rejected'])('returns false without leaking a rejection for %s admission', async (failure) => {
    mocks.session.currentSessionId = 'existing';
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    if (failure === 'empty') mocks.send.mockResolvedValueOnce({});
    else mocks.send.mockRejectedValueOnce(new Error('Disconnected'));
    await act(async () => { expect(await result.current.sendMessage('continue', InputModeValues.ASK_BEFORE_EDIT)).toBe(false); });
    expect(result.current.isBusy).toBe(false);
    expect(result.current.error?.message).toBe(failure === 'empty' ? 'The backend did not confirm message admission.' : 'Disconnected');
    act(() => { result.current.clearMessages(); });
    expect(result.current.error).toBeNull();
  });

  it('keeps three sends in one new session before navigation commits', async () => {
    mocks.session.addNewSession.mockImplementation(() => {});
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    await act(async () => {
      expect(await Promise.all(['first', 'second', 'third'].map((text) =>
        result.current.sendMessage(text, InputModeValues.ASK_BEFORE_EDIT),
      ))).toEqual([true, true, true]);
    });
    const sends = mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);
    expect(mocks.session.addNewSession).toHaveBeenCalledOnce();
    expect(new Set(sends.map(([, payload]) => payload.sessionId)).size).toBe(1);
    expect(sends.map(([, payload]) => payload.content)).toEqual(['first', 'second', 'third']);
  });

  it('scheduled delivery waits for real ChatStreamContext task admission and retains a rejected reservation', async () => {
    mocks.session.currentSessionId = 'scheduled-session';
    let resolveAdmission!: (value: Record<string, unknown>) => void;
    renderHook(() => useScheduledDelivery(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    mocks.send.mockImplementationOnce(() => new Promise((resolve) => { resolveAdmission = resolve; }));
    act(() => { emit(MessageType.DELIVER_SCHEDULED_MESSAGE, { id: 'reservation', sessionId: 'scheduled-session', message: 'continue' }); });
    expect(mocks.sendRaw).not.toHaveBeenCalled();
    await act(async () => { resolveAdmission({ status: 'error', error: 'Queue is full' }); });
    expect(mocks.sendRaw).toHaveBeenCalledExactlyOnceWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'reservation', sessionId: 'scheduled-session', delivered: false,
    });
    await act(async () => { emit(MessageType.DELIVER_SCHEDULED_MESSAGE, { id: 'reservation', sessionId: 'scheduled-session', message: 'continue' }); });
    expect(mocks.sendRaw).toHaveBeenLastCalledWith(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
      id: 'reservation', sessionId: 'scheduled-session',
    });
    expect(mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)).toHaveLength(2);
  });

  it('a delayed admission failure does not stop a different session', async () => {
    mocks.session.currentSessionId = 'first-session';
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    let resolveAdmission!: (value: Record<string, unknown>) => void;
    mocks.send.mockImplementationOnce(() => new Promise((resolve) => { resolveAdmission = resolve; }));
    let firstSend!: Promise<boolean>;
    act(() => { firstSend = result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    mocks.session.currentSessionId = 'other-session';
    act(() => { rerender(); });
    await act(async () => { await Promise.resolve(); });
    // SessionLoader normally resets the transcript when navigation lands.
    act(() => { result.current.resetStreamState(); });
    await act(async () => { expect(await result.current.sendMessage('other', InputModeValues.ASK_BEFORE_EDIT)).toBe(true); });
    expect(result.current.streamingMessageId).not.toBeNull();
    await act(async () => {
      resolveAdmission({ status: 'error', error: 'Queue is full' });
      expect(await firstSend).toBe(false);
    });
    expect(result.current.streamingMessageId).not.toBeNull();
    expect(result.current.error).toBeNull();
  });

  it('identifies the exact automatic optimistic row before admission without labeling later manual sends', async () => {
    mocks.session.currentSessionId = 'scheduled-session';
    const origins: ScheduledDeliveryUserDetail[] = [];
    const onOrigin = (event: Event) => { origins.push((event as CustomEvent<ScheduledDeliveryUserDetail>).detail); };
    window.addEventListener(SCHEDULED_DELIVERY_USER_EVENT, onOrigin);
    try {
      const { result } = renderHook(() => {
        useScheduledDelivery();
        return useChatStreamContext();
      }, { wrapper: Wrapper });
      await act(async () => { await Promise.resolve(); });
      mocks.send.mockImplementationOnce((type) => {
        expect(type).toBe(MessageType.SEND_MESSAGE);
        // This signal must precede even an immediately rejected admission.
        expect(origins).toEqual([{ sessionId: 'scheduled-session', scheduleId: 'reservation', userUuid: expect.any(String) }]);
        return Promise.resolve({ status: 'error', error: 'Queue is full' });
      });
      await act(async () => { emit(MessageType.DELIVER_SCHEDULED_MESSAGE, { id: 'reservation', sessionId: 'scheduled-session', message: 'continue' }); });
      const automaticUser = result.current.getMessages().find((message) => message.type === 'user')!;
      expect(origins[0].userUuid).toBe(automaticUser.uuid);
      expect(automaticUser).not.toHaveProperty('scheduledMessageId');
      expect(automaticUser).not.toHaveProperty('scheduleId');
      await act(async () => { await result.current.sendMessage('manual follow-up', InputModeValues.ASK_BEFORE_EDIT); });
      expect(origins).toHaveLength(1);
      const userMessages = result.current.getMessages().filter((message) => message.type === 'user');
      const manualUser = userMessages[userMessages.length - 1];
      expect(manualUser.uuid).not.toBe(origins[0].userUuid);
      for (const [, payload] of mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)) {
        expect(payload).not.toHaveProperty('scheduledMessageId');
        expect(payload).not.toHaveProperty('scheduleId');
      }
    } finally {
      window.removeEventListener(SCHEDULED_DELIVERY_USER_EVENT, onOrigin);
    }
  });
  it('retains a rejected follow-up draft and clears it only after successful retry', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await result.current.sendMessage('active task', InputModeValues.ASK_BEFORE_EDIT); });
    draftRef.current = 'important follow-up';
    mocks.send.mockRejectedValueOnce(new Error('Admission failed'));
    await act(async () => { expect(await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT)).toBe(false); });
    expect(draftRef.current).toBe('important follow-up');
    await act(async () => { expect(await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT)).toBe(true); });
    expect(draftRef.current).toBe('');
  });

  it('does not erase new typing while admission is pending and keeps first-send new-session semantics', async () => {
    let accept!: (value: unknown) => void;
    mocks.send.mockImplementation((type: string) => type === MessageType.SEND_MESSAGE
      ? new Promise(resolve => { accept = resolve; }) : Promise.resolve({ tasks: [] }));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    draftRef.current = 'sent text';
    let pending!: Promise<boolean>;
    act(() => { pending = result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });
    expect(mocks.session.addNewSession).toHaveBeenCalledOnce();
    draftRef.current = 'new draft';
    await act(async () => { accept({ taskId: 'accepted' }); await pending; });
    expect(draftRef.current).toBe('new draft');
  });

  describe('delivery of a message that has to wait', () => {
    const followUps = () => mocks.send.mock.calls
      .filter(([type]) => type === MessageType.STEER_QUEUED_TASK || type === MessageType.INTERRUPT_WITH_QUEUED_TASK);

    it.each([
      ['steer', MessageType.STEER_QUEUED_TASK],
      ['interrupt', MessageType.INTERRUPT_WITH_QUEUED_TASK],
    ] as const)('a queued send asked to %s follows its ACK with the task it was given', async (delivery, type) => {
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      await act(async () => { await result.current.sendMessage('now please', InputModeValues.ASK_BEFORE_EDIT, undefined, undefined, { delivery }); });
      expect(followUps()).toEqual([[type, { taskId: 'task-1' }]]);
    });

    it('sends nothing more for a message that did not have to wait, or that asked for no delivery', async () => {
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      mocks.send.mockImplementation(async (type: string) => type === MessageType.SEND_MESSAGE ? { queued: false, taskId: 'task-9' } : {});
      await act(async () => { await result.current.sendMessage('free slot', InputModeValues.ASK_BEFORE_EDIT, undefined, undefined, { delivery: 'interrupt' }); });
      expect(followUps()).toEqual([]);
      mocks.send.mockImplementation(async (type: string) => type === MessageType.SEND_MESSAGE ? { queued: true, taskId: 'task-10' } : {});
      await act(async () => { await result.current.sendMessage('queue it', InputModeValues.ASK_BEFORE_EDIT); });
      expect(followUps()).toEqual([]);
    });

    it('leaves the message queued and the send accepted when the follow-up is refused', async () => {
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
      mocks.send.mockImplementation(async (type: string) => {
        if (type === MessageType.SEND_MESSAGE) return { queued: true, taskId: 'task-1' };
        if (type === MessageType.INTERRUPT_WITH_QUEUED_TASK) throw new Error('The message has already left the queue.');
        return {};
      });
      let accepted = false;
      await act(async () => { accepted = await result.current.sendMessage('x', InputModeValues.ASK_BEFORE_EDIT, undefined, undefined, { delivery: 'interrupt' }); });
      expect(accepted).toBe(true);
      expect(warn).toHaveBeenCalled();
      warn.mockRestore();
    });

    it('handleSubmit passes the delivery on, except for a slash command', async () => {
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      draftRef.current = 'hurry';
      await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT, undefined, 'interrupt'); });
      expect(followUps()).toEqual([[MessageType.INTERRUPT_WITH_QUEUED_TASK, { taskId: 'task-1' }]]);
      mocks.send.mockClear();
      draftRef.current = '/compact';
      await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT, undefined, 'interrupt'); });
      expect(followUps()).toEqual([]);
    });
  });

  describe('messages held from before a restart', () => {
    const held = {
      sessionId: 'held-chat', userMessageId: 'h1', content: 'held text', goal: 'tests pass',
      attachments: [{ type: 'file' as const, fileName: 'a.txt', absolutePath: '/project/a.txt' }],
      queuedAt: '2026-11-06T10:00:00.000Z', heldAt: '2026-11-06T11:00:00.000Z',
    };

    it('sends one with its goal and attachments, naming the held message, and edited text replaces the text', async () => {
      mocks.session.currentSessionId = 'held-chat';
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      await act(async () => { await result.current.sendHeldMessage(held, 'held text, reworded'); });
      const sent = mocks.send.mock.calls.find(([type]) => type === MessageType.SEND_MESSAGE)?.[1];
      expect(sent).toMatchObject({ sessionId: 'held-chat', content: 'held text, reworded', goal: 'tests pass', heldMessageId: 'h1' });
      expect(sent.attachments).toHaveLength(1);
      expect(sent.attachments[0]).toMatchObject({ type: 'file', fileName: 'a.txt' });
    });

    it('a refused send reports false', async () => {
      mocks.session.currentSessionId = 'held-chat';
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      mocks.send.mockImplementation(async (type: string) => type === MessageType.SEND_MESSAGE ? { status: 'error', error: 'No' } : {});
      let accepted = true;
      await act(async () => { accepted = await result.current.sendHeldMessage(held); });
      expect(accepted).toBe(false);
    });

    it('restoreToComposer fills an empty composer and never overwrites a draft', () => {
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
      draftRef.current = '';
      expect(result.current.restoreToComposer('my edit')).toBe(true);
      expect(setInput).toHaveBeenLastCalledWith('my edit');
      draftRef.current = 'a draft';
      setInput.mockClear();
      expect(result.current.restoreToComposer('another')).toBe(false);
      expect(setInput).not.toHaveBeenCalled();
    });
  });

});
