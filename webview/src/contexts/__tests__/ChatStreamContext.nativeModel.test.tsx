import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType, type NativeChatModel } from '@/shared';
import { InputModeValues } from '@/types/chatInput';

/**
 * The composer chip must name where the conversation goes. A model picked before the first send
 * lives only in the composer until the core stores it, so the admission answers with the choice it
 * stored: the chip keeps that choice instead of falling back to the profile's default model.
 */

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
  location: { key: 'k1', state: null as unknown },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, sendRaw: mocks.sendRaw, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
vi.mock('react-router-dom', () => ({ useLocation: () => mocks.location }));

const setInput = vi.fn();
const draft = { current: 'hello' };
const Wrapper = ({ children }: { children: ReactNode }) => (
  <ChatStreamProvider setInput={setInput} inputRef={draft}>{children}</ChatStreamProvider>
);

const CHOSEN: NativeChatModel = {
  profileId: 'default', profileName: 'Default', protocol: 'openai_chat_completions',
  model: 'mock-large', imageInput: false, choiceMissing: false,
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  draft.current = 'hello';
  mocks.location = { key: 'k1', state: null };
  mocks.session.currentSessionId = null;
  mocks.session.addNewSession.mockImplementation((id: string) => { mocks.session.currentSessionId = id; });
});

describe('a model picked before the first send', () => {
  it("keeps naming the chat's stored choice once the send is admitted", async () => {
    mocks.send.mockImplementation(async (type: string) => (
      type === MessageType.SEND_MESSAGE
        ? { queued: false, taskId: 'task-1', nativeModel: CHOSEN }
        : {}
    ));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    act(() => { result.current.setNativeModelChoice({ profileId: 'default', model: 'mock-large' }); });
    expect(result.current.nativeModel).toBeNull();

    await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

    // The send carried the choice, and the admission's answer is what the chip now shows.
    const sent = mocks.send.mock.calls.find(([type]) => type === MessageType.SEND_MESSAGE);
    expect(sent?.[1].nativeModel).toEqual({ profileId: 'default', model: 'mock-large' });
    expect(result.current.nativeModel).toEqual(CHOSEN);
    expect(result.current.nativeModelChoice).toBeNull();
  });

  it('leaves the shown model alone when the answer names none', async () => {
    mocks.send.mockImplementation(async (type: string) => (
      type === MessageType.SEND_MESSAGE ? { queued: false, taskId: 'task-1' } : {}
    ));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    act(() => { result.current.setNativeModel(CHOSEN); });
    await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

    expect(result.current.nativeModel).toEqual(CHOSEN);
  });
});
