import { act, renderHook, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType, type RuntimeTask } from '@/shared';
import { InputModeValues } from '@/types/chatInput';
import type { IdeSelectionPayload } from '@/hooks/useIdeSelection';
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
vi.mock('@/commandPalette/sections/slashCommands/UsageCommand', () => ({ matchesUsageCommand: () => false }));
vi.mock('@/commandPalette/sections/model/AccountUsageItem', () => ({ OPEN_ACCOUNT_USAGE_EVENT: 'open-account-usage' }));

describe('chat admission queue integration', () => {
  let listeners: Map<string, Set<(message: IPCMessage) => void>>;
  let tasks: RuntimeTask[];
  let sequence: number;
  const emit = (type: string, payload: Record<string, unknown>) => listeners.get(type)?.forEach((listener) => listener({ type, payload, timestamp: Date.now() }));
  const pushTasks = (changedTask?: RuntimeTask) => emit(MessageType.TASK_QUEUE_CHANGED, { limit: 1, tasks: [...tasks], changedTask });
  const selectionRef: { current: IdeSelectionPayload | null } = { current: null };
  const draftRef = { current: '' };
  const setInput = vi.fn((value: string) => { draftRef.current = value; });
  const Wrapper = ({ children }: { children: ReactNode }) => <ChatStreamProvider setInput={setInput} inputRef={draftRef} currentSelectionRef={selectionRef} includeSelectionRef={{ current: true }}>{children}<StreamErrorBanner /></ChatStreamProvider>;
  beforeEach(() => {
    selectionRef.current = null;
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
    expect(sent).toMatchObject({ sessionId: reserved, isNewSession: true });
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
    expect(sends.map(([, payload]) => payload.isNewSession)).toEqual([true, false, false]);
    expect(sends.map(([, payload]) => payload.content)).toEqual(['first', 'second', 'third']);
  });

  it('suppresses IDE selection only after admitted delivery, scoped to the current session', async () => {
    mocks.session.currentSessionId = 'first-session';
    selectionRef.current = {
      absolutePath: '/project/file.ts', relativePath: 'file.ts', workingDir: '/project',
      startLine: 1, endLine: 1, selectedText: 'const selected = 1;', isGitignored: false,
    };
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    mocks.send.mockResolvedValueOnce({ status: 'error', error: 'Queue full' });
    await act(async () => { expect(await result.current.sendMessage('retry me', InputModeValues.ASK_BEFORE_EDIT)).toBe(false); });
    mocks.send.mockResolvedValueOnce({ queued: false, taskId: 'started-selection' });
    await act(async () => { expect(await result.current.sendMessage('retry me', InputModeValues.ASK_BEFORE_EDIT)).toBe(true); });
    await act(async () => { await result.current.sendMessage('same chat', InputModeValues.ASK_BEFORE_EDIT); });
    mocks.session.currentSessionId = 'second-session';
    act(() => { rerender(); });
    await act(async () => { await result.current.sendMessage('new chat', InputModeValues.ASK_BEFORE_EDIT); });
    const sends = mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);
    expect(sends[0][1].content).toContain('<ide_selection>');
    expect(sends[1][1].content).toContain('<ide_selection>');
    expect(sends[2][1].content).toBe('same chat');
    expect(sends[3][1].content).toContain('<ide_selection>');
  });

  it('does not suppress undelivered IDE selection from a queued or cancelled prompt', async () => {
    mocks.session.currentSessionId = 'queued-session';
    selectionRef.current = {
      absolutePath: '/project/file.ts', relativePath: 'file.ts', workingDir: '/project',
      startLine: 1, endLine: 1, selectedText: 'const selected = 1;', isGitignored: false,
    };
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    await act(async () => { await result.current.sendMessage('queued first', InputModeValues.ASK_BEFORE_EDIT); });
    await act(async () => { await result.current.sendMessage('queued second', InputModeValues.ASK_BEFORE_EDIT); });
    const cancelled = { ...tasks[0], state: 'cancelled' as const };
    await act(async () => { tasks = []; pushTasks(cancelled); });
    await act(async () => { await result.current.sendMessage('after cancellation', InputModeValues.ASK_BEFORE_EDIT); });
    const sends = mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);
    expect(sends).toHaveLength(3);
    for (const [, payload] of sends) expect(payload.content).toContain('<ide_selection>');
  });

  it('reinjects IDE selection after admitted work fails before delivery', async () => {
    mocks.session.currentSessionId = 'failed-session';
    selectionRef.current = {
      absolutePath: '/project/file.ts', relativePath: 'file.ts', workingDir: '/project',
      startLine: 1, endLine: 1, selectedText: 'const selected = 1;', isGitignored: false,
    };
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await Promise.resolve(); });
    mocks.send.mockResolvedValueOnce({ queued: false, taskId: 'admitted-before-write' });
    await act(async () => { await result.current.sendMessage('first attempt', InputModeValues.ASK_BEFORE_EDIT); });
    await act(async () => { emit(MessageType.SERVICE_ERROR, { error: 'EPIPE' }); });
    await act(async () => { await result.current.sendMessage('retry after pipe failure', InputModeValues.ASK_BEFORE_EDIT); });
    const sends = mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);
    expect(sends).toHaveLength(2);
    for (const [, payload] of sends) expect(payload.content).toContain('<ide_selection>');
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
    expect(mocks.send.mock.calls.find(([type]) => type === MessageType.SEND_MESSAGE)?.[1]).toMatchObject({ isNewSession: true });
    draftRef.current = 'new draft';
    await act(async () => { accept({ taskId: 'accepted' }); await pending; });
    expect(draftRef.current).toBe('new draft');
  });

});
