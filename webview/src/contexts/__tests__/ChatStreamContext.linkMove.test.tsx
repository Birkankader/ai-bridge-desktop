import { act, render, waitFor } from '@testing-library/react';
import { MemoryRouter, useLocation, useNavigate, type Location, type NavigateFunction } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ChatStreamProvider, useChatStreamContext } from '@/contexts/ChatStreamContext';
import { WorkspacesProvider, useWorkspaces } from '@/contexts/WorkspacesContext';
import { MessageType } from '@/shared';
import { InputModeValues } from '@/types/chatInput';
import type { Workspace } from '@/workspaces/types';

// The chat stream and the workspaces over one real router: "link and save" on a new chat moves the
// window into the workspace, and the chat that was linked must be the chat that sends (R5 NEW-3).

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
  workspaces: { list: vi.fn(), create: vi.fn(), update: vi.fn(), remove: vi.fn(), linkProject: vi.fn(), getGitState: vi.fn() },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, sendRaw: mocks.sendRaw, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mocks.session }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null, refresh: vi.fn() }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ settings: {} }) }));
// One object for the life of the page, like the real api singleton.
const api = { workspaces: mocks.workspaces };
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));

const saved: Workspace = {
  id: 'w7', name: 'Saved', mainProject: '/project', linkedProjects: ['/other'], readLinkedClaudeMd: true,
  createdAt: '2026-10-27T10:00:00Z', hidden: false,
};

let chat: ReturnType<typeof useChatStreamContext>;
let workspaces: ReturnType<typeof useWorkspaces>;
let search = '';
let here: Location;
let go: NavigateFunction;
const draft = { current: '' };
function Probe() {
  chat = useChatStreamContext();
  workspaces = useWorkspaces();
  here = useLocation();
  search = here.search;
  go = useNavigate();
  return null;
}

const payloadsOf = (type: MessageType) => mocks.send.mock.calls.filter(([sent]) => sent === type).map(([, payload]) => payload);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.session.currentSessionId = null;
  mocks.session.addNewSession.mockImplementation((id: string) => { mocks.session.currentSessionId = id; });
  mocks.send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.SEND_MESSAGE) return { queued: false, taskId: `task-${String(payload?.sessionId)}` };
    return {};
  });
  mocks.workspaces.list.mockResolvedValue({ status: 'ok', workspaces: [], sessions: {} });
  mocks.workspaces.linkProject.mockResolvedValue({ ok: true, workspace: saved });
});

async function renderNewChat() {
  render(
    <MemoryRouter initialEntries={['/sessions/new?workingDir=%2Fproject']}>
      <WorkspacesProvider>
        <ChatStreamProvider setInput={vi.fn()} inputRef={draft}><Probe /></ChatStreamProvider>
      </WorkspacesProvider>
    </MemoryRouter>,
  );
  await waitFor(() => expect(workspaces.status).toBe('ready'));
}

describe('a new chat that links a project and saves it as a workspace', () => {
  it('sends under the id the project was linked to, and the prewarmed CLI is that id\'s', async () => {
    await renderNewChat();
    act(() => chat.prewarm());
    const reserved = chat.reserveSessionId()!;

    await act(async () => {
      await workspaces.linkProject(
        { sessionId: reserved, workingDir: '/project', project: '/other', saveAsWorkspace: true, name: 'Saved' },
        { newChat: true },
      );
    });
    // The window moved into the workspace: a new place in the history.
    expect(search).toBe('?workingDir=%2Fproject&workspace=w7');

    await act(async () => { await chat.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });

    const linked = mocks.workspaces.linkProject.mock.calls[0]![0] as { sessionId: string };
    const [sent] = payloadsOf(MessageType.SEND_MESSAGE);
    expect(sent!.sessionId).toBe(linked.sessionId);
    expect(payloadsOf(MessageType.PREWARM_SESSION).map((warmed) => (warmed as { sessionId: string }).sessionId)).toEqual([linked.sessionId]);
    expect(payloadsOf(MessageType.SEND_MESSAGE)).toHaveLength(1);
  });

  it('keeps the id when the first thing the chat did was the link (nothing was prewarmed)', async () => {
    await renderNewChat();
    const reserved = chat.reserveSessionId()!;
    await act(async () => {
      await workspaces.linkProject(
        { sessionId: reserved, workingDir: '/project', project: '/other', saveAsWorkspace: true },
        { newChat: true },
      );
    });
    expect(search).toContain('workspace=w7');
    await act(async () => { await chat.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(payloadsOf(MessageType.SEND_MESSAGE)[0]).toMatchObject({ sessionId: reserved });
  });

  it('is still that chat after a look at Settings, and while it is open', async () => {
    await renderNewChat();
    const reserved = chat.reserveSessionId()!;
    await act(async () => {
      await workspaces.linkProject({ sessionId: reserved, workingDir: '/project', project: '/other' }, { newChat: true });
    });
    act(() => { void go('/settings/model?workingDir=%2Fproject', { state: { backgroundLocation: here } }); });
    expect(chat.reserveSessionId()).toBe(reserved);
    act(() => { void go(-1); });
    await act(async () => { await chat.sendMessage('first', InputModeValues.ASK_BEFORE_EDIT); });
    expect(payloadsOf(MessageType.SEND_MESSAGE)[0]).toMatchObject({ sessionId: reserved });
  });
});
