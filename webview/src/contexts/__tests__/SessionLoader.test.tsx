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
  prependNativeEvents: vi.fn(),
  setPaginationState: vi.fn(),
  bridgeConnected: true,
  toastError: vi.fn(),
}));

vi.mock('react-hot-toast', () => ({ default: { error: state.toastError } }));
// The live bridge, not the context's flag: the catch asks whether the socket is
// still up at the moment the load failed.
vi.mock('@/api/bridge/Bridge', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/Bridge')>()),
  getBridge: () => ({ isConnected: state.bridgeConnected }),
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
    prependNativeEvents: state.prependNativeEvents,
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
    state.bridgeConnected = true;
    state.sessionId = null;
    state.created.clear();
    state.listeners.clear();
    state.transcript = [];
    state.load.mockResolvedValue(undefined);
    state.loadSessions.mockResolvedValue(undefined);
    state.reset.mockImplementation(() => { state.transcript = []; });
    state.loadMessages.mockImplementation((messages: string[]) => { state.transcript = [...messages]; });
  });

  it('loads native owned events through the projection while preserving raw provider records', () => {
    state.sessionId = 'native-session';
    render(<SessionLoader><span>native chat</span></SessionLoader>);
    const events = [
      { schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run-1', seq: 1,
        timestamp: '2026-10-28T12:00:00Z', event: { type: 'turn_started', messageId: 'u', content: 'Read a file' } },
      { schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run-1', seq: 2,
        timestamp: '2026-10-28T12:00:01Z', event: { type: 'assistant_message', messageId: 'a', text: 'Read complete' },
        provider: { protocol: 'openai_chat_completions', raw: { unknown_field: ['unchanged'] } } },
    ];
    act(() => state.listeners.get(MessageType.SESSION_LOADED)?.({ payload: {
      sessionId: 'native-session', runtimeId: 'native', messages: [], engineEvents: events, hasMore: false,
    } }));
    const rows = state.loadMessages.mock.calls[0][0];
    expect(rows).toEqual(expect.arrayContaining([expect.objectContaining({ uuid: 'a', runtimeId: 'native', message: { role: 'assistant', content: 'Read complete' } })]));
    expect(rows.flatMap((row: { nativeEvents?: unknown[] }) => row.nativeEvents ?? [])).toEqual(events);
    expect(state.setPaginationState).toHaveBeenCalledWith(false, null);
  });

  it('opens a long native chat with the records of its current state, and prepends an older page by its records', () => {
    state.sessionId = 'native-session';
    render(<SessionLoader><span>native chat</span></SessionLoader>);
    const frame = (seq: number, event: Record<string, unknown>) => ({ schemaVersion: 1, runtimeId: 'native',
      sessionId: 'native-session', runId: `run-${seq}`, seq, timestamp: '2026-10-28T12:00:00Z', event });
    const goal = frame(2, { type: 'goal_set', goalId: 'g', objective: 'Ship it', status: 'active', turnsUsed: 0 });
    const page = [frame(7, { type: 'turn_started', messageId: 'u', content: 'Newest' })];
    act(() => state.listeners.get(MessageType.SESSION_LOADED)?.({ payload: {
      sessionId: 'native-session', runtimeId: 'native', messages: [], engineEvents: page, earlierEngineEvents: [goal], hasMore: true, oldestUuid: '7',
    } }));
    const rows = state.loadMessages.mock.calls[0][0];
    expect(rows.flatMap((row: { nativeEvents?: unknown[] }) => row.nativeEvents ?? [])).toEqual([goal, ...page]);
    expect(rows).toEqual(expect.arrayContaining([expect.objectContaining({ uuid: 'native-goal' }), expect.objectContaining({ uuid: 'u' })]));
    expect(state.setPaginationState).toHaveBeenLastCalledWith(true, '7');

    const older = [frame(1, { type: 'turn_started', messageId: 'first', content: 'First' })];
    act(() => state.listeners.get(MessageType.SESSION_LOADED)?.({ payload: {
      sessionId: 'native-session', runtimeId: 'native', messages: [], engineEvents: older, hasMore: false, oldestUuid: '1', prepend: true,
    } }));
    expect(state.prependNativeEvents).toHaveBeenCalledWith('native-session', older);
    expect(state.loadMessages).toHaveBeenCalledTimes(1);
    expect(state.prependOlderMessages).not.toHaveBeenCalled();
    expect(state.setPaginationState).toHaveBeenLastCalledWith(false, '1');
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

describe('SessionLoader when the session load fails', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    state.connected = true;
    state.bridgeConnected = true;
    state.sessionId = 'a';
    state.created.clear();
    state.listeners.clear();
    state.loadSessions.mockResolvedValue(undefined);
  });

  it('logs the failure and tells the user while the bridge is still connected', async () => {
    const failure = new Error('timed out');
    state.load.mockRejectedValue(failure);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<SessionLoader><span>chat</span></SessionLoader>);
    await act(async () => {});

    expect(logged).toHaveBeenCalledWith('[SessionLoader] Failed to load session', 'a', failure);
    expect(state.toastError).toHaveBeenCalledExactlyOnceWith(
      'The conversation could not be loaded. Open it again to retry.',
      { id: 'session-load-failed' },
    );
    logged.mockRestore();
  });

  it('stays quiet when the load was cut by a disconnect, because reconnecting loads it again', async () => {
    state.load.mockRejectedValue(new Error('Bridge disconnected'));
    state.bridgeConnected = false;
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<SessionLoader><span>chat</span></SessionLoader>);
    await act(async () => {});

    expect(logged).toHaveBeenCalled();
    expect(state.toastError).not.toHaveBeenCalled();
    logged.mockRestore();
  });

  it('stays quiet when a load orphaned by a dropped socket times out after the reconnect loaded the session', async () => {
    let timeOutOrphan: (error: Error) => void = () => {};
    state.load.mockReset();
    state.load.mockImplementationOnce(() => new Promise((_resolve, reject) => { timeOutOrphan = reject; }));
    state.load.mockResolvedValue(undefined);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = false;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = true;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.load).toHaveBeenCalledTimes(2);

    // The first request is answered by nobody; it fails 30 s later, on a socket that is up again.
    timeOutOrphan(new Error('Request timeout'));
    await act(async () => {});

    expect(logged).toHaveBeenCalled();
    expect(state.toastError).not.toHaveBeenCalled();
    logged.mockRestore();
  });

  it('stays quiet when the load of a session the user has already left fails', async () => {
    let failFirst: (error: Error) => void = () => {};
    state.load.mockReset();
    state.load.mockImplementationOnce(() => new Promise((_resolve, reject) => { failFirst = reject; }));
    state.load.mockResolvedValue(undefined);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.sessionId = 'b';
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.load).toHaveBeenCalledTimes(2);

    failFirst(new Error('Request timeout'));
    await act(async () => {});

    expect(state.toastError).not.toHaveBeenCalled();
    logged.mockRestore();
  });

  it('still tells the user when the current load fails, even after an earlier reconnect', async () => {
    let failSecond: (error: Error) => void = () => {};
    state.load.mockReset();
    state.load.mockResolvedValue(undefined);
    state.load.mockResolvedValueOnce(undefined);
    state.load.mockImplementationOnce(() => new Promise((_resolve, reject) => { failSecond = reject; }));
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    const view = render(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = false;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    state.connected = true;
    view.rerender(<SessionLoader><span>chat</span></SessionLoader>);
    expect(state.load).toHaveBeenCalledTimes(2);

    failSecond(new Error('Request timeout'));
    await act(async () => {});

    expect(state.toastError).toHaveBeenCalledExactlyOnceWith(
      'The conversation could not be loaded. Open it again to retry.',
      { id: 'session-load-failed' },
    );
    logged.mockRestore();
  });

  /*
   * A window restored from desktop-state.json opens on `sessions/<id>` for a conversation that was
   * deleted since. The page must not sit on an empty chat or loop: the core answers SESSION_LOADED
   * with `notFound`, and the loader moves the window to a new chat of the same project.
   */
  describe('a window restored onto a conversation that no longer exists', () => {
    function notFound(sessionId: string) {
      act(() => {
        state.listeners.get(MessageType.SESSION_LOADED)?.({ payload: { sessionId, messages: [], notFound: true } });
      });
    }

    it('moves to a new chat of the same project, once, without loading it as an empty history', () => {
      state.sessionId = 'deleted-since';
      render(<SessionLoader><span>chat</span></SessionLoader>);
      expect(state.load).toHaveBeenCalledExactlyOnceWith('deleted-since', '/fixture/project', undefined);

      notFound('deleted-since');

      expect(state.navigateToNewSession).toHaveBeenCalledTimes(1);
      expect(state.loadMessages).not.toHaveBeenCalled();
      expect(state.toastError).not.toHaveBeenCalled();
    });

    it('does not do that for a conversation this window just created (its history is not written yet)', () => {
      state.created.add('fresh');
      state.sessionId = 'fresh';
      render(<SessionLoader><span>chat</span></SessionLoader>);

      notFound('fresh');

      expect(state.navigateToNewSession).not.toHaveBeenCalled();
    });

    it('ignores a not-found answer for a conversation the window has already left', () => {
      state.sessionId = 'other';
      render(<SessionLoader><span>chat</span></SessionLoader>);

      notFound('deleted-since');

      expect(state.navigateToNewSession).not.toHaveBeenCalled();
    });
  });
});
