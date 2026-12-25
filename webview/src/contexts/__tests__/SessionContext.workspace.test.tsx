import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, act } from '@testing-library/react';
import React from 'react';
import { SessionProvider, useSessionContext, SESSION_PAGE_SIZE } from '../SessionContext';
import { SessionMetaDto } from '@/dto';
import { MessageType } from '@/shared';

const handlers = new Map<string, Array<(message: { payload: unknown }) => void>>();
const mockSubscribe = vi.fn((type: string, handler: (message: { payload: unknown }) => void) => {
  handlers.set(type, [...(handlers.get(type) ?? []), handler]);
  return vi.fn();
});
vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({ subscribe: mockSubscribe, send: vi.fn().mockResolvedValue(undefined), isConnected: true }),
}));

const mockSessionsIndex = vi.fn();
const mockSessionsCreate = vi.fn();
const mockApi = { sessions: { index: mockSessionsIndex, create: mockSessionsCreate }, setWorkingDir: vi.fn() };
vi.mock('../ApiContext', () => ({ useApi: () => mockApi }));
vi.mock('../../adapters', () => ({ getAdapter: () => ({}), onBridgeReady: vi.fn() }));

let workspaceId: string | null = null;
let rootDir = '/work/ai-bridge';
vi.mock('../WorkingDirContext', () => ({
  useWorkingDir: () => ({
    workingDirectory: rootDir,
    setWorkingDirectory: vi.fn(),
    rootDir,
    workspaceId,
  }),
}));

let workspaces: { sessions: Record<string, string>; visible: Array<{ id: string; mainProject?: string }> } | null = null;
vi.mock('../WorkspacesContext', () => ({ useWorkspacesOrNull: () => workspaces }));

vi.mock('../ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: { permissions: {} } }) }));
let nested = false;
vi.mock('../SettingsContext', () => ({
  useSettingsOrNull: () => ({ settings: { includeNestedSessions: nested }, isLoading: false }),
}));

let pathname = '/sessions/new';
const mockNavigate = vi.fn();
vi.mock('react-router-dom', () => ({
  useNavigate: () => mockNavigate,
  useLocation: () => ({ pathname }),
  useParams: () => ({}),
}));

function Consumer({ onMount }: { onMount: (ctx: ReturnType<typeof useSessionContext>) => void }) {
  const ctx = useSessionContext();
  React.useEffect(() => { onMount(ctx); }, [onMount, ctx]);
  return null;
}

async function mount() {
  return (await mountWithUpdates()).ctx;
}

/** [mount], and a way to render again after the mocked workspaces were changed (a WORKSPACES_UPDATED). */
async function mountWithUpdates() {
  let captured: ReturnType<typeof useSessionContext> | null = null;
  const tree = () => <SessionProvider><Consumer onMount={(ctx) => { captured = ctx; }} /></SessionProvider>;
  const view = render(tree());
  await act(async () => { await captured!.loadSessions(); });
  return {
    ctx: () => captured!,
    update: async () => { await act(async () => { view.rerender(tree()); }); },
  };
}

const row = (id: string) => Object.assign(new SessionMetaDto(), {
  id, title: id, createdAt: new Date(1), updatedAt: new Date(id.length), messageCount: 1, isSidechain: false,
});

beforeEach(() => {
  vi.clearAllMocks();
  handlers.clear();
  workspaceId = null;
  rootDir = '/work/ai-bridge';
  workspaces = null;
  nested = false;
  pathname = '/sessions/new';
  mockSessionsIndex.mockResolvedValue({ sessions: [], hasMore: false, nextOffset: 0 });
  mockSessionsCreate.mockResolvedValue(undefined);
});

describe('the session list in a workspace window', () => {
  it('asks for the workspace\'s chats: its main project as the directory, and its id', async () => {
    workspaceId = 'w1';
    await mount();
    expect(mockSessionsIndex).toHaveBeenCalledWith('/work/ai-bridge', false, { limit: SESSION_PAGE_SIZE }, 'w1');
  });

  it('lists only the workspace\'s own chats even when nested sessions are switched on', async () => {
    workspaceId = 'w1';
    nested = true;
    await mount();
    expect(mockSessionsIndex).toHaveBeenCalledWith('/work/ai-bridge', false, expect.anything(), 'w1');
  });

  it('a project window asks exactly as it always has, with no workspace argument', async () => {
    nested = true;
    await mount();
    expect(mockSessionsIndex.mock.calls[0]).toEqual(['/work/ai-bridge', true, { limit: SESSION_PAGE_SIZE }]);
  });

  it('is exposed, so a new chat can be sent with it', async () => {
    workspaceId = 'w1';
    const ctx = await mount();
    expect(ctx().workspaceId).toBe('w1');
  });
});

describe('moving around a workspace window', () => {
  it('a new chat starts in the workspace: CREATE_SESSION and the URL both carry it', async () => {
    workspaceId = 'w1';
    const ctx = await mount();
    act(() => ctx().resetToNewSession());
    expect(mockSessionsCreate).toHaveBeenCalledWith('w1');
    expect(mockNavigate.mock.calls[0][0]).toBe('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
  });

  it('opening a chat from the list stays in the workspace', async () => {
    workspaceId = 'w1';
    const ctx = await mount();
    act(() => ctx().navigateToSession('abc'));
    expect(mockNavigate.mock.calls[0][0]).toBe('/sessions/abc?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
  });

  it('a project window\'s URLs are unchanged', async () => {
    const ctx = await mount();
    act(() => ctx().resetToNewSession());
    act(() => ctx().navigateToSession('abc'));
    expect(mockSessionsCreate).toHaveBeenCalledWith(null);
    expect(mockNavigate.mock.calls.map((call) => call[0])).toEqual([
      '/sessions/new?workingDir=%2Fwork%2Fai-bridge',
      '/sessions/abc?workingDir=%2Fwork%2Fai-bridge',
    ]);
  });
});

describe('a window that moves', () => {
  it('says that its rows are those of the last place until the list of the new one has come', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: [row('aaa')], hasMore: false, nextOffset: 0 });
    const view = await mountWithUpdates();
    const ids = () => view.ctx().sessions.map((session) => session.id);
    act(() => view.ctx().addNewSession('fresh', 'first prompt'));
    // The row of a new chat names the folder it started in, as the core's rows do.
    expect(view.ctx().sessions[0]).toMatchObject({ id: 'fresh', sessionDir: '/work/ai-bridge' });
    expect(view.ctx().sessionsOfLastPlace).toBe(false);

    let answer: (list: unknown) => void = () => {};
    mockSessionsIndex.mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
    workspaceId = 'w1';
    await view.update();
    act(() => { void view.ctx().loadSessions(); });
    expect(ids()).toEqual(['fresh', 'aaa']);
    expect(view.ctx().sessionsOfLastPlace).toBe(true);
    await act(async () => { answer({ sessions: [row('bb')], hasMore: false, nextOffset: 0 }); });
    expect(ids()).toEqual(['bb']);
    expect(view.ctx().sessionsOfLastPlace).toBe(false);
  });

  it('takes a chat started where the list could not be loaded for one of that folder', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: [row('aaa')], hasMore: false, nextOffset: 0 });
    const view = await mountWithUpdates();
    mockSessionsIndex.mockRejectedValue(new Error('not now'));
    rootDir = '/work/site';
    await view.update();
    await act(async () => { await view.ctx().loadSessions().catch(() => undefined); });
    act(() => view.ctx().addNewSession('fresh', 'first prompt'));
    expect(view.ctx().sessions.map((session) => session.id)).toEqual(['fresh']);
    expect(view.ctx().sessionsOfLastPlace).toBe(false);
  });
});

describe('SESSIONS_UPDATED', () => {
  const upsert = (sessionId: string) => act(() => {
    for (const handler of handlers.get(MessageType.SESSIONS_UPDATED) ?? []) {
      handler({ payload: { action: 'upsert', session: { sessionId, sessionDir: '/work/ai-bridge' } } });
    }
  });

  it('a project window does not reload the list for a chat that belongs to a workspace', async () => {
    workspaces = { sessions: { wsChat: 'w1' }, visible: [{ id: 'w1' }] };
    await mount();
    mockSessionsIndex.mockClear();
    upsert('wsChat');
    expect(mockSessionsIndex).not.toHaveBeenCalled();
  });

  it('...but still reloads for a chat it does not know, and for one in a workspace nobody lists', async () => {
    workspaces = { sessions: { hiddenChat: 'w9' }, visible: [{ id: 'w1' }] };
    await mount();
    mockSessionsIndex.mockClear();
    upsert('plainChat');
    upsert('hiddenChat');
    expect(mockSessionsIndex).toHaveBeenCalledTimes(2);
  });

  it('a workspace window reloads for a new chat of its own', async () => {
    workspaceId = 'w1';
    workspaces = { sessions: { wsChat: 'w1' }, visible: [{ id: 'w1' }] };
    await mount();
    mockSessionsIndex.mockClear();
    upsert('wsChat');
    expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
  });
});

describe('the list of a project window follows chats moving into or out of a workspace', () => {
  const MAIN = '/work/ai-bridge';
  const listed = (id: string, mainProject = MAIN) => ({ id, mainProject });
  const ids = (ctx: () => ReturnType<typeof useSessionContext>) => ctx().sessions.map((s) => s.id);

  beforeEach(() => {
    mockSessionsIndex.mockResolvedValue({ sessions: [row('aaa'), row('bb')], hasMore: false, nextOffset: 0 });
  });

  describe('a new chat (the @ menu saved it as a workspace, or it was opened in one)', () => {
    it('is not put in the list when it belongs to a workspace that is listed', async () => {
      workspaces = { sessions: { fresh: 'w1' }, visible: [listed('w1')] };
      const ctx = await mount();
      act(() => ctx().addNewSession('fresh', 'first prompt'));
      expect(ids(ctx)).toEqual(['aaa', 'bb']);
    });

    it('is not put in a workspace window\'s list when it belongs to another listed workspace', async () => {
      workspaceId = 'w1';
      workspaces = { sessions: { fresh: 'w2' }, visible: [listed('w1'), listed('w2')] };
      const ctx = await mount();
      act(() => ctx().addNewSession('fresh', 'first prompt'));
      expect(ids(ctx)).toEqual(['aaa', 'bb']);
    });

    it('is put in the list of its own workspace window', async () => {
      workspaceId = 'w1';
      workspaces = { sessions: { fresh: 'w1' }, visible: [listed('w1')] };
      const ctx = await mount();
      act(() => ctx().addNewSession('fresh', 'first prompt'));
      expect(ids(ctx)).toEqual(['fresh', 'aaa', 'bb']);
    });

    it('stays in a project\'s list when its workspace is hidden, and when it has none', async () => {
      workspaces = { sessions: { linked: 'hidden-one' }, visible: [listed('w1')] };
      const ctx = await mount();
      act(() => ctx().addNewSession('linked', 'with a link'));
      act(() => ctx().addNewSession('plain', 'without'));
      expect(ids(ctx)).toEqual(['plain', 'linked', 'aaa', 'bb']);
    });
  });

  describe('a chat that already is in the list', () => {
    it('leaves it at once when it is saved as a workspace (no request needed)', async () => {
      workspaces = { sessions: { aaa: 'hidden-one' }, visible: [] };
      const view = await mountWithUpdates();
      expect(ids(view.ctx)).toEqual(['aaa', 'bb']);
      mockSessionsIndex.mockClear();

      // The workspace it was linked into is saved: it is listed now, and its chat is not a project's.
      workspaces = { sessions: { aaa: 'hidden-one' }, visible: [listed('hidden-one')] };
      await view.update();
      expect(ids(view.ctx)).toEqual(['bb']);
      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('leaves it when it is mapped to a workspace some other window made', async () => {
      workspaces = { sessions: {}, visible: [listed('w1')] };
      const view = await mountWithUpdates();
      workspaces = { sessions: { bb: 'w1' }, visible: [listed('w1')] };
      await view.update();
      expect(ids(view.ctx)).toEqual(['aaa']);
    });

    it('stays when the update does not concern it', async () => {
      workspaces = { sessions: { other: 'w1' }, visible: [listed('w1')] };
      const view = await mountWithUpdates();
      workspaces = { sessions: { other: 'w1', more: 'w1' }, visible: [listed('w1')] };
      await view.update();
      expect(ids(view.ctx)).toEqual(['aaa', 'bb']);
    });
  });

  describe('chats that come back to the project', () => {
    const before = () => ({ sessions: { back: 'w1' }, visible: [listed('w1')] });

    it('are fetched again when the workspace was deleted elsewhere', async () => {
      workspaces = before();
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: {}, visible: [] };
      await view.update();
      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
      expect(mockSessionsIndex).toHaveBeenCalledWith(MAIN, false, { limit: SESSION_PAGE_SIZE });
    });

    it('are fetched again when the workspace became hidden', async () => {
      workspaces = before();
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: { back: 'w1' }, visible: [] };
      await view.update();
      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
    });

    it('are fetched again when a mapping left the map', async () => {
      workspaces = before();
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: {}, visible: [listed('w1')] };
      await view.update();
      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
    });

    it('are not fetched for when the workspace belongs to another project', async () => {
      workspaces = { sessions: { back: 'w1' }, visible: [listed('w1', '/work/elsewhere')] };
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: {}, visible: [] };
      await view.update();
      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('are fetched for when the workspace\'s project is inside the listed one and nested chats are on', async () => {
      nested = true;
      workspaces = { sessions: { back: 'w1' }, visible: [listed('w1', `${MAIN}/packages/app`)] };
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: {}, visible: [] };
      await view.update();
      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
    });

    it('nothing is fetched for a first answer, or for an update that changes no listing', async () => {
      workspaces = { sessions: {}, visible: [] };
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = before();
      await view.update();
      workspaces = { sessions: { back: 'w1', more: 'w1' }, visible: [listed('w1')] };
      await view.update();
      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('a workspace window keeps its own list (its workspace going away is handled by leaving it)', async () => {
      workspaceId = 'w1';
      workspaces = before();
      const view = await mountWithUpdates();
      mockSessionsIndex.mockClear();
      workspaces = { sessions: {}, visible: [] };
      await view.update();
      expect(mockSessionsIndex).not.toHaveBeenCalled();
      expect(ids(view.ctx)).toEqual(['aaa', 'bb']);
    });
  });
});
