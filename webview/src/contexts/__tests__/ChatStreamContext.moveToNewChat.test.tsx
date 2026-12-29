import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType } from '@/shared';

/**
 * "New chat" on an offer of the built-in agent: the window opens an empty chat in the same folder
 * and sends the moved message there exactly as a typed first message, with its attachments and
 * the old chat's model. A window that went elsewhere meanwhile sends nothing.
 */

const mocks = vi.hoisted(() => ({
  send: vi.fn(), sendRaw: vi.fn(), subscribe: vi.fn(() => vi.fn()),
  session: {
    currentSessionId: 'old-chat' as string | null, isNewlyCreatedSession: () => true,
    workingDirectory: '/project' as string | null,
    workspaceId: null as string | null,
    inputMode: 'ask_before_edit', requestedInputMode: undefined,
    addNewSession: vi.fn(), navigateToNewSession: vi.fn(), setSessionState: vi.fn(), setInputMode: vi.fn(),
    setAutoModeAvailable: vi.fn(), syncEffectiveMode: vi.fn(), notifyAutoFallback: vi.fn(),
  },
  location: { key: 'k1', state: null as unknown },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, sendRaw: mocks.sendRaw, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
vi.mock('react-router-dom', () => ({ useLocation: () => mocks.location }));

const Wrapper = ({ children }: { children: ReactNode }) => (
  <ChatStreamProvider setInput={vi.fn()} inputRef={{ current: '' }}>{children}</ChatStreamProvider>
);

const MOVED = {
  content: 'Fix the login page',
  attachments: [{ type: 'file', fileName: 'login.tsx', absolutePath: '/project/login.tsx' }],
  nativeModel: { profileId: 'default', model: 'mock-large' },
};

const sends = () => mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  mocks.location = { key: 'k1', state: null };
  mocks.session.currentSessionId = 'old-chat';
  mocks.session.workingDirectory = '/project';
  mocks.session.addNewSession.mockImplementation((id: string) => { mocks.session.currentSessionId = id; });
  mocks.send.mockImplementation(async (type: string) => (
    type === MessageType.SEND_MESSAGE ? { queued: false, taskId: 'task-1' } : {}
  ));
});

describe('moving a message to a new chat', () => {
  it('opens a new chat and sends the message there once it is on screen', async () => {
    mocks.session.navigateToNewSession.mockImplementation(() => { mocks.session.currentSessionId = null; });
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    act(() => { result.current.moveToNewChat(MOVED); });
    expect(mocks.session.navigateToNewSession).toHaveBeenCalledTimes(1);
    // Still in the old chat until the navigation lands: nothing is sent there.
    expect(sends()).toHaveLength(0);

    await act(async () => { rerender(); });
    expect(sends()).toHaveLength(1);
    const [, payload] = sends()[0];
    expect(payload).toMatchObject({
      content: 'Fix the login page',
      attachments: [{ type: 'file', fileName: 'login.tsx', absolutePath: '/project/login.tsx' }],
      nativeModel: { profileId: 'default', model: 'mock-large' },
      workingDir: '/project',
    });
    expect(payload.sessionId).not.toBe('old-chat');
    expect(mocks.session.addNewSession).toHaveBeenCalledWith(payload.sessionId, 'Fix the login page');

    // Sent once: later renders of the new chat do not send it again.
    await act(async () => { rerender(); });
    expect(sends()).toHaveLength(1);
  });

  it('sends nothing when the window went to another folder meanwhile', async () => {
    mocks.session.navigateToNewSession.mockImplementation(() => {
      mocks.session.currentSessionId = null;
      mocks.session.workingDirectory = '/elsewhere';
    });
    const { result, rerender } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    act(() => { result.current.moveToNewChat(MOVED); });
    await act(async () => { rerender(); });
    expect(sends()).toHaveLength(0);
  });
});
