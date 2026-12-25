import { act, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, useLocation, useNavigate, type Location, type NavigateFunction } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { Workspace } from '@/workspaces/types';

const handlers = new Map<string, Set<(message: { type: string; payload: unknown }) => void>>();
const subscribe = vi.fn((type: string, handler: (message: { type: string; payload: unknown }) => void) => {
  if (!handlers.has(type)) handlers.set(type, new Set());
  handlers.get(type)!.add(handler);
  return () => handlers.get(type)?.delete(handler);
});
const emit = (type: string, payload: unknown) => handlers.get(type)?.forEach((handler) => handler({ type, payload }));

let connected = true;
vi.mock('../BridgeContext', () => ({ useBridgeContext: () => ({ subscribe, isConnected: connected, send: vi.fn() }) }));

const workspacesApi = {
  list: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  linkProject: vi.fn(),
  getGitState: vi.fn(),
};
// One object for the life of the page, like the real api singleton: a new one per render would re-run the load.
const apiValue = { workspaces: workspacesApi };
vi.mock('../ApiContext', () => ({ useApi: () => apiValue }));

import { WorkspacesProvider, useWorkspaces } from '../WorkspacesContext';

function ws(over: Partial<Workspace> = {}): Workspace {
  return {
    id: 'w1', name: 'AI Bridge and site', mainProject: '/work/ai-bridge', linkedProjects: ['/work/site'],
    readLinkedClaudeMd: true, createdAt: '2026-10-27T10:00:00Z', hidden: false, ...over,
  };
}
const hiddenWs = () => ws({ id: 'w2', name: 'ai-bridge + postkit', linkedProjects: ['/work/postkit'], hidden: true });

let navigateTo: NavigateFunction;
let here: Location;
function Probe() {
  const value = useWorkspaces();
  const location = useLocation();
  navigateTo = useNavigate();
  here = location;
  return (
    <div>
      <span data-testid="status">{value.status}</span>
      <span data-testid="all">{value.workspaces.map((w) => w.id).join(',')}</span>
      <span data-testid="visible">{value.visible.map((w) => w.id).join(',')}</span>
      <span data-testid="window">{value.windowWorkspace?.workspace.id ?? ''}</span>
      <span data-testid="chat">{value.chatWorkspace?.workspace.id ?? ''}</span>
      <span data-testid="chat-projects">{value.chatWorkspace?.projects.map((p) => p.name).join(',') ?? ''}</span>
      <span data-testid="search">{location.search}</span>
      <span data-testid="state">{JSON.stringify(location.state)}</span>
      <span data-testid="dialog">{value.dialog ? value.dialog.mode : ''}</span>
      <button onClick={() => void value.createWorkspace({ name: 'n', mainProject: '/work/a', linkedProjects: ['/work/b'] })}>create</button>
      <button onClick={() => void value.updateWorkspace({ id: 'w1', includesProjectChats: false })}>let-go</button>
      <button onClick={() => void value.deleteWorkspace('w1')}>delete</button>
      <button
        onClick={() => void value.linkProject(
          { sessionId: 'new-1', workingDir: '/work/ai-bridge', project: '/work/postkit' },
          { newChat: true },
        )}
      >
        link-new-chat
      </button>
      <button
        onClick={() => void value.linkProject(
          { sessionId: 'new-1', workingDir: '/work/ai-bridge', project: '/work/postkit', saveAsWorkspace: true },
          { newChat: true },
        )}
      >
        save-new-chat
      </button>
      <button
        onClick={() => void value.linkProject(
          { sessionId: 's2', workingDir: '/work/ai-bridge', project: '/work/postkit', saveAsWorkspace: true },
        )}
      >
        save-existing-chat
      </button>
      <button onClick={() => value.openCreateDialog('/work/ai-bridge')}>open-create</button>
      <button onClick={() => value.openEditDialog('w1')}>open-edit</button>
      <button onClick={() => value.closeDialog()}>close</button>
    </div>
  );
}

function renderStore(url = '/sessions/new?workingDir=%2Fwork%2Fai-bridge', state?: unknown) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: url.split('?')[0]!, search: url.includes('?') ? `?${url.split('?')[1]}` : '', state }]}>
      <WorkspacesProvider><Probe /></WorkspacesProvider>
    </MemoryRouter>,
  );
}
const text = (id: string) => screen.getByTestId(id).textContent;

beforeEach(() => {
  vi.clearAllMocks();
  handlers.clear();
  connected = true;
  workspacesApi.list.mockResolvedValue({ status: 'ok', workspaces: [ws(), hiddenWs()], sessions: { s1: 'w1', s2: 'w2' } });
});

describe('WorkspacesProvider: loading', () => {
  it('asks once connected and keeps every workspace, listing only the visible ones', async () => {
    renderStore();
    expect(text('status')).toBe('loading');
    await waitFor(() => expect(text('status')).toBe('ready'));
    expect(workspacesApi.list).toHaveBeenCalledTimes(1);
    expect(text('all')).toBe('w1,w2');
    expect(text('visible')).toBe('w1');
  });

  it('does not ask before the connection is up, and asks again when it comes back', async () => {
    connected = false;
    const view = renderStore();
    expect(workspacesApi.list).not.toHaveBeenCalled();
    connected = true;
    view.rerender(
      <MemoryRouter initialEntries={['/sessions/new?workingDir=%2Fwork%2Fai-bridge']}>
        <WorkspacesProvider><Probe /></WorkspacesProvider>
      </MemoryRouter>,
    );
    await waitFor(() => expect(workspacesApi.list).toHaveBeenCalledTimes(1));
  });

  it('degrades quietly when the backend does not know the messages: no workspaces, no warning', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    workspacesApi.list.mockResolvedValue({ status: 'unsupported' });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('unavailable'));
    expect(text('all')).toBe('');
    expect(text('visible')).toBe('');
    expect(text('chat')).toBe('');
    expect(warn).not.toHaveBeenCalled();
    // No retry loop: the answer was final.
    expect(workspacesApi.list).toHaveBeenCalledTimes(1);
    warn.mockRestore();
  });

  it('is unavailable (and says why in the console only) when the request fails', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    workspacesApi.list.mockResolvedValue({ status: 'failed', error: 'timed out' });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('unavailable'));
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
  });
});

describe('WorkspacesProvider: WORKSPACES_UPDATED', () => {
  it('replaces the workspaces and the session map with the push', async () => {
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    act(() => emit(MessageType.WORKSPACES_UPDATED, {
      workspaces: [ws({ id: 'w3', name: 'Site and postkit' }), hiddenWs()],
      sessions: { s9: 'w3' },
    }));
    expect(text('all')).toBe('w3,w2');
    expect(text('visible')).toBe('w3');
  });

  it('a push turns an unavailable store into a ready one', async () => {
    workspacesApi.list.mockResolvedValue({ status: 'unsupported' });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('unavailable'));
    act(() => emit(MessageType.WORKSPACES_UPDATED, { workspaces: [ws()], sessions: {} }));
    expect(text('status')).toBe('ready');
    expect(text('visible')).toBe('w1');
  });

  it('a push that arrives before the first answer wins over that older answer', async () => {
    let answer: (value: unknown) => void = () => {};
    workspacesApi.list.mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    renderStore();
    act(() => emit(MessageType.WORKSPACES_UPDATED, { workspaces: [ws({ id: 'fresh' })], sessions: {} }));
    expect(text('all')).toBe('fresh');
    await act(async () => { answer({ status: 'ok', workspaces: [ws({ id: 'stale' })], sessions: {} }); });
    expect(text('all')).toBe('fresh');
  });

  it('tolerates a push with a body of the wrong shape', async () => {
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    act(() => emit(MessageType.WORKSPACES_UPDATED, 'nonsense'));
    expect(text('all')).toBe('');
  });

  it('stops listening when it unmounts', async () => {
    const view = renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    expect(handlers.get(MessageType.WORKSPACES_UPDATED)?.size).toBe(1);
    view.unmount();
    expect(handlers.get(MessageType.WORKSPACES_UPDATED)?.size).toBe(0);
  });
});

describe('WorkspacesProvider: changes', () => {
  it('shows a created workspace at once, before the push arrives', async () => {
    workspacesApi.create.mockResolvedValue({ ok: true, workspace: ws({ id: 'w5' }) });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('create').click(); });
    expect(text('visible')).toBe('w1,w5');
  });

  it('forgets a deleted workspace and its chats', async () => {
    workspacesApi.remove.mockResolvedValue({ ok: true });
    renderStore('/sessions/s1?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(text('chat')).toBe('w1'));
    await act(async () => { screen.getByText('delete').click(); });
    expect(text('all')).toBe('w2');
    expect(text('chat')).toBe('');
  });

  it('keeps the list when a change is refused', async () => {
    workspacesApi.remove.mockResolvedValue({ ok: false, error: 'nope' });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('delete').click(); });
    expect(text('all')).toBe('w1,w2');
  });
});

describe('WorkspacesProvider: which workspace a chat is in', () => {
  it('a chat mapped to a hidden workspace is in it, though it is not listed anywhere', async () => {
    renderStore('/sessions/s2?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(text('chat')).toBe('w2'));
    expect(text('chat-projects')).toBe('ai-bridge,postkit');
    expect(text('window')).toBe('');
    expect(text('visible')).toBe('w1');
  });

  it('a window opened in a workspace is in it, and a new chat there is too', async () => {
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
    await waitFor(() => expect(text('window')).toBe('w1'));
    expect(text('chat')).toBe('w1');
    expect(text('chat-projects')).toBe('ai-bridge,site');
  });

  it('a chat in a plain project window is in no workspace', async () => {
    renderStore('/sessions/other?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(text('status')).toBe('ready'));
    expect(text('chat')).toBe('');
  });

  it('a new chat that links a project is in the workspace the link made, until the page moves on', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: hiddenWs() });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('link-new-chat').click(); });
    expect(text('chat')).toBe('w2');
    expect(workspacesApi.linkProject).toHaveBeenCalledWith(
      { sessionId: 'new-1', workingDir: '/work/ai-bridge', project: '/work/postkit' },
    );
    // The first send moves to the chat's own URL; the map now holds the mapping the link made.
    act(() => navigateTo('/sessions/new-1?workingDir=%2Fwork%2Fai-bridge'));
    expect(text('chat')).toBe('w2');
    // Another new chat starts fresh.
    act(() => navigateTo('/sessions/new?workingDir=%2Fwork%2Fai-bridge'));
    expect(text('chat')).toBe('');
  });

  it('a new chat keeps the workspace its link made while Settings covers it, and after', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: hiddenWs() });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('link-new-chat').click(); });
    act(() => { void navigateTo('/settings/model?workingDir=%2Fwork%2Fai-bridge', { state: { backgroundLocation: here } }); });
    expect(text('chat')).toBe('w2');
    act(() => { void navigateTo(-1); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge');
    expect(text('chat')).toBe('w2');
  });

  it('a window whose workspace is gone goes on as its project', async () => {
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=deleted');
    await waitFor(() => expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge'));
  });

  it('a window naming a hidden workspace is not in a listed workspace either', async () => {
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=w2');
    await waitFor(() => expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge'));
  });

  it('leaves the URL alone while the backend has not answered', async () => {
    workspacesApi.list.mockReturnValue(new Promise(() => {}));
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
  });
});

describe('WorkspacesProvider: saving the chat as a workspace moves the window into it', () => {
  const saved = (over: Partial<Workspace> = {}) => ws({ id: 'w7', name: 'Saved', linkedProjects: ['/work/postkit'], ...over });

  it('a new chat saved from a project window: the URL gains the workspace, and chip and list follow', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: saved() });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge&workspace=w7');
    expect(text('window')).toBe('w7');
    expect(text('chat')).toBe('w7');
  });

  it('an existing chat in a hidden workspace that gets saved: the window goes into that workspace', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: ws({ id: 'w2', name: 'Kept', hidden: false }) });
    renderStore('/sessions/s2?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(text('chat')).toBe('w2'));
    expect(text('window')).toBe('');
    await act(async () => { screen.getByText('save-existing-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge&workspace=w2');
    expect(text('window')).toBe('w2');
    expect(text('visible')).toBe('w1,w2');
  });

  it('keeps the other parameters of the URL, such as the root the list is anchored at', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: saved() });
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge%2Fpackages%2Fapp&rootUp=1');
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge%2Fpackages%2Fapp&rootUp=1&workspace=w7');
  });

  it('a link that only makes a hidden workspace leaves the window where it is', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: hiddenWs() });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('link-new-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge');
    expect(text('window')).toBe('');
  });

  it('a window that already is in the workspace stays put', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: saved({ id: 'w1', linkedProjects: ['/work/site', '/work/postkit'] }) });
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
    await waitFor(() => expect(text('window')).toBe('w1'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
  });

  // The move gives the window a new place in the history. The chat's reserved session id (the one the
  // project was linked to) has to be named in it, or the first send would mint another id.
  it('a new chat saved from a project window names its reserved session id in the place it moves to', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: saved() });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(JSON.parse(text('state')!)).toEqual({ keepPendingSession: 'new-1' });
  });

  it('keeps what the place already carried, a fork handoff say, beside the reserved id', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: saved() });
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge', { promptText: 'reword me' });
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(JSON.parse(text('state')!)).toEqual({ promptText: 'reword me', keepPendingSession: 'new-1' });
  });

  it('an existing chat has no reservation to keep: its place carries nothing added', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: true, workspace: ws({ id: 'w2', name: 'Kept', hidden: false }) });
    renderStore('/sessions/s2?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(text('chat')).toBe('w2'));
    await act(async () => { screen.getByText('save-existing-chat').click(); });
    expect(text('search')).toContain('workspace=w2');
    expect(screen.getByTestId('state').textContent).not.toContain('keepPendingSession');
  });

  it('a refused link moves nothing', async () => {
    workspacesApi.linkProject.mockResolvedValue({ ok: false, error: 'no' });
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    await act(async () => { screen.getByText('save-new-chat').click(); });
    expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge');
  });
});

describe('WorkspacesProvider: a workspace deleted in another window', () => {
  it('sends a window that works in it back to its project', async () => {
    renderStore('/sessions/s1?workingDir=%2Fwork%2Fai-bridge&workspace=w1');
    await waitFor(() => expect(text('window')).toBe('w1'));
    act(() => emit(MessageType.WORKSPACES_UPDATED, { workspaces: [hiddenWs()], sessions: {} }));
    await waitFor(() => expect(text('search')).toBe('?workingDir=%2Fwork%2Fai-bridge'));
    expect(text('window')).toBe('');
  });
});

describe('WorkspacesProvider: the dialog', () => {
  it('opens for creating and for editing, and closes', async () => {
    renderStore();
    await waitFor(() => expect(text('status')).toBe('ready'));
    act(() => screen.getByText('open-create').click());
    expect(text('dialog')).toBe('create');
    act(() => screen.getByText('close').click());
    expect(text('dialog')).toBe('');
    act(() => screen.getByText('open-edit').click());
    expect(text('dialog')).toBe('edit');
  });
});

describe('a folder that became a workspace', () => {
  const held = () => ws({ includesProjectChats: true });
  const answer = (workspaces: Workspace[], sessions: Record<string, string> = {}) => {
    workspacesApi.list.mockResolvedValue({ status: 'ok', workspaces, sessions });
  };

  it('takes in a window standing in the folder, on the page it is on', async () => {
    answer([held()]);
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge', { keep: 1 });
    await waitFor(() => expect(screen.getByTestId('window')).toHaveTextContent('w1'));
    expect(screen.getByTestId('search')).toHaveTextContent('workspace=w1');
    expect(screen.getByTestId('state')).toHaveTextContent('{"keep":1}');
  });

  it('takes in the open chat of the folder, which no workspace holds yet', async () => {
    answer([held()]);
    renderStore('/sessions/s9?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(screen.getByTestId('window')).toHaveTextContent('w1'));
  });

  it('leaves a chat that another listed workspace holds where it is', async () => {
    answer([held(), ws({ id: 'w3', name: 'Other' })], { s9: 'w3' });
    renderStore('/sessions/s9?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(screen.getByTestId('status')).toHaveTextContent('ready'));
    expect(screen.getByTestId('search')).not.toHaveTextContent('workspace=');
  });

  it('takes nobody in for a workspace that was not made from the folder', async () => {
    answer([ws()]);
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(screen.getByTestId('status')).toHaveTextContent('ready'));
    expect(screen.getByTestId('search')).not.toHaveTextContent('workspace=');
  });

  it('lets a window open the folder on its own once the workspace let it go', async () => {
    answer([held()]);
    workspacesApi.update.mockResolvedValue({ ok: true, workspace: ws() });
    renderStore('/sessions/new?workingDir=%2Fwork%2Fai-bridge');
    await waitFor(() => expect(screen.getByTestId('search')).toHaveTextContent('workspace=w1'));

    await act(async () => { screen.getByText('let-go').click(); });
    expect(workspacesApi.update).toHaveBeenCalledWith({ id: 'w1', includesProjectChats: false });
    act(() => navigateTo('/sessions/new?workingDir=%2Fwork%2Fai-bridge'));
    expect(screen.getByTestId('search')).toHaveTextContent('?workingDir=%2Fwork%2Fai-bridge');
    expect(screen.getByTestId('search')).not.toHaveTextContent('workspace=');
    expect(screen.getByTestId('visible')).toHaveTextContent('w1');
  });
});
