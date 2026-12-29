import { act, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { LoadedMessageDto } from '@/types';

const mocks = vi.hoisted(() => ({
  created: new Set<string>(),
  bridge: { send: vi.fn(async () => ({})), sendRaw: vi.fn(), subscribe: vi.fn(() => () => undefined), isConnected: true },
  session: {
    currentSessionId: 'a' as string | null, workingDirectory: '/p', sessionState: 'idle', inputMode: 'default',
    currentSessionHarness: 'claude' as string | null,
    isNewlyCreatedSession: (id: string): boolean => mocks.created.has(id),
    setSessionState: vi.fn(), syncEffectiveMode: vi.fn(), setCurrentSessionId: vi.fn(), addNewSession: vi.fn(),
    setAutoModeAvailable: vi.fn(),
  },
}));
vi.mock('../../hooks/useBridge', () => ({ useBridge: () => mocks.bridge }));
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => mocks.bridge }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
vi.mock('react-router-dom', () => ({ useLocation: () => ({ state: null, pathname: '/', search: '' }) }));

import { resetTranscripts } from '@/hooks/chatStream/transcripts';
import { ChatStreamProvider, useChatStreamContext, useChatStreamMessages } from '../ChatStreamContext';

const row = (uuid: string) => ({ uuid, type: 'user', message: { role: 'user', content: uuid } }) as unknown as LoadedMessageDto;
/** What each commit of the page showed. */
const frames: string[] = [];
let chat: ReturnType<typeof useChatStreamContext>;
let messages: LoadedMessageDto[];
function Page() {
  chat = useChatStreamContext();
  messages = useChatStreamMessages();
  const shown = `${mocks.session.currentSessionId}:${messages.map((message) => message.uuid ?? '?').join('')}${chat.historyPending ? ' pending' : ''}`;
  if (frames[frames.length - 1] !== shown) frames.push(shown);
  return null;
}
const input = { current: '' };
const setInput = vi.fn();
const tree = () => <ChatStreamProvider setInput={setInput} inputRef={input}><Page /></ChatStreamProvider>;

beforeEach(() => {
  resetTranscripts();
  frames.length = 0;
  mocks.created.clear();
  mocks.session.currentSessionId = 'a';
});

describe('moving between chats', () => {
  it('shows a chat it has shown before at once, and one it has not as being read, never as empty', () => {
    const view = render(tree());
    expect(frames).toEqual(['a: pending']);
    act(() => { chat.loadMessages([row('1'), row('2')]); chat.setHistoryPending(false); });

    frames.length = 0;
    mocks.session.currentSessionId = 'b';
    view.rerender(tree());
    act(() => chat.resetForSessionSwitch());
    expect(frames).toEqual(['b: pending']);
    act(() => { chat.loadMessages([row('3')]); chat.setHistoryPending(false); });

    frames.length = 0;
    mocks.session.currentSessionId = 'a';
    view.rerender(tree());
    act(() => chat.resetForSessionSwitch());
    expect(frames).toEqual(['a:12']);
  });

  it('starts a new chat empty, and leaves its first message where it is when it gets its id', () => {
    const view = render(tree());
    act(() => { chat.loadMessages([row('1')]); chat.setHistoryPending(false); });
    mocks.session.currentSessionId = null;
    view.rerender(tree());
    expect(frames[frames.length - 1]).toBe('null:');
    act(() => chat.loadMessages([row('hello')]));

    frames.length = 0;
    mocks.created.add('new');
    mocks.session.currentSessionId = 'new';
    view.rerender(tree());
    expect(frames).toEqual(['new:hello']);
  });

  it('does not draw a list again that is already on the page', () => {
    render(tree());
    act(() => chat.loadMessages([row('1')]));
    const shown = messages;
    act(() => chat.loadMessages(shown));
    expect(messages).toBe(shown);
  });
});
