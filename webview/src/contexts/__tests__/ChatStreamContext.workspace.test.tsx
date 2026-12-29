import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType } from '@/shared';
import { InputModeValues } from '@/types/chatInput';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), sendRaw: vi.fn(), subscribe: vi.fn(() => vi.fn()),
  session: {
    currentSessionId: null as string | null, isNewlyCreatedSession: () => true,
    workingDirectory: '/project' as string | null,
    workspaceId: null as string | null,
    inputMode: 'ask_before_edit', requestedInputMode: undefined,
    addNewSession: vi.fn(), setSessionState: vi.fn(), setInputMode: vi.fn(), setAutoModeAvailable: vi.fn(),
    syncEffectiveMode: vi.fn(), notifyAutoFallback: vi.fn(),
  },
  // The router location: a new object (and key) is a move to another place in the history.
  location: { key: 'k1', state: null as unknown },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, sendRaw: mocks.sendRaw, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
vi.mock('react-router-dom', () => ({ useLocation: () => mocks.location }));

const draft = { current: '' };
const Wrapper = ({ children }: { children: ReactNode }) => (
  <ChatStreamProvider setInput={vi.fn()} inputRef={draft}>{children}</ChatStreamProvider>
);

const payloadsOf = (type: MessageType) => mocks.send.mock.calls.filter(([sent]) => sent === type).map(([, payload]) => payload);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.session.currentSessionId = null;
  mocks.session.workspaceId = null;
  mocks.location = { key: 'k1', state: null };
  mocks.session.addNewSession.mockImplementation((id: string) => { mocks.session.currentSessionId = id; });
  mocks.send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.SEND_MESSAGE) return { queued: false, taskId: `task-${String(payload?.sessionId)}` };
    return {};
  });
});

describe('new chats started in a workspace carry its id (ARCHITECTURE.md 9.4)', () => {
  it('PREWARM_SESSION names the workspace', () => {
    mocks.session.workspaceId = 'w1';
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    act(() => result.current.prewarm());
    expect(payloadsOf(MessageType.PREWARM_SESSION)).toHaveLength(1);
    expect(payloadsOf(MessageType.PREWARM_SESSION)[0]).toMatchObject({ workingDir: '/project', workspaceId: 'w1' });
  });

  it('the first SEND_MESSAGE names the workspace, and the prewarm used the same chat id', async () => {
    mocks.session.workspaceId = 'w1';
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    act(() => result.current.prewarm());
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    const [sent] = payloadsOf(MessageType.SEND_MESSAGE);
    const [warmed] = payloadsOf(MessageType.PREWARM_SESSION);
    expect(sent).toMatchObject({ workspaceId: 'w1', workingDir: '/project' });
    expect(sent!.sessionId).toBe(warmed!.sessionId);
  });

  it('a chat in a plain project sends no workspaceId at all', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    act(() => result.current.prewarm());
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    const sent = payloadsOf(MessageType.SEND_MESSAGE)[0]!;
    const warmed = payloadsOf(MessageType.PREWARM_SESSION)[0]!;
    // undefined is dropped when the payload is serialised.
    expect(JSON.parse(JSON.stringify(sent))).not.toHaveProperty('workspaceId');
    expect(JSON.parse(JSON.stringify(warmed))).not.toHaveProperty('workspaceId');
  });
});

describe('reserveSessionId (the id a project is linked to before the chat has sent)', () => {
  it('is the open chat\'s id', () => {
    mocks.session.currentSessionId = 'open-1';
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    expect(result.current.reserveSessionId()).toBe('open-1');
  });

  it('is the id the new chat\'s first send then uses', async () => {
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const reserved = result.current.reserveSessionId();
    expect(reserved).toEqual(expect.any(String));
    expect(result.current.reserveSessionId()).toBe(reserved);
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(payloadsOf(MessageType.SEND_MESSAGE)[0]).toMatchObject({ sessionId: reserved });
  });

  it('is null where there is no project to run in', () => {
    mocks.session.workingDirectory = null;
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    expect(result.current.reserveSessionId()).toBeNull();
    mocks.session.workingDirectory = '/project';
  });
});

// "Link and save" on a new chat moves its window into the workspace by replacing the place in the
// history (a new router key). The id the chat reserved - and linked the project to - has to survive
// that move, or the first send goes out under another id and the link is left on one that is never used.
describe('the reserved session id across a move of the window', () => {
  const moveTo = (key: string, state: unknown) => { mocks.location = { key, state }; };

  it('survives a move that names it: the first send uses the id the project was linked to', async () => {
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    act(() => result.current.prewarm());
    const reserved = result.current.reserveSessionId();
    const [warmed] = payloadsOf(MessageType.PREWARM_SESSION);
    expect(warmed!.sessionId).toBe(reserved);

    moveTo('k2', { keepPendingSession: reserved });
    rerender();
    expect(result.current.reserveSessionId()).toBe(reserved);
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(payloadsOf(MessageType.SEND_MESSAGE)[0]).toMatchObject({ sessionId: reserved });
    // One chat, one id: the prewarm is the only other message that named it.
    expect(payloadsOf(MessageType.PREWARM_SESSION)).toHaveLength(1);
  });

  it('survives a move whose state carries other things too (a fork handoff, a background location)', async () => {
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const reserved = result.current.reserveSessionId();
    moveTo('k2', { keepPendingSession: reserved, other: 'kept' });
    rerender();
    await act(async () => { await result.current.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(payloadsOf(MessageType.SEND_MESSAGE)[0]).toMatchObject({ sessionId: reserved });
  });

  it('is kept for later moves of the same chat', async () => {
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const reserved = result.current.reserveSessionId();
    moveTo('k2', { keepPendingSession: reserved });
    rerender();
    moveTo('k3', { keepPendingSession: reserved });
    rerender();
    expect(result.current.reserveSessionId()).toBe(reserved);
  });

  it('is not kept by a move that does not name it: another place is another new chat', () => {
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const reserved = result.current.reserveSessionId();
    moveTo('k2', null);
    rerender();
    const other = result.current.reserveSessionId();
    expect(other).toEqual(expect.any(String));
    expect(other).not.toBe(reserved);
  });

  it('is not kept by a move that names a different id', () => {
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    const reserved = result.current.reserveSessionId();
    moveTo('k2', { keepPendingSession: 'someone-else' });
    rerender();
    expect(result.current.reserveSessionId()).not.toBe(reserved);
  });
});
