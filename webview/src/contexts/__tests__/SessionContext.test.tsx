import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, act, waitFor } from '@testing-library/react';
import React from 'react';
import { SessionProvider, useSessionContext, SESSION_PAGE_SIZE } from '../SessionContext';
import type { SessionMetaDto } from '../../dto/session/SessionDto';
import { MessageType, engineCapabilitiesFor } from '@/shared';
import { resolveChatHarness } from '@/hooks/useChatHarness';

// Mock contexts
const mockSubscribe = vi.fn(() => vi.fn());
// Resolves, because the real `send` returns a Promise (useBridge) and callers
// chain onto it. A bare vi.fn() returning undefined let a caller that awaits or
// catches blow up here while working in the app.
const mockSend = vi.fn().mockResolvedValue(undefined);
let mockIsConnected = true;

vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({
    subscribe: mockSubscribe,
    send: mockSend,
    isConnected: mockIsConnected,
  }),
}));

// Mock API
const mockSessionsIndex = vi.fn();
const mockSessionsLoad = vi.fn();
const mockSessionsDestroy = vi.fn();
const mockSessionsRename = vi.fn();
const mockSessionsCreate = vi.fn();
const mockSetWorkingDir = vi.fn();

const mockApi = {
  sessions: {
    index: mockSessionsIndex,
    load: mockSessionsLoad,
    destroy: mockSessionsDestroy,
    rename: mockSessionsRename,
    create: mockSessionsCreate,
  },
  setWorkingDir: mockSetWorkingDir,
};

vi.mock('../ApiContext', () => ({
  useApi: () => mockApi,
}));

vi.mock('../../adapters', () => ({
  getAdapter: () => ({
    openNewTab: vi.fn().mockResolvedValue(undefined),
    openSettings: vi.fn().mockResolvedValue(undefined),
  }),
  onBridgeReady: vi.fn(),
}));

// Mock WorkingDirContext
let mockWorkingDirectory: string | null = '/test/workspace';
const mockSetWorkingDirectory = vi.fn((dir: string | null) => {
  mockWorkingDirectory = dir;
});

vi.mock('../WorkingDirContext', () => ({
  useWorkingDir: () => ({
    workingDirectory: mockWorkingDirectory,
    setWorkingDirectory: mockSetWorkingDirectory,
    // Mirrors the real resolution: absent `?rootDir=` means the anchor and the
    // session's directory coincide, which is what these tests exercise.
    rootDir: mockWorkingDirectory,
  }),
}));

// The settings object the backend has delivered so far. Before the host
// connects there is no `permissions` block at all — tests flip this to simulate
// settings arriving late, which is exactly the race that broke #264.
let mockClaudeSettings: { permissions: Record<string, unknown> } = { permissions: {} };
// Whether those settings are still on their way. Loaded settings that name no default mode mean
// the app's default, bypass; settings still loading mean nothing yet.
let mockClaudeSettingsLoading = false;
vi.mock('../ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({
    settings: mockClaudeSettings,
    scopeSettings: {},
    isLoading: mockClaudeSettingsLoading,
    scope: 'global',
    setScope: vi.fn(),
    updateSetting: vi.fn(),
    resetToGlobal: vi.fn(),
  }),
}));

// What SettingsContext has delivered so far. null reproduces "no provider",
// which is what the rest of this file renders and what every test other than
// the deferral ones relies on.
let mockSettings: { settings: Record<string, unknown>; isLoading: boolean } | null = null;
vi.mock('../SettingsContext', () => ({
  useSettingsOrNull: () => mockSettings,
}));

// Mock react-router-dom
let mockPathname = '/';
const mockNavigate = vi.fn((path: string, _options?: unknown) => {
  if (typeof path === 'string') {
    // Strip query string for pathname tracking
    mockPathname = path.split('?')[0];
  }
});
vi.mock('react-router-dom', () => ({
  useNavigate: () => mockNavigate,
  useLocation: () => ({ pathname: mockPathname }),
  useParams: () => ({}),
}));

// Test data
const mockSessionDtos: SessionMetaDto[] = [
  {
    id: 'session-1',
    title: 'Chat 1',
    createdAt: new Date('2026-02-02T10:00:00Z'),
    updatedAt: new Date('2026-02-02T11:00:00Z'),
    messageCount: 5,
    isSidechain: false,
  },
  {
    id: 'session-2',
    title: 'Chat 2',
    createdAt: new Date('2026-02-01T09:00:00Z'),
    updatedAt: new Date('2026-02-01T10:00:00Z'),
    messageCount: 3,
    isSidechain: false,
  },
];

// Test helper component
interface TestConsumerProps {
  onMount: (ctx: ReturnType<typeof useSessionContext>) => void;
}

function TestConsumer({ onMount }: TestConsumerProps) {
  const ctx = useSessionContext();
  React.useEffect(() => {
    onMount(ctx);
  }, [onMount, ctx]);
  return null;
}

describe('SessionContext', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockPathname = '/';
    mockIsConnected = true;
    mockSettings = null;
    mockClaudeSettings = { permissions: {} };
    mockClaudeSettingsLoading = false;
    mockWorkingDirectory = '/test/workspace';
    mockSessionsIndex.mockResolvedValue({ sessions: [] });
    mockSessionsLoad.mockResolvedValue(undefined);
    mockSessionsDestroy.mockResolvedValue(undefined);
    mockSessionsCreate.mockResolvedValue(undefined);
  });

  it('loadSessions - updates the sessions state after the API call', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
    await waitFor(() => {
      expect(capturedCtx?.sessions).toHaveLength(2);
      expect(capturedCtx?.sessions[0].id).toBe('session-1');
      expect(capturedCtx?.sessions[0].title).toBe('Chat 1');
      expect(capturedCtx?.sessions[1].id).toBe('session-2');
    });
  });

  describe('loadSessions - a window that moved to another folder', () => {
    const row = (id: string): SessionMetaDto => ({ ...mockSessionDtos[0], id, title: id });

    it('does not show the answer for the folder it left over the list of the folder it is in', async () => {
      let answerProject: (value: { sessions: SessionMetaDto[] }) => void = () => {};
      mockSessionsIndex.mockImplementation((dir: string) => (dir === '/test/workspace'
        ? new Promise((resolve) => { answerProject = resolve; })
        : Promise.resolve({ sessions: [row('chat-1')] })));

      let ctx: ReturnType<typeof useSessionContext> | null = null;
      const tree = () => (
        <SessionProvider>
          <TestConsumer onMount={(value) => { ctx = value; }} />
        </SessionProvider>
      );
      const view = render(tree());
      // The project's listing is still on its way when the window moves to the chat folder.
      act(() => { void ctx?.loadSessions(); });
      mockWorkingDirectory = '/chats';
      view.rerender(tree());
      await act(async () => { await ctx?.loadSessions(); });
      expect(ctx!.sessions.map((session) => session.id)).toEqual(['chat-1']);

      await act(async () => { answerProject({ sessions: [row('project-1'), row('project-2')] }); });
      expect(ctx!.sessions.map((session) => session.id)).toEqual(['chat-1']);
      expect(ctx!.isLoading).toBe(false);
    });

    it('lists nothing of the folder it left while the new folder loads, or when its listing fails', async () => {
      mockSessionsIndex.mockResolvedValueOnce({ sessions: [row('project-1')] });
      let ctx: ReturnType<typeof useSessionContext> | null = null;
      const tree = () => (
        <SessionProvider>
          <TestConsumer onMount={(value) => { ctx = value; }} />
        </SessionProvider>
      );
      const view = render(tree());
      await act(async () => { await ctx?.loadSessions(); });
      expect(ctx!.sessions.map((session) => session.id)).toEqual(['project-1']);

      mockSessionsIndex.mockRejectedValueOnce(new Error('timeout'));
      mockWorkingDirectory = '/chats';
      view.rerender(tree());
      await act(async () => { await ctx?.loadSessions(); });
      expect(ctx!.sessions).toEqual([]);
    });
  });

  it('starts a built-in chat in bypass whatever the settings say, and keeps the mode the user picks', () => {
    mockSettings = { settings: { harness: 'native' }, isLoading: false };
    // A repository's default and Claude Code's own bypass policy are not read for a built-in chat.
    mockClaudeSettings = { permissions: { defaultMode: 'plan', disableBypassPermissionsMode: 'disable' } };
    mockPathname = '/';
    let current!: ReturnType<typeof useSessionContext>;
    const onMount = (context: ReturnType<typeof useSessionContext>) => { current = context; };
    render(<SessionProvider><TestConsumer onMount={onMount} /></SessionProvider>);
    expect(current.inputMode).toBe('bypass');
    expect(current.requestedInputMode).toBe('bypass');
    expect(current.availableModes).toEqual(['ask_before_edit', 'plan', 'bypass']);

    act(() => current.setInputMode('ask_before_edit'));
    expect(current.inputMode).toBe('ask_before_edit');
    expect(current.requestedInputMode).toBe('ask_before_edit');
  });

  it('keeps a restored native runtime authoritative outside the first rail page and scoped to its session', async () => {
    mockSettings = { settings: { harness: 'claude' }, isLoading: false };
    mockClaudeSettings = { permissions: { defaultMode: 'bypassPermissions' } };
    mockPathname = '/sessions/older-native';
    mockSessionsIndex.mockResolvedValue({ sessions: Array.from({ length: 30 }, (_, index) => ({
      ...mockSessionDtos[0], id: `recent-${index}`,
    })), hasMore: true, nextOffset: 30 });
    let current!: ReturnType<typeof useSessionContext>;
    const onMount = (context: ReturnType<typeof useSessionContext>) => { current = context; };
    const view = render(<SessionProvider><TestConsumer onMount={onMount} /></SessionProvider>);
    await act(async () => { await current.loadSessions(); });
    await waitFor(() => expect(current.sessions).toHaveLength(30));
    expect(current.currentSession).toBeNull();
    expect(current.currentSessionHarness).toBeNull();
    const loaded = (payload: Record<string, unknown>) => {
      const calls = (mockSubscribe.mock.calls as unknown as [string, (message: unknown) => void][])
        .filter(([type]) => type === MessageType.SESSION_LOADED);
      act(() => calls[calls.length - 1][1]({ payload }));
    };
    loaded({ sessionId: 'older-native', runtimeId: 'native', harness: 'native', messages: [] });
    expect(current.currentSession).toBeNull();
    expect(current.currentSessionHarness).toBe('native');
    // A built-in chat starts in bypass, the app's default, whatever a repository's defaultMode says.
    expect(current.inputMode).toBe('bypass');
    expect(current.availableModes).toEqual(['ask_before_edit', 'plan', 'bypass']);
    const harness = resolveChatHarness(current.currentSession, 'claude', current.currentSessionHarness);
    expect(harness).toBe('native');
    expect(engineCapabilitiesFor(harness)).toMatchObject({ attachments: false, mcp: true, modelSwitch: true });

    mockPathname = '/sessions/other-old-session';
    view.rerender(<SessionProvider><TestConsumer onMount={onMount} /></SessionProvider>);
    expect(current.currentSessionHarness).toBeNull();
    loaded({ sessionId: 'older-native', runtimeId: 'native', messages: [] });
    expect(current.currentSessionHarness).toBeNull();
    loaded({ sessionId: 'other-old-session', messages: [] });
    expect(current.currentSessionHarness).toBe('claude');
    expect(current.availableModes).toContain('bypass');

    mockPathname = '/';
    view.rerender(<SessionProvider><TestConsumer onMount={onMount} /></SessionProvider>);
    expect(current.currentSessionHarness).toBe('claude');
    mockPathname = '/sessions/older-native';
    view.rerender(<SessionProvider><TestConsumer onMount={onMount} /></SessionProvider>);
    expect(current.currentSessionHarness).toBe('native');
  });

  it.each([
    ['deepseek', 'deepseek'],
    ['claude', undefined],
  ])('addNewSession marks a chat started on the %s harness the way the listing does', async (configured, expected) => {
    mockSettings = { settings: { harness: configured }, isLoading: false };
    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    act(() => {
      capturedCtx?.addNewSession('new-session-1', 'selam');
    });

    await waitFor(() => expect(capturedCtx?.sessions[0]?.id).toBe('new-session-1'));
    expect(capturedCtx!.sessions[0].harness).toBe(expected);
  });

  // The "include nested sessions" setting decides WHICH directories are listed,
  // so listing before it arrives spends a whole scan producing a list that is
  // discarded when the real value lands. Measured on this project: the wasted
  // narrow scan was 2273ms and the widened one that replaced it 3242ms.
  describe('loadSessions - waiting for the listing scope', () => {
    it('does not list while the settings that decide the scope are still loading', async () => {
      mockSettings = { settings: {}, isLoading: true };
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('lists once the settings arrive, using the scope they carry', async () => {
      mockSettings = { settings: { includeNestedSessions: true }, isLoading: false };
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
      expect(mockSessionsIndex).toHaveBeenCalledWith('/test/workspace', true, {
        limit: SESSION_PAGE_SIZE,
      });
    });

    it('lists immediately when no settings provider will ever answer', async () => {
      // Absent provider is not "pending" — nothing is coming, so the default
      // scope stands and waiting would hang the list forever.
      mockSettings = null;
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      expect(mockSessionsIndex).toHaveBeenCalledTimes(1);
      expect(mockSessionsIndex).toHaveBeenCalledWith('/test/workspace', false, {
        limit: SESSION_PAGE_SIZE,
      });
    });
  });

  // The backend broadcasts an upsert to every tab at the end of every turn.
  // A tab must only reload its list for a session that can appear in it.
  describe('SESSIONS_UPDATED - cross-tab list sync', () => {
    function emitSessionsUpdated(payload: unknown) {
      const calls = (mockSubscribe.mock.calls as unknown as [string, (message: unknown) => void][])
        .filter(([type]) => type === MessageType.SESSIONS_UPDATED);
      const handler = calls[calls.length - 1][1];
      act(() => handler({ type: MessageType.SESSIONS_UPDATED, payload }));
    }

    async function renderLoaded() {
      mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });
      await waitFor(() => expect(capturedCtx?.sessions).toHaveLength(2));
      mockSessionsIndex.mockClear();
      return () => capturedCtx!;
    }

    it('ignores a turn that ended in another project', async () => {
      await renderLoaded();

      emitSessionsUpdated({ action: 'upsert', session: { sessionId: 'elsewhere', sessionDir: '/other/project' } });

      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('reloads for a session new to the listed directory', async () => {
      await renderLoaded();

      emitSessionsUpdated({ action: 'upsert', session: { sessionId: 'new-one', sessionDir: '/test/workspace' } });

      await waitFor(() => expect(mockSessionsIndex).toHaveBeenCalledTimes(1));
    });

    it.each([
      [true, 1],
      [false, 0],
    ])('reloads for a nested directory only when nested sessions are listed (nested: %s)', async (nested, reloads) => {
      mockSettings = { settings: { includeNestedSessions: nested }, isLoading: false };
      await renderLoaded();

      emitSessionsUpdated({ action: 'upsert', session: { sessionId: 'deep', sessionDir: '/test/workspace/sub' } });

      await act(async () => {});
      expect(mockSessionsIndex).toHaveBeenCalledTimes(reloads);
    });

    it('moves a listed session to the top without reloading', async () => {
      const ctx = await renderLoaded();

      emitSessionsUpdated({ action: 'upsert', session: { sessionId: 'session-2', sessionDir: '/test/workspace' } });

      await waitFor(() => expect(ctx().sessions.map((s) => s.id)).toEqual(['session-2', 'session-1']));
      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });
  });

  // Titles are settled by reading transcripts, so a page is a count of files
  // opened. These fix the contract that makes that saving real: ask for one
  // page, continue from where the backend stopped, and fetch the rest only when
  // the user does something that needs it.
  describe('paging', () => {
    function page(ids: string[], hasMore: boolean, nextOffset: number) {
      return {
        sessions: ids.map((id) => ({
          id,
          title: id,
          createdAt: new Date('2026-02-01T00:00:00Z'),
          updatedAt: new Date(`2026-02-0${ids.indexOf(id) + 1}T00:00:00Z`),
          messageCount: null,
          isSidechain: false,
        })) as unknown as SessionMetaDto[],
        hasMore,
        nextOffset,
      };
    }

    it('asks for one page rather than the whole list', async () => {
      mockSessionsIndex.mockResolvedValue(page(['a'], true, 30));
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      expect(mockSessionsIndex).toHaveBeenCalledWith('/test/workspace', false, {
        limit: SESSION_PAGE_SIZE,
      });
      await waitFor(() => expect(capturedCtx?.hasMoreSessions).toBe(true));
    });

    it('continues from the offset the backend reported, not from the row count', async () => {
      // The backend skips sessions the list does not show, so its position runs
      // ahead of the rows returned. Continuing from the row count would re-read
      // the skipped ones and could return them again.
      mockSessionsIndex.mockResolvedValueOnce(page(['a', 'b'], true, 5));
      mockSessionsIndex.mockResolvedValueOnce(page(['c'], false, 9));
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });
      await act(async () => {
        await capturedCtx?.loadMoreSessions();
      });

      expect(mockSessionsIndex).toHaveBeenLastCalledWith('/test/workspace', false, {
        offset: 5,
        limit: SESSION_PAGE_SIZE,
      });
      await waitFor(() => {
        expect(capturedCtx?.sessions.map((s) => s.id)).toHaveLength(3);
        expect(capturedCtx?.hasMoreSessions).toBe(false);
      });
    });

    it('appends the next page instead of replacing what is shown', async () => {
      mockSessionsIndex.mockResolvedValueOnce(page(['a'], true, 1));
      mockSessionsIndex.mockResolvedValueOnce(page(['b'], false, 2));
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });
      await act(async () => {
        await capturedCtx?.loadMoreSessions();
      });

      await waitFor(() => expect(capturedCtx?.sessions).toHaveLength(2));
    });

    it('does nothing more once the list is complete', async () => {
      mockSessionsIndex.mockResolvedValue(page(['a'], false, 1));
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });
      mockSessionsIndex.mockClear();
      await act(async () => {
        await capturedCtx?.loadMoreSessions();
      });

      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('fetches everything left in one request when asked for all of it', async () => {
      // Searching filters what the client holds, so it needs all of it, and one
      // request for the remainder beats walking there a page at a time.
      mockSessionsIndex.mockResolvedValueOnce(page(['a'], true, 30));
      mockSessionsIndex.mockResolvedValueOnce(page(['b'], false, 200));
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      await act(async () => {
        await capturedCtx?.loadSessions();
      });
      await act(async () => {
        await capturedCtx?.loadAllSessions();
      });

      expect(mockSessionsIndex).toHaveBeenLastCalledWith('/test/workspace', false, {
        offset: 30,
        limit: undefined,
      });
    });
  });

  it('loadSessions - exposes serviceError as sessionsServiceError state', async () => {
    const serviceError = { type: MessageType.WSL_HOST_MISMATCH, reason: 'inside WSL' };
    mockSessionsIndex.mockResolvedValue({ sessions: [], serviceError });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await waitFor(() => {
      expect(capturedCtx?.sessionsServiceError).toEqual(serviceError);
      expect(capturedCtx?.sessions).toHaveLength(0);
    });
  });

  it('loadSessions - sessionsServiceError is null when no serviceError is returned', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await waitFor(() => {
      expect(capturedCtx?.sessionsServiceError).toBeNull();
    });
  });

  it('loadSessions - a rejected reload resets a stale sessionsServiceError from a previous successful load', async () => {
    const serviceError = { type: MessageType.WSL_HOST_MISMATCH, reason: 'inside WSL' };
    mockSessionsIndex.mockResolvedValueOnce({ sessions: [], serviceError });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await waitFor(() => {
      expect(capturedCtx?.sessionsServiceError).toEqual(serviceError);
    });

    mockSessionsIndex.mockRejectedValueOnce(new Error('transient bridge error'));

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await waitFor(() => {
      expect(capturedCtx?.sessionsServiceError).toBeNull();
    });
    // The rail says that the chats could not be loaded, until a listing succeeds.
    await waitFor(() => expect(capturedCtx?.sessionsFailed).toBe(true));
    await act(async () => {
      await capturedCtx?.loadSessions();
    });
    await waitFor(() => expect(capturedCtx?.sessionsFailed).toBe(false));
  });

  it('loadSessions - makes no API call when disconnected', async () => {
    mockIsConnected = false;

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    expect(mockSessionsIndex).not.toHaveBeenCalled();
    expect(capturedCtx!.sessions).toHaveLength(0);
  });

  it('switchSession - calls navigate on success', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    act(() => {
      capturedCtx?.switchSession('session-1');
    });

    // A desktop window has no back button of its own: moving between sessions replaces the entry
    expect(mockNavigate).toHaveBeenCalledWith(
      expect.stringContaining('/sessions/session-1'),
      expect.objectContaining({ replace: true })
    );
    await waitFor(() => {
      expect(capturedCtx?.sessionState).toBe('idle');
    });
  });

  it('switchSession - ignores a call with a nonexistent session ID', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    act(() => {
      capturedCtx?.switchSession('non-existent-id');
    });

    expect(mockNavigate).not.toHaveBeenCalled();
    expect(capturedCtx!.currentSessionId).toBeNull();
  });

  it('deleteSession - removes it from sessions on success', async () => {
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await act(async () => {
      await capturedCtx?.deleteSession('session-2');
    });

    expect(mockSessionsDestroy).toHaveBeenCalledWith('session-2', '/test/workspace');
    await waitFor(() => {
      expect(capturedCtx?.sessions).toHaveLength(1);
      expect(capturedCtx?.sessions[0].id).toBe('session-1');
    });
  });

  it('deleteSession - resets currentSessionId to null when the current session is deleted', async () => {
    // Start with current session already set via URL (SSOT)
    mockPathname = '/sessions/session-1';
    mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

    let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

    render(
      <SessionProvider>
        <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
      </SessionProvider>
    );

    await act(async () => {
      await capturedCtx?.loadSessions();
    });

    await act(async () => {
      await capturedCtx?.deleteSession('session-1');
    });

    expect(mockSessionsDestroy).toHaveBeenCalledWith('session-1', '/test/workspace');
    expect(mockNavigate).toHaveBeenLastCalledWith(
      expect.stringContaining('/sessions/new'),
      expect.objectContaining({ replace: true })
    );
    await waitFor(() => {
      expect(capturedCtx?.sessionState).toBe('idle');
    });
  });

  describe('inputMode - mode handling across session switches', () => {
    it('keeps the inputMode the user changed when addNewSession is called', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // The user switches the mode to plan
      act(() => {
        capturedCtx?.setInputMode('plan');
      });
      expect(capturedCtx!.inputMode).toBe('plan');

      // Submitting the first message creates a new session (addNewSession → URL change)
      act(() => {
        capturedCtx?.addNewSession('new-session-123', 'Hello world');
      });

      // The plan mode the user picked must survive creating the new session
      await waitFor(() => {
        expect(capturedCtx!.inputMode).toBe('plan');
      });
    });

    it('resets inputMode to the default when switchSession is called', async () => {
      mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      // The user switches the mode to plan
      act(() => {
        capturedCtx?.setInputMode('plan');
      });
      expect(capturedCtx!.inputMode).toBe('plan');

      // Switch to another session. currentSessionId derives from the URL, so observing
      // the path navigate changed requires a rerender.
      act(() => {
        capturedCtx?.switchSession('session-1');
      });
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // Once the session changes, the mode the previous session produced is dropped and the default
      // returns: settings that name none mean the app's default, bypass.
      await waitFor(() => {
        expect(capturedCtx!.inputMode).toBe('bypass');
      });
    });

    // #264: settings only arrive once the host is connected, so while the screen is
    // first drawn the permissions block is entirely empty. The value shown then does not mean
    // "settings are empty" but "not known yet", so the moment settings arrive — however late —
    // their default must show up on screen.
    it('applies the settings default even when settings arrive late', async () => {
      mockClaudeSettingsLoading = true;
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // Before connecting — settings have not been received, so the app's last-resort default shows
      expect(capturedCtx!.inputMode).toBe('ask_before_edit');

      // Settings arrive: the default mode the user saved was plan
      mockClaudeSettings = { permissions: { defaultMode: 'plan' } };
      mockClaudeSettingsLoading = false;
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      expect(capturedCtx!.inputMode).toBe('plan');
    });

    // #264: the screen has to show something, so it shows the app's last-resort default even when settings are unknown.
    // But that value must not be requested from the CLI — `--permission-mode default` does not mean
    // "follow the settings" but "ask for approval", so it would override the default mode the user set.
    // Having no mode to request (null) and the mode shown on screen are different values.
    it('has no mode to request from the CLI while settings are unknown', async () => {
      mockClaudeSettingsLoading = true;
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // Settings not arrived — the screen shows the app's last-resort default, but there is nothing to request from the CLI
      expect(capturedCtx!.inputMode).toBe('ask_before_edit');
      expect(capturedCtx!.requestedInputMode).toBeNull();

      // Settings arrive naming no default — now there is a mode to request: the app's default
      mockClaudeSettingsLoading = false;
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      expect(capturedCtx!.requestedInputMode).toBe('bypass');
    });

    it('asks instead when Claude Code disables bypass and settings name no default', () => {
      mockClaudeSettings = { permissions: { disableBypassPermissionsMode: 'disable' } };
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      expect(capturedCtx!.inputMode).toBe('ask_before_edit');
      expect(capturedCtx!.requestedInputMode).toBe('ask_before_edit');
    });

    it('requests the mode the user picks even while settings are unknown', async () => {
      mockClaudeSettingsLoading = true;
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      expect(capturedCtx!.requestedInputMode).toBeNull();

      act(() => {
        capturedCtx?.setInputMode('plan');
      });

      expect(capturedCtx!.requestedInputMode).toBe('plan');
    });

    // Changing the default mode on the settings screen must carry over to the input of a
    // session the user has not touched yet — the settings default is subscribed to, not copied.
    it('makes an untouched session follow a settings default change', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      mockClaudeSettings = { permissions: { defaultMode: 'plan' } };
      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      expect(capturedCtx!.inputMode).toBe('plan');

      mockClaudeSettings = { permissions: { defaultMode: 'acceptEdits' } };
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      expect(capturedCtx!.inputMode).toBe('auto_edit');
    });

    // #172: ChatInput unmounts while the AskUserQuestion panel or the plan approval panel is up
    // and remounts afterwards. If the running session's mode were overwritten by the settings
    // default meanwhile, the screen would show a looser mode while the CLI keeps the original one.
    it('keeps the mode the CLI reported when the settings default changes later', async () => {
      mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // The session is running in plan — the state it reaches when the CLI runs in plan on its
      // own, without the user pressing the mode button.
      act(() => {
        capturedCtx?.syncEffectiveMode('plan');
      });
      expect(capturedCtx!.inputMode).toBe('plan');

      // Settings arriving or changing afterwards keeps the running session's mode
      mockClaudeSettings = { permissions: { defaultMode: 'bypassPermissions' } };
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      expect(capturedCtx!.inputMode).toBe('plan');
    });

    it('keeps the mode the user picked when the settings default changes later', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      act(() => {
        capturedCtx?.setInputMode('plan');
      });
      expect(capturedCtx!.inputMode).toBe('plan');

      mockClaudeSettings = { permissions: { defaultMode: 'bypassPermissions' } };
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      expect(capturedCtx!.inputMode).toBe('plan');
    });

    // Reload ordering: the page renders (and shows the configured default) before
    // SESSION_LOADED arrives with the session's actual last mode — strictly later.
    // The restored mode must still win.
    it('lets a mode restored by a session load win even when it arrives after the settings default', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      mockClaudeSettings = { permissions: { defaultMode: 'bypassPermissions' } };
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );
      expect(capturedCtx!.inputMode).toBe('bypass');

      // SESSION_LOADED arrives afterward with the session's actual last mode.
      act(() => {
        capturedCtx?.syncEffectiveMode('plan');
      });

      expect(capturedCtx!.inputMode).toBe('plan');
    });

    it('applies the settings default again after a session switch', async () => {
      mockPathname = '/sessions/session-1';
      mockSessionsIndex.mockResolvedValue({ sessions: mockSessionDtos });
      mockClaudeSettings = { permissions: { defaultMode: 'bypassPermissions' } };

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      const { rerender } = render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      act(() => {
        capturedCtx?.setInputMode('plan');
      });
      expect(capturedCtx!.inputMode).toBe('plan');

      // Move to another session — currentSessionId derives from the URL, so the switch is only
      // observed after changing the path and rerendering.
      mockPathname = '/sessions/session-2';
      rerender(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // The mode the previous session produced no longer applies, so the settings default shows again
      await waitFor(() => {
        expect(capturedCtx!.inputMode).toBe('bypass');
      });
    });
  });

  describe('auto mode - exposure/sync/downgrade', () => {
    it('skips auto in the cycle when autoModeAvailable is false', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      // Starting from ask_before_edit, a full cycle must never reach auto
      const seen = new Set<string>();
      for (let i = 0; i < 5; i++) {
        act(() => { capturedCtx?.cycleInputMode(); });
        seen.add(capturedCtx!.inputMode);
      }
      expect(seen.has('auto')).toBe(false);
    });

    it('includes auto in the cycle when autoModeAvailable is true', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      act(() => { capturedCtx?.setAutoModeAvailable(true); });

      const seen = new Set<string>();
      for (let i = 0; i < 6; i++) {
        act(() => { capturedCtx?.cycleInputMode(); });
        seen.add(capturedCtx!.inputMode);
      }
      expect(seen.has('auto')).toBe(true);
    });

    it('syncEffectiveMode sets inputMode to the mode the CLI applied', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      act(() => { capturedCtx?.syncEffectiveMode('auto'); });
      expect(capturedCtx!.inputMode).toBe('auto');

      act(() => { capturedCtx?.syncEffectiveMode('ask_before_edit'); });
      expect(capturedCtx!.inputMode).toBe('ask_before_edit');
    });

    it('notifyAutoFallback/dismissAutoFallback toggle the banner state', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;
      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      expect(capturedCtx!.autoFallbackNotice).toBe(false);
      act(() => { capturedCtx?.notifyAutoFallback(); });
      expect(capturedCtx!.autoFallbackNotice).toBe(true);
      act(() => { capturedCtx?.dismissAutoFallback(); });
      expect(capturedCtx!.autoFallbackNotice).toBe(false);
    });
  });

  describe('workingDirectory - WorkingDirContext integration', () => {
    it('exposes the workingDirectory from useWorkingDir on SessionContext', async () => {
      mockWorkingDirectory = '/projects/my-app';

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await waitFor(() => {
        expect(capturedCtx?.workingDirectory).toBe('/projects/my-app');
      });
    });

    it('is null on SessionContext when workingDirectory is null', async () => {
      mockWorkingDirectory = null;

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await waitFor(() => {
        expect(capturedCtx?.workingDirectory).toBeNull();
      });
    });

    it('makes no API request from loadSessions without a workingDirectory', async () => {
      mockWorkingDirectory = null;

      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        await capturedCtx?.loadSessions();
      });

      expect(mockSessionsIndex).not.toHaveBeenCalled();
    });

    it('setWorkingDirectory delegates to the WorkingDirContext function', async () => {
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        capturedCtx?.setWorkingDirectory('/new/project');
      });

      expect(mockSetWorkingDirectory).toHaveBeenCalledWith('/new/project');
    });
  });

  /**
   * A mode the user picks has to reach the RUNNING CLI, not just the label
   * (#393). `--permission-mode` is a spawn-time flag, so before this the choice
   * did nothing until the next message respawned the CLI — which is why a plan
   * approved with auto-accept kept asking for every edit of that same turn.
   */
  describe('inputMode - sends the mode the user picked to the CLI (#393)', () => {
    function modeMessages() {
      return mockSend.mock.calls.filter(([type]) => type === MessageType.SET_PERMISSION_MODE);
    }

    it('setInputMode sends the mode to the running CLI', async () => {
      mockPathname = '/sessions/session-1';
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        capturedCtx?.setInputMode('auto_edit');
      });

      expect(modeMessages()).toEqual([
        // The chat is named: the window's subscription in the core can still be another chat's.
        [MessageType.SET_PERMISSION_MODE, { inputMode: 'auto_edit', sessionId: 'session-1' }],
      ]);
    });

    it('cycleInputMode sends it the same way', async () => {
      // Whether picked from the menu or cycled to, it is still the user's choice.
      mockPathname = '/sessions/session-1';
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        capturedCtx?.cycleInputMode();
      });

      expect(modeMessages()).toHaveLength(1);
    });

    it('syncEffectiveMode does not send it', async () => {
      // This is a mode the CLI reported on its own. Sending it back would just tell the CLI
      // what it just said and, as right after a plan approval, push back a mode the CLI
      // had just changed — a needless round trip.
      mockPathname = '/sessions/session-1';
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        capturedCtx?.syncEffectiveMode('plan');
      });

      expect(modeMessages()).toEqual([]);
    });

    it('does not send it when there is no session', async () => {
      // There is nothing to send to. This mode rides along as a flag on the next spawn.
      mockPathname = '/';
      let capturedCtx: ReturnType<typeof useSessionContext> | null = null;

      render(
        <SessionProvider>
          <TestConsumer onMount={(ctx) => { capturedCtx = ctx; }} />
        </SessionProvider>
      );

      await act(async () => {
        capturedCtx?.setInputMode('auto_edit');
      });

      expect(modeMessages()).toEqual([]);
    });
  });
  it('uses the target directory for nested conversation mutations and preserves the row on failure', async () => {
    const nested = { ...mockSessionDtos[0], sessionDir: '/test/workspace/nested' };
    mockSessionsIndex.mockResolvedValue({ sessions: [nested], hasMore: false, nextOffset: null });
    let ctx!: ReturnType<typeof useSessionContext>;
    render(<SessionProvider><TestConsumer onMount={value => { ctx = value; }} /></SessionProvider>);
    await act(async () => { await ctx.loadSessions(); });
    mockSessionsRename.mockRejectedValueOnce(new Error('Not writable'));
    await act(async () => { await ctx.renameSession(nested.id, 'new title'); });
    expect(mockSessionsRename).toHaveBeenCalledWith(nested.id, 'new title', nested.sessionDir);
    expect(ctx.sessions[0].title).toBe(nested.title);
    mockSessionsDestroy.mockRejectedValueOnce(new Error('Not writable'));
    await act(async () => { await ctx.deleteSession(nested.id); });
    expect(mockSessionsDestroy).toHaveBeenCalledWith(nested.id, nested.sessionDir);
    expect(ctx.sessions).toHaveLength(1);
    mockSessionsRename.mockResolvedValueOnce(undefined);
    await act(async () => { await ctx.renameSession(nested.id, 'saved title'); });
    expect(ctx.sessions[0].title).toBe('saved title');
  });

});
