import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType } from '@/shared';
import { InputModeValues } from '@/types/chatInput';

/**
 * While an update of the app is being installed the core refuses a send (`reason:
 * 'updateInstalling'`). The window says so in the person's language and keeps the draft: nothing was
 * sent, and what they typed is still in the composer.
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
const draft = { current: 'fix the build' };
const Wrapper = ({ children }: { children: ReactNode }) => (
  <ChatStreamProvider setInput={setInput} inputRef={draft}>{children}</ChatStreamProvider>
);

/** What the core answers while the gate is up (`app_update::refusal_fields`). */
const REFUSAL = { status: 'error', error: 'An update is being installed.', reason: 'updateInstalling' };

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  mocks.session.currentSessionId = null;
  mocks.location = { key: 'k1', state: null };
  mocks.session.addNewSession.mockImplementation((id: string) => { mocks.session.currentSessionId = id; });
});

describe('a send refused because an update is being installed', () => {
  it('shows "An update is being installed" and leaves the draft in the composer', async () => {
    mocks.send.mockImplementation(async (type: string) => (type === MessageType.SEND_MESSAGE ? REFUSAL : {}));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    let accepted = true;
    await act(async () => { accepted = await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

    expect(accepted).toBe(false);
    expect(result.current.error?.message).toBe('An update is being installed. Your message was not sent.');
    // The composer is cleared only for a send that was admitted.
    expect(setInput).not.toHaveBeenCalled();
    expect(draft.current).toBe('fix the build');
  });

  it("keeps the core's own text for any other refusal", async () => {
    mocks.send.mockImplementation(async (type: string) => (
      type === MessageType.SEND_MESSAGE ? { status: 'error', error: 'The backend is shutting down.' } : {}
    ));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

    expect(result.current.error?.message).toBe('The backend is shutting down.');
    expect(setInput).not.toHaveBeenCalled();
  });

  it('sends again once the install is given up, and then clears the composer', async () => {
    let refused = true;
    mocks.send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type !== MessageType.SEND_MESSAGE) return {};
      return refused ? REFUSAL : { queued: false, taskId: `task-${String(payload?.sessionId)}` };
    });
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });
    expect(setInput).not.toHaveBeenCalled();

    refused = false;
    await act(async () => { await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });
    expect(setInput).toHaveBeenCalledWith('');
  });
});

/**
 * `/reload-plugins` goes to the core as a `control_request`. While an update is being installed
 * the core does not let it through (it can install plugins and start MCP servers, which the installer
 * must not cut off halfway), and answers with the refusal, which carries no `sent: true`. The window
 * then does what it does for any request that was not sent: it sends the command as text, which the
 * core refuses in its turn, and the person is told that the update is being installed.
 */
describe('/reload-plugins while an update is being installed', () => {
  it('falls back to the text path, which is refused too, and says so', async () => {
    mocks.send.mockImplementation(async (type: string) => (
      type === MessageType.SEND_CONTROL_REQUEST || type === MessageType.SEND_MESSAGE ? REFUSAL : {}
    ));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    await act(async () => { result.current.runControlRequestCommand('/reload-plugins', InputModeValues.ASK_BEFORE_EDIT); });
    await vi.waitFor(() => expect(result.current.error?.message).toBe('An update is being installed. Your message was not sent.'));

    const sent = mocks.send.mock.calls.map(([type, payload]) => ({ type, payload: payload as Record<string, unknown> }));
    const control = sent.filter(call => call.type === MessageType.SEND_CONTROL_REQUEST);
    const text = sent.filter(call => call.type === MessageType.SEND_MESSAGE);
    // First the control request (the core refused it) ...
    expect(control).toHaveLength(1);
    expect(control[0].payload.request).toEqual({ subtype: 'reload_plugins' });
    // ... then the same command as text, once (the core refused that as well).
    expect(text).toHaveLength(1);
    expect(text[0].payload.content).toBe('/reload-plugins');
    expect(sent.indexOf(control[0])).toBeLessThan(sent.indexOf(text[0]));
  });

  it('does not fall back to text when the control request went through', async () => {
    mocks.send.mockImplementation(async (type: string) => (type === MessageType.SEND_CONTROL_REQUEST ? { sent: true } : {}));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    await act(async () => { result.current.runControlRequestCommand('/reload-plugins', InputModeValues.ASK_BEFORE_EDIT); });
    await vi.waitFor(() => expect(mocks.send.mock.calls.some(([type]) => type === MessageType.SEND_CONTROL_REQUEST)).toBe(true));

    expect(mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)).toHaveLength(0);
    expect(result.current.error).toBeFalsy();
  });
});

/**
 * The composer, not just the request (LOW-2 of R7f). `handleSubmit` used to clear the draft and add
 * the command's echo row the moment it started the request, whatever came of it: while the gate was
 * up the person lost `/reload-plugins` from the composer, under a row that claimed a command which
 * never ran. It is cleared, and echoed, only for a command that was admitted.
 */
describe('handleSubmit with a command that goes over a control_request', () => {
  const COMMANDS = ['/reload-plugins', '/btw why is the sky blue'];

  const echoRows = (rows: ReturnType<ReturnType<typeof useChatStreamContext>['getMessages']>, command: string) =>
    rows.filter(row => row.message?.content === command);

  beforeEach(() => { draft.current = 'fix the build'; });

  for (const command of COMMANDS) {
    it(`keeps the draft, adds no echo row and shows the notice for ${command} while the gate is up`, async () => {
      draft.current = command;
      mocks.send.mockImplementation(async (type: string) => (
        type === MessageType.SEND_CONTROL_REQUEST || type === MessageType.SEND_MESSAGE ? REFUSAL : {}
      ));
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

      let accepted = true;
      await act(async () => { accepted = await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

      expect(accepted).toBe(false);
      expect(setInput).not.toHaveBeenCalled();
      expect(draft.current).toBe(command);
      expect(result.current.error?.message).toBe('An update is being installed. Your message was not sent.');
      // No spinner waits for a reply that will not come.
      expect(result.current.isStreaming).toBe(false);
      const kinds = mocks.send.mock.calls.map(([type]) => type);
      expect(kinds).toContain(MessageType.SEND_CONTROL_REQUEST);
      // The only row is the refused text send's own, which stays beside the notice as for any refused
      // message. There is no echo row of a command that ran (there were two rows: that one and this).
      expect(mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)).toHaveLength(1);
      expect(echoRows(result.current.getMessages(), command)).toHaveLength(1);
    });

    it(`clears the draft and echoes ${command} once when the gate is down`, async () => {
      draft.current = command;
      mocks.send.mockImplementation(async (type: string) => (type === MessageType.SEND_CONTROL_REQUEST ? { sent: true } : {}));
      const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

      let accepted = false;
      await act(async () => { accepted = await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

      expect(accepted).toBe(true);
      expect(setInput).toHaveBeenCalledWith('');
      expect(result.current.error).toBeFalsy();
      expect(echoRows(result.current.getMessages(), command)).toHaveLength(1);
      // It ran over the request: the command was not also sent as text.
      expect(mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)).toHaveLength(0);
    });
  }

  it('clears the draft when the request was not sent but its text fallback was accepted', async () => {
    draft.current = '/reload-plugins';
    mocks.send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.SEND_CONTROL_REQUEST) return { sent: false };
      if (type === MessageType.SEND_MESSAGE) return { queued: false, taskId: `task-${String(payload?.sessionId)}` };
      return {};
    });
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    let accepted = false;
    await act(async () => { accepted = await result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });

    expect(accepted).toBe(true);
    expect(setInput).toHaveBeenCalledWith('');
    // The command is the one message the fallback sent, shown once.
    expect(mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE)).toHaveLength(1);
    expect(echoRows(result.current.getMessages(), '/reload-plugins')).toHaveLength(1);
  });

  it('keeps the draft the person typed meanwhile, as a normal send does', async () => {
    draft.current = '/reload-plugins';
    let answer: (value: unknown) => void = () => {};
    mocks.send.mockImplementation((type: string) => (
      type === MessageType.SEND_CONTROL_REQUEST ? new Promise((resolve) => { answer = resolve; }) : Promise.resolve({})
    ));
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });

    let submitted: Promise<boolean> = Promise.resolve(false);
    act(() => { submitted = result.current.handleSubmit(undefined, InputModeValues.ASK_BEFORE_EDIT); });
    // They type again while the request is on its way.
    draft.current = 'and then this';
    await act(async () => { answer({ sent: true }); await submitted; });

    expect(setInput).not.toHaveBeenCalled();
  });
});

describe('a refused Regenerate or Edit and resend', () => {
  const refuse = () => mocks.send.mockImplementation(async (type: string) => (
    type === MessageType.SEND_MESSAGE ? { status: 'error', error: 'This chat is busy; wait for its current turn to finish.' } : {}
  ));

  it('hands the message back to an empty composer and tells the sender once', async () => {
    mocks.session.currentSessionId = 'chat';
    draft.current = '';
    refuse();
    const onRefused = vi.fn();
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    let accepted = true;
    await act(async () => {
      accepted = await result.current.sendMessage('the edited question', InputModeValues.ASK_BEFORE_EDIT, [], [], { withdrawMessageId: 'msg-1', onRefused });
    });
    expect(accepted).toBe(false);
    expect(onRefused).toHaveBeenCalledTimes(1);
    expect(setInput).toHaveBeenCalledWith('the edited question');
    expect(result.current.error).toBeNull();
  });

  it('leaves a draft the person has typed since alone, and an ordinary refused send untouched', async () => {
    mocks.session.currentSessionId = 'chat';
    refuse();
    const { result } = renderHook(() => useChatStreamContext(), { wrapper: Wrapper });
    draft.current = 'something new';
    await act(async () => {
      await result.current.sendMessage('old', InputModeValues.ASK_BEFORE_EDIT, [], [], { withdrawMessageId: 'msg-1' });
    });
    draft.current = '';
    await act(async () => { await result.current.sendMessage('plain', InputModeValues.ASK_BEFORE_EDIT, [], []); });
    expect(setInput).not.toHaveBeenCalled();
  });
});
