import { act, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { SessionLoader } from '../AppProviders';

const state = vi.hoisted(() => ({
  connected: true,
  sessionId: null as string | null,
  created: new Set<string>(),
  transcript: [] as string[],
  listeners: new Map<string, (message: { payload: Record<string, unknown> }) => void>(),
  load: vi.fn(),
  reset: vi.fn(),
  loadMessages: vi.fn(),
  loadSessions: vi.fn(),
  navigateToNewSession: vi.fn(),
  setSessionState: vi.fn(),
  syncEffectiveMode: vi.fn(),
  prependOlderMessages: vi.fn(),
  setPaginationState: vi.fn(),
}));

vi.mock('../ApiContext', () => ({
  useApiContext: () => ({ isConnected: state.connected }),
  useApi: () => api,
}));
const api = { sessions: { load: state.load } };
const subscribe = (type: string, handler: (message: { payload: Record<string, unknown> }) => void) => {
  state.listeners.set(type, handler);
  return () => { state.listeners.delete(type); };
};
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => ({ subscribe }) }));
const isNewlyCreatedSession = (id: string) => state.created.has(id);
vi.mock('../SessionContext', () => ({
  useSessionContext: () => ({
    currentSessionId: state.sessionId,
    sessions: Array.from({ length: 30 }, (_, i) => ({ id: `newer-${i}` })),
    isNewlyCreatedSession,
    loadSessions: state.loadSessions,
    navigateToNewSession: state.navigateToNewSession,
    setSessionState: state.setSessionState,
    syncEffectiveMode: state.syncEffectiveMode,
  }),
}));
vi.mock('../ChatStreamContext', () => ({
  useChatStreamContext: () => ({
    resetForSessionSwitch: state.reset,
    loadMessages: state.loadMessages,
    prependOlderMessages: state.prependOlderMessages,
    setPaginationState: state.setPaginationState,
  }),
}));
vi.mock('../SettingsContext', () => ({ useSettings: () => ({ settings: {} }) }));
vi.mock('../WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/fixture/project' }),
  readWorkingDirFromUrl: () => '/fixture/project',
}));

function loaded(sessionId: string, messages: string[]) {
  act(() => {
    state.listeners.get(MessageType.SESSION_LOADED)?.({ payload: { sessionId, messages } });
  });
}

describe('SessionLoader locally created session lifecycle', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    state.connected = true;
    state.sessionId = null;
    state.created.clear();
    state.listeners.clear();
    state.transcript = [];
    state.load.mockResolvedValue(undefined);
    state.loadSessions.mockResolvedValue(undefined);
    state.reset.mockImplementation(() => { state.transcript = []; });
    state.loadMessages.mockImplementation((messages: string[]) => { state.transcript = [...messages]; });
  });

  it('preserves the first optimistic send without loading before the CLI writes history', () => {
    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.reset.mockClear();
    state.created.add('a');
    state.sessionId = 'a';
    state.transcript = ['first prompt', 'active placeholder'];
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    loaded('a', []);
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);

    expect(state.load).not.toHaveBeenCalled();
    expect(state.reset).not.toHaveBeenCalled();
    expect(state.transcript).toEqual(['first prompt', 'active placeholder']);
  });

  it('loads A again after creating A, then B, then returning to A', () => {
    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.created.add('a');
    state.sessionId = 'a';
    state.transcript = ['prompt A', 'reply A'];
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    state.created.add('b');
    state.sessionId = 'b';
    state.transcript = ['prompt B', 'reply B'];
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.load).not.toHaveBeenCalled();

    state.reset.mockClear();
    state.sessionId = 'a';
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.reset).toHaveBeenCalledTimes(1);
    expect(state.transcript).toEqual([]);
    expect(state.load).toHaveBeenCalledExactlyOnceWith('a', '/fixture/project', undefined);

    loaded('b', ['stale reply B']);
    expect(state.loadMessages).not.toHaveBeenCalled();
    loaded('a', ['prompt A', 'reply A']);
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.transcript).toEqual(['prompt A', 'reply A']);
    expect(state.loadMessages).toHaveBeenCalledTimes(1);
    expect(state.load).toHaveBeenCalledTimes(1);
  });

  it('reloads a locally created session on reconnect to restore its subscription and transcript', () => {
    state.created.add('a');
    state.sessionId = 'a';
    state.transcript = ['prompt A', 'active placeholder'];
    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.load).not.toHaveBeenCalled();
    state.connected = false;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = true;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);

    expect(state.load).toHaveBeenCalledExactlyOnceWith('a', '/fixture/project', undefined);
    expect(state.reset).not.toHaveBeenCalled();
    loaded('a', ['prompt A', 'reply completed while disconnected']);
    expect(state.transcript).toEqual(['prompt A', 'reply completed while disconnected']);
    expect(state.loadMessages).toHaveBeenCalledTimes(1);
  });

  it('accepts an empty history on reconnect instead of retaining an obsolete optimistic message', () => {
    state.created.add('a');
    state.sessionId = 'a';
    state.transcript = ['prompt that was never persisted'];
    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = false;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = true;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    loaded('a', []);
    expect(state.transcript).toEqual([]);
  });
});


it('keeps an old deep-linked conversation open when the first list page does not contain it', async () => {
  state.sessionId = 'older-session';
  render(<SessionLoader>chat</SessionLoader>);
  await act(async () => {});
  loaded('older-session', ['old message']);
  expect(state.navigateToNewSession).not.toHaveBeenCalled();
  expect(state.loadMessages).toHaveBeenCalledWith(['old message']);
});
