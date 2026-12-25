import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { SessionMetaDto } from '@/dto';
import { MessageType } from '@/shared';
import type { ProjectsList } from '@/hooks/useProjectsList';
import type { Workspace } from '@/workspaces/types';
import { toChatWorkspace } from '@/workspaces/workspaceModel';
import { AppShellContext, SessionActivityContext, type AppShellValue } from '../AppShellContext';

const AI = '/home/me/ai-bridge';
const SITE = '/home/me/site';
const POSTKIT = '/home/me/postkit';

function chat(id: string, title: string, sessionDir?: string): SessionMetaDto {
  return Object.assign(new SessionMetaDto(), {
    id, title, updatedAt: new Date(), createdAt: new Date(), messageCount: 2, isSidechain: false, ...(sessionDir ? { sessionDir } : {}),
  });
}

const hoisted = vi.hoisted(() => ({
  store: null as null | Record<string, unknown>,
  dir: { workingDirectory: null, rootDir: null } as { workingDirectory: string | null; rootDir: string | null },
  send: vi.fn(),
  handlers: new Map<string, Set<(message: { payload: unknown }) => void>>(),
  index: vi.fn(),
  rename: vi.fn(),
  destroy: vi.fn(),
  openSession: vi.fn().mockResolvedValue(undefined),
  confirm: vi.fn().mockResolvedValue(true),
  sessions: [] as unknown[],
  settings: {} as Record<string, unknown>,
  mode: {} as { chatWithoutFolder?: boolean; chatDir?: string | null },
  updateSetting: vi.fn(),
  resetToNewSession: vi.fn(),
  toastError: vi.fn(),
  toast: vi.fn(),
  hasMore: false,
  sessionsOfLastPlace: false,
  loadMore: vi.fn(),
  loadAll: vi.fn(),
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContextOrNull: () => ({ currentSessionId: 's1' }),
  useSessionContext: () => ({
    sessions: hoisted.sessions,
    currentSessionId: 's1', isLoading: false, sessionsServiceError: null,
    switchSession: vi.fn(), resetToNewSession: hoisted.resetToNewSession, renameSession: vi.fn(), deleteSession: vi.fn(),
    loadMoreSessions: hoisted.loadMore, loadAllSessions: hoisted.loadAll, hasMoreSessions: hoisted.hasMore, sessionsOfLastPlace: hoisted.sessionsOfLastPlace,
  }),
}));
vi.mock('@/contexts/BridgeContext', () => {
  const bridge = {
    send: hoisted.send,
    isConnected: true,
    subscribe: (type: string, handler: (message: { payload: unknown }) => void) => {
      if (!hoisted.handlers.has(type)) hoisted.handlers.set(type, new Set());
      hoisted.handlers.get(type)!.add(handler);
      return () => { hoisted.handlers.get(type)?.delete(handler); };
    },
  };
  return { useBridgeContext: () => bridge, useBridgeContextOrNull: () => bridge };
});
vi.mock('@/contexts/ApiContext', () => {
  const api = { sessions: { index: hoisted.index, rename: hoisted.rename, destroy: hoisted.destroy } };
  return { useApi: () => api };
});
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false }) }));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: hoisted.settings, updateSettingWithScope: hoisted.updateSetting, ...hoisted.mode }),
  useSettingsOrNull: () => ({ settings: hoisted.settings }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => hoisted.dir, useWorkingDir: () => hoisted.dir }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => hoisted.store }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openSession: hoisted.openSession }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({
  useConfirmDialog: () => ({ confirmDialog: null, confirm: hoisted.confirm }),
}));
vi.mock('react-hot-toast', () => ({ default: Object.assign(hoisted.toast, { error: hoisted.toastError, dismiss: vi.fn() }) }));

import { resolvePanelId } from '@/api/bridge/resolvePanelId';
import { getPendingMessageTarget } from '@/pages/ChatPage/performance/messageNavigation';
import { SessionRail } from '../SessionRail';

const ws = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const setProjects = vi.fn();
const setProjectMeta = vi.fn();
const baseProjects: ProjectsList = {
  projects: [
    { name: 'ai-bridge', path: AI, sessionCount: 4, lastModified: '2026-10-27T10:00:00Z', createdAt: '' },
    { name: 'site', path: SITE, sessionCount: 2, lastModified: '2026-10-26T10:00:00Z', createdAt: '' },
    { name: 'postkit', path: POSTKIT, sessionCount: 1, lastModified: '2026-10-20T10:00:00Z', createdAt: '' },
  ],
  setProjects, homeDir: null, userName: null, favoritePaths: [], setFavoritePaths: vi.fn(), projectMeta: [], setProjectMeta,
  isLoading: false, loadFailed: false,
};
const shellWith = (projects: Partial<ProjectsList> = {}): AppShellValue => ({
  railVisible: true, narrow: false, toggleRail: vi.fn(), showRail: vi.fn(), hideRail: vi.fn(), railId: 'rail',
  projects: { ...baseProjects, ...projects },
});

const createWorkspace = vi.fn();
const updateWorkspace = vi.fn();
const deleteWorkspace = vi.fn();
const openCreateDialog = vi.fn();
const openEditDialog = vi.fn();

function provide(workspaces: Workspace[], windowWorkspace: Workspace | null = null, status = 'ready', sessions: Record<string, string> = {}) {
  hoisted.store = {
    status, workspaces, sessions,
    visible: workspaces.filter((workspace) => !workspace.hidden),
    windowWorkspace: windowWorkspace ? toChatWorkspace(windowWorkspace) : null,
    createWorkspace, updateWorkspace, deleteWorkspace, openCreateDialog, openEditDialog,
  };
}

function Place() {
  const location = useLocation();
  return <span data-testid="place">{`${location.pathname}${decodeURIComponent(location.search)}`}</span>;
}

function renderRail(shell: AppShellValue = shellWith(), at = '/') {
  render(
    <MemoryRouter initialEntries={[at]}>
      <AppShellContext.Provider value={shell}>
        <SessionActivityContext.Provider value={{ waiting: false, setWaiting: vi.fn() }}>
          <SessionRail />
        </SessionActivityContext.Provider>
      </AppShellContext.Provider>
      <Place />
    </MemoryRouter>,
  );
  return shell;
}

const heading = (name: string) => {
  const found = Array.from(document.querySelectorAll<HTMLElement>('[data-rail-environment]'))
    .find((element) => element.querySelector('.truncate')?.textContent === name);
  if (!found) throw new Error(`No environment named ${name}`);
  return found;
};
const sessionRow = (id: string) => document.querySelector(`[data-rail-session="${id}"]`) as HTMLElement;
const headings = () => Array.from(document.querySelectorAll('[data-rail-environment]')).map((element) => element.textContent);
const openMenu = (name: string) => {
  fireEvent.click(screen.getByRole('button', { name: `More actions: ${name}` }));
  return screen.getByRole('menu', { name });
};
const answerSend = (answers: Partial<Record<MessageType, unknown>>) => {
  hoisted.send.mockImplementation((type: MessageType) => Promise.resolve(answers[type] ?? {}));
};

beforeEach(() => {
  vi.clearAllMocks();
  hoisted.handlers.clear();
  localStorage.removeItem('aibridge:shell:rail-expanded');
  localStorage.removeItem('aibridge:shell:rail-view');
  hoisted.store = null;
  hoisted.dir = { workingDirectory: AI, rootDir: AI };
  hoisted.sessions = [chat('s1', 'Update the site card')];
  hoisted.settings = {};
  hoisted.mode = {};
  hoisted.hasMore = false;
  hoisted.sessionsOfLastPlace = false;
  hoisted.index.mockResolvedValue({ sessions: [], hasMore: false, nextOffset: 0 });
  answerSend({});
  hoisted.confirm.mockResolvedValue(true);
});
afterEach(cleanup);

describe('the open chat', () => {
  it('keeps its row when its environment is closed, and only its row', () => {
    hoisted.sessions = [chat('s1', 'Update the site card'), chat('s2', 'Another chat')];
    provide([]);
    renderRail();

    fireEvent.click(heading('ai-bridge'));

    expect(heading('ai-bridge')).toHaveAttribute('aria-expanded', 'false');
    expect(sessionRow('s1')).toHaveAttribute('aria-current', 'page');
    expect(screen.queryByText('Another chat')).not.toBeInTheDocument();
    expect(screen.queryByText('Show more')).not.toBeInTheDocument();
  });

  it('asks for further pages until it is on the list', () => {
    hoisted.sessions = [chat('s2', 'Another chat')];
    hoisted.hasMore = true;
    provide([]);
    renderRail();
    expect(hoisted.loadMore).toHaveBeenCalledTimes(1);
  });

  it('does not ask for pages when it is already listed', () => {
    hoisted.hasMore = true;
    provide([]);
    renderRail();
    expect(hoisted.loadMore).not.toHaveBeenCalled();
  });
});

describe('the agent of a chat', () => {
  const harnessChat = (id: string, title: string, harness?: string) => Object.assign(chat(id, title), harness ? { harness } : {});

  it('is named on the row only when a new chat would start on another one', () => {
    hoisted.settings = { harness: 'native' };
    hoisted.sessions = [harnessChat('s1', 'Old chat'), harnessChat('s2', 'Built-in chat', 'native'), harnessChat('s3', 'OpenCode chat', 'opencode')];
    provide([]);
    renderRail();

    // A chat with no recorded runtime is a Claude Code chat.
    expect(within(sessionRow('s1')).getByText('Claude Code')).toBeInTheDocument();
    expect(within(sessionRow('s3')).getByText('OpenCode')).toBeInTheDocument();
    expect(within(sessionRow('s2')).queryByText('AI Bridge')).not.toBeInTheDocument();
  });
});

describe('the list of environments', () => {
  it('lists every folder and workspace one under another, never a hidden one', () => {
    provide([ws({ mainProject: SITE, linkedProjects: [POSTKIT] }), ws({ id: 'w2', name: 'Hidden link', hidden: true })]);
    renderRail();
    expect(headings()).toEqual(expect.arrayContaining(['ai-bridge', 'AI Bridge and site', 'site', 'postkit']));
    expect(screen.queryByText('Hidden link')).not.toBeInTheDocument();
  });

  it('opens the one this window is in and leaves the others closed', () => {
    provide([]);
    renderRail();
    expect(heading('ai-bridge')).toHaveAttribute('aria-expanded', 'true');
    expect(heading('ai-bridge')).toHaveAttribute('aria-current', 'true');
    expect(heading('site')).toHaveAttribute('aria-expanded', 'false');
    expect(screen.getByText('Update the site card')).toBeInTheDocument();
    expect(hoisted.index).not.toHaveBeenCalled();
  });

  it('is in the workspace when the window is, and shows its folders while it is open', () => {
    const current = ws();
    provide([current], current);
    renderRail();
    expect(heading('AI Bridge and site')).toHaveAttribute('aria-current', 'true');
    expect(screen.getByText('ai-bridge · site')).toBeInTheDocument();
    expect(screen.getByText('Update the site card')).toBeInTheDocument();
  });

  it('is the list of folders alone where the backend knows no workspaces, or there is no provider', () => {
    provide([], null, 'unavailable');
    renderRail();
    expect(headings()).toEqual(['ai-bridge', 'site', 'postkit']);
    expect(within(openMenu('site')).queryByRole('menuitem', { name: 'Add a folder…' })).not.toBeInTheDocument();
    cleanup();

    hoisted.store = null;
    renderRail();
    expect(headings()).toEqual(['ai-bridge', 'site', 'postkit']);
  });

  it('shows twelve and the current one, and the rest on request', () => {
    const many = Array.from({ length: 15 }, (_, index) => ({
      name: `p${index}`, path: `/home/me/p${index}`, sessionCount: 1,
      lastModified: new Date(2026, 9, 28 - index).toISOString(), createdAt: '',
    }));
    hoisted.dir = { workingDirectory: '/home/me/p14', rootDir: '/home/me/p14' };
    renderRail(shellWith({ projects: many }));
    expect(headings()).toHaveLength(13);
    expect(headings()).toContain('p14');
    fireEvent.click(screen.getByRole('button', { name: 'Show all (15)' }));
    expect(headings()).toHaveLength(15);
  });

  it('counts only what the button would show: one listed place in Chat needs none', () => {
    provide([]);
    hoisted.dir = { workingDirectory: '/home/me/chats', rootDir: '/home/me/chats' };
    hoisted.mode = { chatWithoutFolder: true, chatDir: '/home/me/chats' };
    renderRail();
    expect(headings()).toEqual(['chats']);
    expect(screen.queryByRole('button', { name: /^Show all/ })).not.toBeInTheDocument();
  });

  it('says how to start when the only place the core knows is the one of the chats without a project', () => {
    provide([]);
    hoisted.dir = { workingDirectory: null, rootDir: null };
    hoisted.mode = { chatWithoutFolder: false, chatDir: '/home/me/chats' };
    renderRail(shellWith({ projects: [{ name: 'chats', path: '/home/me/chats', sessionCount: 1, lastModified: '', createdAt: '' }] }));
    expect(screen.getByText('Open a folder to start working in it.')).toBeInTheDocument();
    expect(headings()).toEqual([]);
  });

  it('remembers what the user left open, and closes with the arrow key', async () => {
    provide([]);
    renderRail();
    fireEvent.click(heading('site'));
    await act(async () => {});
    expect(JSON.parse(localStorage.getItem('aibridge:shell:rail-expanded')!)).toContain(`p:${SITE}`);
    fireEvent.keyDown(heading('site'), { key: 'ArrowLeft' });
    expect(heading('site')).toHaveAttribute('aria-expanded', 'false');
    fireEvent.keyDown(heading('site'), { key: 'ArrowRight' });
    expect(heading('site')).toHaveAttribute('aria-expanded', 'true');
    await act(async () => {});
  });
});

describe('chats of another environment', () => {
  it('asks the backend when it is opened, and a click moves the window there', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Landing page', SITE)], hasMore: false, nextOffset: 1 });
    renderRail();
    fireEvent.click(heading('site'));
    const row = await screen.findByRole('button', { name: /^Landing page/ });
    expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { limit: 20 }, null);

    fireEvent.click(row);
    expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/x1?workingDir=${SITE}`);
  });

  it('asks for a workspace\'s chats by its id, and opens them in it', async () => {
    const other = ws({ id: 'w5', name: 'Site and postkit', mainProject: SITE, linkedProjects: [POSTKIT] });
    provide([other]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x2', 'Shared header', SITE)], hasMore: false, nextOffset: 1 });
    renderRail();
    fireEvent.click(heading('Site and postkit'));
    fireEvent.click(await screen.findByRole('button', { name: /^Shared header/ }));
    expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { limit: 20 }, 'w5');
    expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/x2?workingDir=${SITE}&workspace=w5`);
  });

  it('does not say it has none when its chats could not be loaded', async () => {
    provide([]);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    hoisted.index.mockRejectedValue(new Error('no answer'));
    renderRail();
    fireEvent.click(heading('site'));
    expect(await screen.findByText('The chats could not be loaded.')).toBeInTheDocument();
    expect(screen.queryByText('No chats yet')).not.toBeInTheDocument();
    logged.mockRestore();
  });

  it('says when it has none, and opens a chat of its own in a window of its own', async () => {
    provide([]);
    renderRail();
    fireEvent.click(heading('site'));
    expect(await screen.findByText('No chats yet')).toBeInTheDocument();
    cleanup();
    localStorage.removeItem('aibridge:shell:rail-expanded');

    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Landing page', SITE)], hasMore: false, nextOffset: 1 });
    renderRail();
    fireEvent.click(heading('site'));
    fireEvent.click(await screen.findByRole('button', { name: /^Landing page/ }), { ctrlKey: true });
    expect(hoisted.openSession).toHaveBeenCalledWith('x1', SITE);
  });

  it('starts a new chat there from its plus button, without touching this window\'s chat', () => {
    provide([]);
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'New chat in site' }));
    expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/new?workingDir=${SITE}`);
    expect(hoisted.resetToNewSession).not.toHaveBeenCalled();
  });

  it('resets this window when the plus belongs to the environment it is in', () => {
    provide([]);
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'New chat in ai-bridge' }));
    expect(hoisted.resetToNewSession).toHaveBeenCalledTimes(1);
  });
});

describe('what the chats are doing, wherever they are', () => {
  const emitTasks = (tasks: unknown[]) => act(() => {
    hoisted.handlers.get(MessageType.TASK_QUEUE_CHANGED)?.forEach((handler) => handler({ payload: { limit: 4, tasks } }));
  });
  const task = (sessionId: string, workingDir: string, over: Record<string, unknown> = {}) => ({
    id: `t-${sessionId}`, sessionId, workingDir, state: 'running', createdAt: 1, ...over,
  });

  it('marks a closed environment while one of its chats runs, and clears it after', () => {
    provide([]);
    renderRail();
    emitTasks([task('x1', SITE)]);
    expect(within(heading('site')).getByRole('img', { name: 'Running' })).toBeInTheDocument();
    expect(within(heading('postkit')).queryByRole('img')).not.toBeInTheDocument();

    emitTasks([task('x1', SITE, { state: 'completed' })]);
    expect(within(heading('site')).queryByRole('img')).not.toBeInTheDocument();
  });

  it('says it is waiting when the built-in agent asks for an approval', () => {
    provide([]);
    renderRail();
    emitTasks([task('x1', SITE, { native: { pendingPermissionCount: 1 } })]);
    expect(within(heading('site')).getByRole('img', { name: 'Waiting for you' })).toBeInTheDocument();
  });

  it('finds the environment by the chat\'s workspace before its folder', () => {
    const other = ws({ id: 'w5', name: 'Pair' });
    provide([other], null, 'ready', { x1: 'w5' });
    renderRail();
    emitTasks([task('x1', AI)]);
    expect(within(heading('Pair')).getByRole('img', { name: 'Running' })).toBeInTheDocument();
  });

  it('shows the word on the row of a chat running in an open environment', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Landing page', SITE)], hasMore: false, nextOffset: 1 });
    renderRail();
    fireEvent.click(heading('site'));
    await screen.findByRole('button', { name: /^Landing page/ });
    emitTasks([task('x1', SITE)]);
    expect(within(screen.getByRole('button', { name: /^Landing page/ })).getByText('Running')).toBeInTheDocument();
  });
});

describe('the display name', () => {
  const rename = (name: string, to: string) => {
    fireEvent.click(within(openMenu(name)).getByRole('menuitem', { name: 'Rename' }));
    const input = screen.getByRole('textbox', { name: `Rename ${name}` });
    fireEvent.change(input, { target: { value: to } });
    fireEvent.keyDown(input, { key: 'Enter' });
  };

  it('of a folder is its alias, and the folder itself keeps its name', async () => {
    provide([]);
    answerSend({ [MessageType.SET_PROJECT_META]: { status: 'ok', projectMeta: [{ path: SITE, name: 'Web' }] } });
    renderRail(shellWith({ projectMeta: [{ path: SITE, name: 'site', description: 'kept' }] }));
    rename('site', 'Web');
    await waitFor(() => expect(setProjectMeta).toHaveBeenCalledWith([{ path: SITE, name: 'Web' }]));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.SET_PROJECT_META, { path: SITE, name: 'Web', description: 'kept' });
  });

  it('of a workspace is its name', async () => {
    provide([ws()]);
    updateWorkspace.mockResolvedValue({ ok: true, workspace: ws({ name: 'Pair' }) });
    renderRail();
    rename('AI Bridge and site', 'Pair');
    await waitFor(() => expect(updateWorkspace).toHaveBeenCalledWith({ id: 'w1', name: 'Pair' }));
  });

  it('stays as it was on Escape', () => {
    provide([]);
    renderRail();
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Rename' }));
    const input = screen.getByRole('textbox', { name: 'Rename site' });
    fireEvent.change(input, { target: { value: 'Nope' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(hoisted.send).not.toHaveBeenCalledWith(MessageType.SET_PROJECT_META, expect.anything());
    expect(heading('site')).toBeInTheDocument();
  });
});

describe('adding a folder', () => {
  const addFolder = (name: string) => fireEvent.click(within(openMenu(name)).getByRole('menuitem', { name: 'Add a folder…' }));

  it('makes a folder on its own a workspace under the same name, holding its chats', async () => {
    provide([]);
    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: POSTKIT } });
    createWorkspace.mockResolvedValue({ ok: true, workspace: ws({ id: 'w9', name: 'site', mainProject: SITE, linkedProjects: [POSTKIT], includesProjectChats: true }) });
    renderRail();
    addFolder('site');
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith({
      name: 'site', mainProject: SITE, linkedProjects: [POSTKIT], readLinkedClaudeMd: true, includesProjectChats: true,
    }));
  });

  it('gives a workspace one more', async () => {
    provide([ws()]);
    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: POSTKIT } });
    updateWorkspace.mockResolvedValue({ ok: true, workspace: ws() });
    renderRail();
    addFolder('AI Bridge and site');
    await waitFor(() => expect(updateWorkspace).toHaveBeenCalledWith({ id: 'w1', linkedProjects: [SITE, POSTKIT] }));
  });

  it('refuses a folder that is already there, and changes nothing when the dialog is cancelled', async () => {
    provide([ws()]);
    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: SITE } });
    renderRail();
    addFolder('AI Bridge and site');
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('This folder is already in AI Bridge and site.'));
    expect(updateWorkspace).not.toHaveBeenCalled();

    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: null } });
    addFolder('site');
    await act(async () => {});
    expect(createWorkspace).not.toHaveBeenCalled();
  });

  it('says why when the backend refuses', async () => {
    provide([]);
    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: POSTKIT } });
    createWorkspace.mockResolvedValue({ ok: false, error: 'This folder already belongs to an environment.' });
    renderRail();
    addFolder('site');
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('Could not add the folder: This folder already belongs to an environment.'));
  });

  it('manages a workspace\'s folders in the dialog', () => {
    provide([ws()]);
    renderRail();
    fireEvent.click(within(openMenu('AI Bridge and site')).getByRole('menuitem', { name: 'Manage folders…' }));
    expect(openEditDialog).toHaveBeenCalledWith('w1');
  });
});

describe('the plus at the head of the list', () => {
  const openAddMenu = () => {
    fireEvent.click(screen.getByRole('button', { name: 'Add an environment' }));
    return screen.getByRole('menu', { name: 'Add an environment' });
  };

  it('opens a folder: it joins the list and a new chat starts there', async () => {
    provide([]);
    const projects = [...baseProjects.projects, { name: 'fresh', path: '/home/me/fresh', sessionCount: 0, lastModified: '', createdAt: '' }];
    answerSend({
      [MessageType.OPEN_FOLDER_DIALOG]: { path: '/home/me/fresh/' },
      [MessageType.ADD_PROJECT]: { status: 'ok', projects },
    });
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'Open a folder…' }));
    await waitFor(() => expect(screen.getByTestId('place')).toHaveTextContent('/sessions/new?workingDir=/home/me/fresh'));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.ADD_PROJECT, { path: '/home/me/fresh' });
    expect(setProjects).toHaveBeenCalledWith(projects);
  });

  it('says why when the folder cannot be added, and stays where it is', async () => {
    provide([]);
    answerSend({
      [MessageType.OPEN_FOLDER_DIALOG]: { path: '/gone' },
      [MessageType.ADD_PROJECT]: { status: 'error', error: 'This folder does not exist.' },
    });
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'Open a folder…' }));
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('Could not add the folder: This folder does not exist.'));
    expect(screen.getByTestId('place')).toHaveTextContent('/');
    expect(screen.getByTestId('place')).not.toHaveTextContent('/gone');
  });

  it('opens a folder that became a workspace on its own: the workspace lets it go first', async () => {
    const held = ws({ id: 'w9', name: 'site', mainProject: SITE, linkedProjects: [POSTKIT], includesProjectChats: true });
    provide([held]);
    updateWorkspace.mockResolvedValue({ ok: true, workspace: { ...held, includesProjectChats: undefined } });
    answerSend({
      [MessageType.OPEN_FOLDER_DIALOG]: { path: SITE },
      [MessageType.ADD_PROJECT]: { status: 'ok', projects: baseProjects.projects },
    });
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'Open a folder…' }));
    await waitFor(() => expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/new?workingDir=${SITE}`));
    expect(screen.getByTestId('place')).not.toHaveTextContent('workspace=');
    expect(updateWorkspace).toHaveBeenCalledWith({ id: 'w9', includesProjectChats: false });
    const added = hoisted.send.mock.calls.findIndex(([type]) => type === MessageType.ADD_PROJECT);
    expect(updateWorkspace.mock.invocationCallOrder[0]).toBeLessThan(hoisted.send.mock.invocationCallOrder[added]!);
  });

  it('leaves a workspace that only starts in the folder alone', async () => {
    provide([ws()]);
    answerSend({
      [MessageType.OPEN_FOLDER_DIALOG]: { path: AI },
      [MessageType.ADD_PROJECT]: { status: 'ok', projects: baseProjects.projects },
    });
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'Open a folder…' }));
    await waitFor(() => expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/new?workingDir=${AI}`));
    expect(updateWorkspace).not.toHaveBeenCalled();
  });

  it('stays where it is when the workspace cannot let the folder go', async () => {
    provide([ws({ id: 'w9', name: 'site', mainProject: SITE, linkedProjects: [POSTKIT], includesProjectChats: true })]);
    updateWorkspace.mockResolvedValue({ ok: false, error: 'This workspace no longer exists.' });
    answerSend({ [MessageType.OPEN_FOLDER_DIALOG]: { path: SITE } });
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'Open a folder…' }));
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('Could not add the folder: This workspace no longer exists.'));
    expect(hoisted.send).not.toHaveBeenCalledWith(MessageType.ADD_PROJECT, expect.anything());
    expect(screen.getByTestId('place')).not.toHaveTextContent(SITE);
  });

  it('makes an environment of several folders in the dialog', () => {
    provide([]);
    renderRail();
    fireEvent.click(within(openAddMenu()).getByRole('menuitem', { name: 'New environment with several folders…' }));
    expect(openCreateDialog).toHaveBeenCalledWith(null);
  });
});

describe('removing from the list', () => {
  const remove = (name: string) => fireEvent.click(within(openMenu(name)).getByRole('menuitem', { name: 'Remove from list' }));

  it('hides a folder after asking, and deletes nothing', async () => {
    provide([]);
    const left = baseProjects.projects.filter((project) => project.path !== SITE);
    answerSend({ [MessageType.HIDE_PROJECT]: { status: 'ok', projects: left } });
    renderRail();
    remove('site');
    await waitFor(() => expect(setProjects).toHaveBeenCalledWith(left));
    expect(hoisted.confirm).toHaveBeenCalledWith(expect.objectContaining({
      message: 'The folder and its chats are not deleted. It comes back when you open the folder again.',
    }));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.HIDE_PROJECT, { path: SITE });
  });

  it('asks first and leaves everything when the answer is no', async () => {
    provide([]);
    hoisted.confirm.mockResolvedValue(false);
    renderRail();
    remove('site');
    await act(async () => {});
    expect(hoisted.send).not.toHaveBeenCalledWith(MessageType.HIDE_PROJECT, expect.anything());
  });

  it('leaves the folder first when the window stands in it', async () => {
    provide([]);
    answerSend({ [MessageType.HIDE_PROJECT]: { status: 'ok', projects: [] } });
    renderRail();
    remove('ai-bridge');
    await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.HIDE_PROJECT, { path: AI }));
    expect(screen.getByTestId('place').textContent).not.toContain('workingDir');
  });

  it('deletes a workspace, whose chats go back to its folder', async () => {
    provide([ws()]);
    deleteWorkspace.mockResolvedValue({ ok: true });
    renderRail();
    remove('AI Bridge and site');
    await waitFor(() => expect(deleteWorkspace).toHaveBeenCalledWith('w1'));
    expect(hoisted.confirm).toHaveBeenCalledWith(expect.objectContaining({
      message: 'No folder and no chat is deleted. Its chats go back to ai-bridge.',
    }));
  });
});

describe('archived chats', () => {
  const archivedAt = '2026-11-05T10:00:00.000Z';
  const rowIds = () => Array.from(document.querySelectorAll('[data-rail-session]')).map((element) => element.getAttribute('data-rail-session'));
  // The core answers every change of a mark with this push to every window.
  const pushMarks = (payload: unknown) => act(() => {
    hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload }));
  });

  it('are left off the list of this window, and listed again while searching', async () => {
    provide([]);
    hoisted.sessions = [chat('s1', 'Update the site card'), chat('s2', 'Old idea'), chat('s3', 'Another idea')];
    renderRail();
    pushMarks({ archivedSessions: { s2: archivedAt } });
    await waitFor(() => expect(rowIds()).toEqual(['s1', 's3']));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'idea' } });
    await waitFor(() => expect(rowIds()).toEqual(['s2', 's3']));
    expect(document.querySelectorAll('[data-rail-archived]')).toHaveLength(1);
  });

  it('keep the row of the chat that is open in this window', async () => {
    provide([]);
    hoisted.sessions = [chat('s1', 'Update the site card'), chat('s3', 'Another idea')];
    renderRail();
    pushMarks({ archivedSessions: { s1: archivedAt } });
    await waitFor(() => expect(document.querySelectorAll('[data-rail-archived]')).toHaveLength(1));
    expect(rowIds()).toEqual(['s1', 's3']);
  });

  it('are archived from the row menu', async () => {
    provide([]);
    renderRail();
    fireEvent.click(within(openMenu('Update the site card')).getByRole('menuitem', { name: 'Archive' }));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.SET_SESSION_ARCHIVED, { sessionId: 's1', archived: true });
  });

  it('say so when they are archived, with a way back, and only when the core kept it', async () => {
    provide([]);
    renderRail();
    const archive = () => fireEvent.click(within(openMenu('Update the site card')).getByRole('menuitem', { name: 'Archive' }));
    archive();
    await waitFor(() => expect(hoisted.toast).toHaveBeenCalledTimes(1));
    const message = render(hoisted.toast.mock.calls[0][0]({ id: 't1' }));
    expect(message.container).toHaveTextContent('Archived');
    fireEvent.click(message.getByRole('button', { name: 'Undo' }));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.SET_SESSION_ARCHIVED, { sessionId: 's1', archived: false });
    message.unmount();

    hoisted.toast.mockClear();
    answerSend({ [MessageType.SET_SESSION_ARCHIVED]: { status: 'error' } });
    archive();
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledTimes(1));
    expect(hoisted.toast).not.toHaveBeenCalled();
  });

  it('are one press from the sort and filter button, for the environment this window is in', async () => {
    provide([]);
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Sort and filter chats' }));
    const menu = screen.getByRole('menu', { name: 'Sort and filter chats' });
    expect(menu.lastElementChild).toHaveTextContent('Archived chats…');
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Archived chats…' }));
    expect(await screen.findByRole('dialog', { name: 'Archived chats in ai-bridge' })).toBeInTheDocument();
  });

  it('are archived from the row menu without dropping the keyboard to the page', async () => {
    provide([]);
    hoisted.sessions = [chat('s1', 'Update the site card'), chat('s2', 'Old idea'), chat('s3', 'Another idea')];
    renderRail();
    fireEvent.click(within(openMenu('Old idea')).getByRole('menuitem', { name: 'Archive' }));
    pushMarks({ archivedSessions: { s2: archivedAt } });
    await waitFor(() => expect(rowIds()).toEqual(['s1', 's3']));
    await waitFor(() => expect(document.activeElement?.getAttribute('data-rail-session')).toBe('s3'));
  });

  it('leave the keyboard on their environment when no other chat is listed there', async () => {
    provide([]);
    hoisted.sessions = [chat('s2', 'Old idea')];
    renderRail();
    fireEvent.click(within(openMenu('Old idea')).getByRole('menuitem', { name: 'Archive' }));
    pushMarks({ archivedSessions: { s2: archivedAt } });
    await waitFor(() => expect(rowIds()).toEqual([]));
    await waitFor(() => expect(document.activeElement).toHaveAttribute('data-rail-environment'));
    expect(document.activeElement).toHaveTextContent('ai-bridge');
  });

  it('are listed per environment in a dialog, which unarchives and opens', async () => {
    provide([]);
    hoisted.index.mockImplementation((_dir: string, _nested: boolean, _range: unknown, _workspace: unknown, archived?: string) => Promise.resolve(
      archived === 'only'
        ? { sessions: [chat('x2', 'Older archive', SITE), chat('x1', 'Newest archive', SITE)], hasMore: false, nextOffset: 2 }
        : { sessions: [], hasMore: false, nextOffset: 0 },
    ));
    renderRail();
    pushMarks({ archivedSessions: { x1: archivedAt, x2: '2026-11-04T10:00:00.000Z' } });
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archived chats in site' });
    await waitFor(() => expect(dialog.querySelectorAll('[data-archived-session]')).toHaveLength(2));
    expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { limit: 20 }, null, 'only');
    // The most recently archived chat comes first.
    expect(Array.from(dialog.querySelectorAll('[data-archived-session]')).map((element) => element.getAttribute('data-archived-session')))
      .toEqual(['x1', 'x2']);

    fireEvent.click(within(dialog.querySelector('[data-archived-session="x2"]') as HTMLElement).getByRole('button', { name: 'Unarchive' }));
    expect(hoisted.send).toHaveBeenCalledWith(MessageType.SET_SESSION_ARCHIVED, { sessionId: 'x2', archived: false });
    expect(dialog.querySelector('[data-archived-session="x2"]')).toBeNull();
    // The button that was pressed left with its row: focus went to the row that stays.
    await waitFor(() => expect(dialog.querySelector('[data-archived-session="x1"]')?.contains(document.activeElement)).toBe(true));

    fireEvent.click(within(dialog).getByRole('button', { name: 'Open' }));
    expect(screen.queryByRole('dialog', { name: 'Archived chats in site' })).not.toBeInTheDocument();
    expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/x1?workingDir=${SITE}`);
  });

  it('say so when an environment has none', async () => {
    provide([]);
    renderRail();
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    expect(await screen.findByText('No archived chats here.')).toBeInTheDocument();
  });

  it('are not called missing when they could not be loaded', async () => {
    provide([]);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    hoisted.index.mockRejectedValue(new Error('no answer'));
    renderRail();
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    expect(await screen.findByText('The archived chats could not be loaded.')).toBeInTheDocument();
    expect(screen.queryByText('No archived chats here.')).not.toBeInTheDocument();
    logged.mockRestore();
  });

  it('can be deleted from the dialog after asking', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Newest archive', SITE)], hasMore: false, nextOffset: 1 });
    renderRail();
    pushMarks({ archivedSessions: { x1: archivedAt } });
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archived chats in site' });
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Delete chat' }));
    await waitFor(() => expect(hoisted.destroy).toHaveBeenCalledWith('x1', SITE));
    expect(hoisted.confirm).toHaveBeenCalled();
    // A chat that is not open here leaves this window where it is.
    expect(hoisted.resetToNewSession).not.toHaveBeenCalled();
  });

  it('leave the window when the deleted chat is the one open in it', async () => {
    provide([]);
    // The mocked session context has s1 open.
    hoisted.index.mockResolvedValue({ sessions: [chat('s1', 'Update the site card')], hasMore: false, nextOffset: 1 });
    renderRail();
    pushMarks({ archivedSessions: { s1: archivedAt } });
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archived chats in site' });
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Delete chat' }));
    await waitFor(() => expect(hoisted.destroy).toHaveBeenCalledWith('s1', SITE));
    await waitFor(() => expect(hoisted.resetToNewSession).toHaveBeenCalledTimes(1));
  });

  it('show more of the list when asked', async () => {
    provide([]);
    hoisted.index.mockImplementation((_dir: string, _nested: boolean, range: { limit: number }) => Promise.resolve({
      sessions: [chat('x1', 'Newest archive', SITE)], hasMore: range.limit < 40, nextOffset: 1,
    }));
    renderRail();
    pushMarks({ archivedSessions: { x1: archivedAt } });
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Archived chats…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archived chats in site' });
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Show more' }));
    await waitFor(() => expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { limit: 40 }, null, 'only'));
  });
});

describe('sorting and filtering the rail', () => {
  const rowIds = () => Array.from(document.querySelectorAll('[data-rail-session]')).map((element) => element.getAttribute('data-rail-session'));
  const chooseView = (name: string) => {
    fireEvent.click(screen.getByRole('button', { name: 'Sort and filter chats' }));
    fireEvent.click(screen.getByRole('menuitemcheckbox', { name }));
  };

  it('starts on the last activity with every agent and no dot', () => {
    provide([]);
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Sort and filter chats' }));
    expect(screen.getByRole('menuitemcheckbox', { name: 'Last activity' })).toBeChecked();
    expect(screen.getByRole('menuitemcheckbox', { name: 'All agents' })).toBeChecked();
    expect(document.querySelector('[data-rail-view-dot]')).toBeNull();
    // The button says it is open, and the group captions are text, not disabled items.
    expect(screen.getByRole('button', { name: 'Sort and filter chats' })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('menu', { name: 'Sort and filter chats' })).toHaveTextContent('Sort by');
    expect(screen.queryByRole('menuitem', { name: 'Sort by' })).toBeNull();
    expect(screen.queryByRole('menuitem', { name: 'Show' })).toBeNull();
  });

  it('orders by title, shows a dot, remembers the choice, and asks for the whole list', async () => {
    provide([]);
    hoisted.hasMore = true;
    hoisted.sessions = [chat('s1', 'Zeta'), chat('s2', 'alpha'), chat('s3', 'Mid')];
    renderRail();
    expect(rowIds()).toEqual(['s1', 's2', 's3']);
    expect(hoisted.loadAll).not.toHaveBeenCalled();
    chooseView('Title');
    await waitFor(() => expect(rowIds()).toEqual(['s2', 's3', 's1']));
    expect(hoisted.loadAll).toHaveBeenCalled();
    expect(document.querySelector('[data-rail-view-dot]')).not.toBeNull();
    expect(JSON.parse(localStorage.getItem('aibridge:shell:rail-view') ?? '{}')).toEqual({ sort: 'title', agent: 'all' });
  });

  it('filters by agent but keeps the chat that is open', () => {
    provide([]);
    hoisted.sessions = [chat('s1', 'Claude chat'), Object.assign(chat('s2', 'Built-in chat'), { harness: 'native' }), chat('s3', 'Other claude')];
    renderRail();
    chooseView('Built-in agent');
    expect(rowIds()).toEqual(['s1', 's2']);
    chooseView('Other agents');
    expect(rowIds()).toEqual(['s1', 's3']);
  });

  it('asks for the whole list when it shows the chats of some agents, so none of them waits behind Show more', async () => {
    provide([]);
    hoisted.hasMore = true;
    hoisted.sessions = [Object.assign(chat('s1', 'Built-in chat'), { harness: 'native' })];
    hoisted.index.mockResolvedValue({ sessions: [Object.assign(chat('x1', 'Zebra', SITE), { harness: 'native' })], hasMore: true, nextOffset: 1 });
    renderRail();
    fireEvent.click(heading('site'));
    await screen.findByRole('button', { name: /^Zebra/ });
    expect(hoisted.loadAll).not.toHaveBeenCalled();
    chooseView('Other agents');
    expect(hoisted.loadAll).toHaveBeenCalled();
    await waitFor(() => expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { offset: 1 }, null));
  });

  it('applies to the chats of other environments and asks them for everything', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Zebra', SITE), chat('x2', 'Apple', SITE)], hasMore: true, nextOffset: 2 });
    renderRail();
    fireEvent.click(heading('site'));
    await screen.findByRole('button', { name: /^Zebra/ });
    chooseView('Title');
    await waitFor(() => expect(hoisted.index).toHaveBeenCalledWith(SITE, false, { offset: 2 }, null));
    await waitFor(() => expect(rowIds().filter((id) => id?.startsWith('x'))).toEqual(['x2', 'x1']));
  });

  it('opens with the stored choice and falls back to the default when it is damaged', () => {
    provide([]);
    localStorage.setItem('aibridge:shell:rail-view', 'garbage');
    renderRail();
    expect(document.querySelector('[data-rail-view-dot]')).toBeNull();
  });
});

describe('the rest of the menu', () => {
  it('turns the chats of subfolders on and off for every folder, and has no such item on a workspace', () => {
    provide([ws()]);
    renderRail();
    fireEvent.click(within(openMenu('site')).getByRole('menuitem', { name: 'Include chats from subfolders' }));
    expect(hoisted.updateSetting).toHaveBeenCalledWith('includeNestedSessions', true, 'global');
    expect(within(openMenu('AI Bridge and site')).queryByRole('menuitem', { name: /subfolders/ })).not.toBeInTheDocument();
  });

  it('copies every folder of the environment', () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    provide([ws()]);
    renderRail();
    fireEvent.click(within(openMenu('AI Bridge and site')).getByRole('menuitem', { name: 'Copy path' }));
    expect(writeText).toHaveBeenCalledWith(`${AI}\n${SITE}`);
  });

  it('opens on right click too, and gives the focus back to its row', () => {
    provide([]);
    renderRail();
    heading('site').focus();
    fireEvent.contextMenu(heading('site'));
    expect(screen.getByRole('menu', { name: 'site' })).toBeInTheDocument();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(heading('site')).toHaveFocus();
  });
});

describe('a folder the list does not know', () => {
  it('is listed at once and joins the list for the next window', async () => {
    provide([]);
    hoisted.dir = { workingDirectory: '/home/me/fresh', rootDir: '/home/me/fresh' };
    renderRail();
    expect(heading('fresh')).toHaveAttribute('aria-current', 'true');
    await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.ADD_PROJECT, { path: '/home/me/fresh' }));
  });

  it('is left alone while the list is still loading, and in a workspace window', async () => {
    provide([]);
    hoisted.dir = { workingDirectory: '/home/me/fresh', rootDir: '/home/me/fresh' };
    renderRail(shellWith({ isLoading: true, projects: [] }));
    await act(async () => {});
    expect(hoisted.send).not.toHaveBeenCalledWith(MessageType.ADD_PROJECT, expect.anything());
    cleanup();

    const current = ws({ mainProject: '/home/me/fresh' });
    provide([current], current);
    renderRail();
    await act(async () => {});
    expect(hoisted.send).not.toHaveBeenCalledWith(MessageType.ADD_PROJECT, expect.anything());
  });
});

describe('search', () => {
  const search = (value: string) => fireEvent.change(screen.getByRole('searchbox'), { target: { value } });

  it('keeps the current environment and the ones that answer by name or folder', () => {
    provide([]);
    renderRail();
    search('post');
    expect(headings()).toEqual(['ai-bridge', 'postkit']);
  });

  it('filters the chats loaded in an open environment by title', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Landing page', SITE), chat('x2', 'Footer', SITE)], hasMore: false, nextOffset: 2 });
    renderRail();
    fireEvent.click(heading('site'));
    await screen.findByRole('button', { name: /^Landing page/ });
    search('landing');
    expect(screen.getByRole('button', { name: /^Landing page/ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Footer/ })).not.toBeInTheDocument();
  });

  it('lists all the chats of a project that was found itself', async () => {
    provide([]);
    hoisted.index.mockResolvedValue({ sessions: [chat('x1', 'Landing page', SITE), chat('x2', 'Footer', SITE)], hasMore: false, nextOffset: 2 });
    renderRail();
    search('site');
    fireEvent.click(heading('site'));
    expect(await screen.findByRole('button', { name: /^Landing page/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Footer/ })).toBeInTheDocument();
  });

  describe('of every project', () => {
    const field = () => screen.getByRole('searchbox');
    const searchAll = () => screen.queryByRole('button', { name: 'Search all projects' });
    const groups = () => Array.from(document.querySelectorAll('[data-rail-matches-in]')).map((element) => element.getAttribute('aria-label'));
    const rowIds = () => Array.from(document.querySelectorAll('[data-rail-session],[data-rail-match]'))
      .map((element) => element.getAttribute('data-rail-session') ?? element.getAttribute('data-rail-match'));
    const said = (sessionId: string, workingDir: string, title: string, snippet: string) => ({
      workingDir, sessionId, messageUuid: `m-${sessionId}`, sourceMessageUuid: `m-${sessionId}`, title, role: 'user', snippet,
    });
    const found = (results: unknown[], nextCursor: string | null = null) => ({
      results, nextCursor, scannedFiles: 1, totalFiles: 1, skippedEntries: 0, scopeTruncated: false,
    });
    /** What the core lists per folder. */
    const chatsOf = (byDir: Record<string, SessionMetaDto[]>) => hoisted.index.mockImplementation(
      (dir: string) => Promise.resolve({ sessions: byDir[dir] ?? [], hasMore: false, nextOffset: 0 }),
    );

    it('is offered under a search that found nothing here, which says where it looked', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      renderRail();
      expect(searchAll()).not.toBeInTheDocument();
      search('landing');
      expect(await screen.findByText('No chats match in ai-bridge.')).toBeInTheDocument();
      expect(searchAll()).toBeInTheDocument();
    });

    it('finds the chats of closed projects by title, each under its project, and leaves out the projects without one', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      // The match is not on the first page of its project.
      hoisted.index.mockImplementation((dir: string, _nested: boolean, range: { offset?: number }) => Promise.resolve(
        dir !== SITE
          ? { sessions: [chat('p1', 'Queue', POSTKIT)], hasMore: false, nextOffset: 1 }
          : range.offset
            ? { sessions: [chat('x1', 'Landing page', SITE)], hasMore: false, nextOffset: 2 }
            : { sessions: [chat('x2', 'Footer', SITE)], hasMore: true, nextOffset: 1 },
      ));
      renderRail();
      search('landing');
      fireEvent.click(searchAll()!);
      expect(field()).toHaveFocus();
      expect(await screen.findByRole('button', { name: /^Landing page/ })).toBeInTheDocument();
      await waitFor(() => expect(screen.queryByText('Searching…')).not.toBeInTheDocument());
      expect(groups()).toEqual(['site']);
      expect(rowIds()).toEqual(['x1']);
      expect(searchAll()).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: /^Landing page/ }));
      expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/x1?workingDir=${SITE}`);
    });

    it('finds a project by its name, but none by a word of the path all of them lie under', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      chatsOf({ [SITE]: [chat('x1', 'Landing page', SITE)], [POSTKIT]: [chat('x2', 'Weekly plan', POSTKIT)] });
      renderRail();
      search('SİTE');
      fireEvent.click(searchAll()!);
      expect(await screen.findByRole('button', { name: /^Landing page/ })).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /^Weekly plan/ })).not.toBeInTheDocument();

      search(SITE.split('/').filter(Boolean)[0]);
      expect(await screen.findByText('No chats match in any project.')).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /^Landing page/ })).not.toBeInTheDocument();
    });

    it('finds the project of this window by its name too', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      hoisted.sessions = [chat('s1', 'Update the site card'), chat('s2', 'Fix the build')];
      renderRail();
      search('AI-Bridge');
      fireEvent.click(searchAll()!);
      await waitFor(() => expect(rowIds()).toEqual(['s1', 's2']));
      expect(groups()).toEqual(['ai-bridge']);
      expect(screen.queryByText('No chats match in any project.')).not.toBeInTheDocument();
    });

    it('lists the pinned chats of a project found by its name as well, as the search beside it does', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      chatsOf({ [SITE]: [chat('x1', 'Landing page', SITE), chat('x2', 'Footer', SITE)] });
      hoisted.sessions = [chat('s1', 'Update the card')];
      renderRail();
      act(() => {
        hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload: {
          pinnedSessions: ['x1', 's1'],
          pinnedSessionPlaces: { x1: { workingDir: SITE, title: 'Landing page' }, s1: { workingDir: AI, title: 'Update the card' } },
        } }));
      });
      const pinnedIds = () => Array.from(document.querySelectorAll('[data-rail-pinned-group] [data-rail-session]')).map((element) => element.getAttribute('data-rail-session'));
      search('site');
      fireEvent.click(heading('site'));
      await waitFor(() => expect(rowIds()).toEqual(['x1', 'x2']));
      expect(pinnedIds()).toEqual(['x1']);
      // A word of the path that every project lies under is no name of one.
      search(SITE.split('/').filter(Boolean)[0]);
      await waitFor(() => expect(rowIds()).toEqual([]));
      search('site');
      await waitFor(() => expect(rowIds()).toEqual(['x1', 'x2']));

      fireEvent.click(searchAll()!);
      await waitFor(() => expect(rowIds()).toEqual(['x1', 'x2']));
      expect(pinnedIds()).toEqual(['x1']);
      // The plain search of the window's own project looks at its chats, not at its name.
      search('ai-bridge');
      await waitFor(() => expect(pinnedIds()).toEqual(['s1']));
      fireEvent.keyDown(field(), { key: 'Escape' });
      search('ai-bridge');
      expect(pinnedIds()).toEqual([]);
    });

    it('gives the keyboard back to the field when the only match of a project is deleted', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      chatsOf({ [SITE]: [chat('x1', 'Landing page', SITE)], [POSTKIT]: [chat('x2', 'Landing plan', POSTKIT)] });
      renderRail();
      search('landing');
      fireEvent.click(searchAll()!);
      await waitFor(() => expect(rowIds()).toEqual(['x1', 'x2']));
      const button = screen.getByRole('button', { name: 'More actions: Landing page' });
      button.focus();
      chatsOf({ [SITE]: [], [POSTKIT]: [chat('x2', 'Landing plan', POSTKIT)] });
      fireEvent.click(within(openMenu('Landing page')).getByRole('menuitem', { name: 'Delete chat' }));
      await waitFor(() => expect(rowIds()).toEqual(['x2']));
      await waitFor(() => expect(field()).toHaveFocus());
    });

    it('finds the words inside the chats of every project, names the project and opens the chat in its own folder', async () => {
      provide([ws({ id: 'w5', name: 'Site and postkit', mainProject: SITE, linkedProjects: [POSTKIT] })], null, 'ready', { x9: 'w5' });
      answerSend({
        [MessageType.SEARCH_CONVERSATIONS]: found([
          said('x9', SITE, 'Shared header', 'the landing block'),
          said('g1', '/home/me/gone', 'Old site', 'landing again'),
        ]),
      });
      renderRail();
      search('landing');
      fireEvent.click(searchAll()!);
      const match = await screen.findByRole('button', { name: /Shared header.*Site and postkit.*the landing block/ });
      expect(hoisted.send).toHaveBeenCalledWith(
        MessageType.SEARCH_CONVERSATIONS,
        expect.objectContaining({ query: 'landing', workingDir: AI, allProjects: true }),
      );
      // A folder that is on no list goes by its own name.
      expect(screen.getByRole('button', { name: /Old site.*gone.*landing again/ })).toBeInTheDocument();
      fireEvent.click(match);
      expect(screen.getByTestId('place')).toHaveTextContent(`/sessions/x9?workingDir=${SITE}&workspace=w5`);
      expect(getPendingMessageTarget()).toEqual({ sessionId: 'x9', messageUuid: 'm-x9' });
    });

    it('does not say that a chat is in this environment when it is in another one with the same folder', async () => {
      const both = ws();
      provide([both], both, 'ready', { c2: 'w1' });
      hoisted.sessions = [];
      answerSend({
        [MessageType.SEARCH_CONVERSATIONS]: found([
          said('c1', AI, 'Of the folder', 'the landing page'),
          said('c2', AI, 'Of both folders', 'landing again'),
        ]),
      });
      renderRail();
      search('landing');
      expect(await screen.findByRole('button', { name: /Of both folders/ })).toBeInTheDocument();
      expect(rowIds()).toEqual(['c2']);
      fireEvent.click(searchAll()!);
      expect(await screen.findByRole('button', { name: /Of the folder.*ai-bridge/ })).toBeInTheDocument();
      expect(rowIds()).toEqual(['c1', 'c2']);
    });

    it('says when no project has it, and only then', async () => {
      provide([]);
      let answer: (value: unknown) => void = () => {};
      hoisted.send.mockImplementation((type: MessageType, payload: { allProjects?: boolean }) => (
        type === MessageType.SEARCH_CONVERSATIONS && payload.allProjects
          ? new Promise((resolve) => { answer = resolve; })
          : Promise.resolve(type === MessageType.SEARCH_CONVERSATIONS ? found([]) : {})
      ));
      renderRail();
      search('nowhere');
      fireEvent.click(searchAll()!);
      await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.SEARCH_CONVERSATIONS, expect.objectContaining({ allProjects: true })));
      expect(screen.getByText('Searching…')).toBeInTheDocument();
      expect(screen.queryByText('No chats match in any project.')).not.toBeInTheDocument();
      await act(async () => { answer(found([])); });
      expect(await screen.findByText('No chats match in any project.')).toBeInTheDocument();
    });

    it('is the last row the arrow keys reach', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([said('c1', AI, 'Of the folder', 'the landing page')]) });
      renderRail();
      search('landing');
      const match = await screen.findByRole('button', { name: /Of the folder/ });
      act(() => match.focus());
      fireEvent.keyDown(match, { key: 'ArrowDown' });
      expect(searchAll()).toHaveFocus();
      fireEvent.keyDown(searchAll()!, { key: 'ArrowUp' });
      expect(match).toHaveFocus();
    });

    it('is a search like the other: Enter widens it when nothing is found, and emptying the field narrows it again', async () => {
      provide([]);
      answerSend({ [MessageType.SEARCH_CONVERSATIONS]: found([]) });
      chatsOf({ [SITE]: [chat('x1', 'Landing page', SITE)] });
      renderRail();
      search('landing');
      fireEvent.keyDown(field(), { key: 'Enter' });
      await screen.findByRole('button', { name: /^Landing page/ });
      // Down goes into the rows, and the one stop of the Tab key is the first of them.
      expect(sessionRow('x1')).toHaveAttribute('tabindex', '0');
      fireEvent.keyDown(field(), { key: 'ArrowDown' });
      expect(sessionRow('x1')).toHaveFocus();

      fireEvent.keyDown(field(), { key: 'Escape' });
      expect(headings()).toEqual(['ai-bridge', 'site', 'postkit']);
      search('landing');
      expect(groups()).toEqual([]);
      expect(searchAll()).toBeInTheDocument();
    });
  });
});

describe('the pages under New chat', () => {
  it('open the area of agents, skills and teams on its agents', () => {
    provide([]);
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Subagents & skills' }));
    expect(screen.getByTestId('place')).toHaveTextContent(/^\/agents/);
  });
});

describe('Chat and Code', () => {
  const CHATS = '/home/me/AI Bridge Chats';
  const chatsProject = { name: 'AI Bridge Chats', path: CHATS, sessionCount: 1, lastModified: '2026-10-28T10:00:00Z', createdAt: '' };
  const pinnedTitles = () => Array.from(document.querySelectorAll('[data-rail-pinned-group] [data-rail-session]')).map((element) => element.getAttribute('data-rail-session'));
  const pushMarks = (payload: unknown) => act(() => {
    hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload }));
  });
  const pins = {
    pinnedSessions: ['code-1', 'chat-1', 'code-2'],
    pinnedSessionPlaces: {
      'code-1': { workingDir: AI, title: 'Fix the build' },
      'chat-1': { workingDir: CHATS, title: 'Holiday plan' },
      'code-2': { workingDir: SITE, title: 'Landing page', workspace: 'w1' },
    },
  };
  beforeEach(() => localStorage.removeItem('aibridge:rail:chatDir'));

  it('Code lists neither the chat folder nor a chat pinned on the Chat side, though this profile never opened Chat', async () => {
    provide([]);
    hoisted.mode = { chatWithoutFolder: false, chatDir: CHATS };
    renderRail(shellWith({ projects: [...baseProjects.projects, chatsProject] }));
    pushMarks(pins);
    await waitFor(() => expect(pinnedTitles()).toEqual(['code-1', 'code-2']));
    expect(headings()).not.toContain('AI Bridge Chats');
    expect(document.querySelector('[data-rail-mode]')?.getAttribute('data-rail-mode')).toBe('code');
  });

  it('Chat lists only its own chats and its own pins', async () => {
    provide([]);
    hoisted.dir = { workingDirectory: CHATS, rootDir: CHATS };
    hoisted.mode = { chatWithoutFolder: true, chatDir: CHATS };
    renderRail(shellWith({ projects: [...baseProjects.projects, chatsProject] }));
    pushMarks(pins);
    await waitFor(() => expect(pinnedTitles()).toEqual(['chat-1']));
    expect(headings()).toEqual(['AI Bridge Chats']);
    expect(document.querySelector('[data-rail-mode]')?.getAttribute('data-rail-mode')).toBe('chat');
  });

  const place = () => screen.getByTestId('place').textContent;
  const hrefOf = (dir: string) => `/sessions/new?workingDir=${encodeURIComponent(dir)}`;

  it('Code leads back to the project after Chat, though the window arrived in Chat before its settings answered', async () => {
    provide([]);
    hoisted.mode = { chatWithoutFolder: false, chatDir: CHATS };
    // The window moves when the core names the folder; the settings of that folder are not there yet.
    hoisted.send.mockImplementation((type: MessageType) => {
      if (type !== MessageType.OPEN_CHAT_WITHOUT_FOLDER) return Promise.resolve({});
      hoisted.dir = { workingDirectory: CHATS, rootDir: CHATS };
      hoisted.mode = {};
      return Promise.resolve({ path: CHATS });
    });
    renderRail(shellWith({ projects: [...baseProjects.projects, chatsProject] }), hrefOf(AI));

    fireEvent.click(screen.getByRole('tab', { name: 'Chat' }));
    await waitFor(() => expect(place()).toBe(`/sessions/new?workingDir=${CHATS}`));

    hoisted.mode = { chatWithoutFolder: true, chatDir: CHATS };
    pushMarks({});
    expect(document.querySelector('[data-rail-mode]')?.getAttribute('data-rail-mode')).toBe('chat');
    fireEvent.click(screen.getByRole('tab', { name: 'Code' }));
    expect(place()).toBe(`/sessions/new?workingDir=${AI}`);
  });

  it('Code never follows a remembered place that is the chat folder, as an older release stored one', () => {
    provide([]);
    localStorage.setItem(`aibridge:rail:lastCode:${resolvePanelId()}`, hrefOf(CHATS));
    hoisted.dir = { workingDirectory: CHATS, rootDir: CHATS };
    hoisted.mode = { chatWithoutFolder: true, chatDir: CHATS };
    renderRail(shellWith({ projects: [...baseProjects.projects, chatsProject] }), hrefOf(CHATS));

    fireEvent.click(screen.getByRole('tab', { name: 'Code' }));
    expect(place()).toBe(`/sessions/new?workingDir=${AI}`);
  });
});

describe('the pinned chats and the keyboard', () => {
  const pins = {
    pinnedSessions: ['s1', 'p1'],
    pinnedSessionPlaces: {
      s1: { workingDir: AI, title: 'Update the site card' },
      p1: { workingDir: SITE, title: 'Landing page' },
    },
  };
  const pin = (payload: unknown) => act(() => {
    hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload }));
  });
  const field = () => screen.getByRole('searchbox');
  const place = () => screen.getByTestId('place').textContent;
  beforeEach(() => {
    hoisted.sessions = [chat('s1', 'Update the site card'), chat('s2', 'Fix the build')];
    provide([]);
    renderRail();
    pin(pins);
  });

  it('are walked first by the arrows, and the open one is the way into the list for Tab', () => {
    expect(sessionRow('s1').closest('[data-rail-pinned-group]')).not.toBeNull();
    expect(sessionRow('s1')).toHaveAttribute('tabindex', '0');
    fireEvent.keyDown(field(), { key: 'ArrowDown' });
    expect(sessionRow('s1')).toHaveFocus();
    fireEvent.keyDown(sessionRow('s1'), { key: 'ArrowDown' });
    expect(sessionRow('p1')).toHaveFocus();
    fireEvent.keyDown(sessionRow('p1'), { key: 'ArrowDown' });
    expect(heading('ai-bridge')).toHaveFocus();
  });

  it('are opened by Enter in the search when their title is the one it finds', () => {
    fireEvent.change(field(), { target: { value: 'landing' } });
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(place()).toBe(`/sessions/p1?workingDir=${SITE}`);
  });

  it('are on the way of the previous and next chat keys', () => {
    fireEvent.keyDown(window, { key: 'PageDown', ctrlKey: true });
    expect(place()).toBe(`/sessions/p1?workingDir=${SITE}`);
  });

  it('leave their environment with a word on where its chats are, only while it is open', () => {
    pin({ ...pins, pinnedSessions: ['s1', 's2'], pinnedSessionPlaces: { ...pins.pinnedSessionPlaces, s2: { workingDir: AI, title: 'Fix the build' } } });
    expect(screen.getByText('All its chats are above, under Pinned.')).toBeInTheDocument();
    expect(screen.queryByText('No chats yet')).not.toBeInTheDocument();
    fireEvent.click(heading('ai-bridge'));
    expect(screen.queryByText('All its chats are above, under Pinned.')).not.toBeInTheDocument();
  });

  it('leave their environment with a word on the others too when those are archived', async () => {
    hoisted.index.mockResolvedValue({ sessions: [chat('p1', 'Landing page'), chat('p2', 'Old page')], hasMore: false, nextOffset: 0 });
    pin({ ...pins, archivedSessions: { p2: '2026-12-01T10:00:00Z' } });
    fireEvent.click(heading('site'));
    expect(await screen.findByText('The pinned chats are above, the others are archived.')).toBeInTheDocument();
    expect(screen.queryByText('All its chats are above, under Pinned.')).not.toBeInTheDocument();
  });
});

describe('a window that has just moved', () => {
  it('does not give the pinned chats of the place it left the place it is in now', async () => {
    const told = () => hoisted.send.mock.calls.filter((call) => call[0] === MessageType.SET_SESSION_PINNED).map((call) => call[1]);
    const payload = { pinnedSessions: ['s1'], pinnedSessionPlaces: { s1: { workingDir: SITE, title: 'Update the site card' } } };
    const renderPinned = () => {
      renderRail();
      act(() => { hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload })); });
      expect(screen.getByRole('region', { name: 'Pinned' })).toBeInTheDocument();
    };
    hoisted.sessionsOfLastPlace = true;
    provide([]);
    renderPinned();
    expect(told()).toEqual([]);
    cleanup();

    // The same rows once the list is this place's: the chat is here, and the core learns it.
    hoisted.sessionsOfLastPlace = false;
    renderPinned();
    await waitFor(() => expect(told()).toEqual([{ sessionId: 's1', pinned: true, place: { workingDir: AI, title: 'Update the site card' } }]));
  });
});

describe('what the rail does not show', () => {
  const saved = (id: string, title: string, harness: string) => Object.assign(chat(id, title), { harness });

  it('says that a filter hides chats, over the environments and in a list it empties, and shows them all again', async () => {
    localStorage.setItem('aibridge:shell:rail-view', JSON.stringify({ sort: 'activity', agent: 'other' }));
    hoisted.index.mockResolvedValue({ sessions: [saved('n1', 'Landing page', 'native')], hasMore: false, nextOffset: 0 });
    provide([]);
    renderRail();
    fireEvent.click(heading('site'));
    expect(await screen.findByText('No chats with this filter.')).toBeInTheDocument();
    expect(screen.queryByText('No chats yet')).not.toBeInTheDocument();
    expect(screen.getByText("Only other agents' chats")).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Show all' }));
    expect(sessionRow('n1')).toBeInTheDocument();
    expect(screen.queryByText("Only other agents' chats")).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sort and filter chats' })).toHaveFocus();
  });

  it('says that the chats of a place are archived, and that there are none only when there are none', async () => {
    hoisted.index.mockResolvedValue({ sessions: [chat('n1', 'Landing page')], hasMore: false, nextOffset: 0 });
    provide([]);
    renderRail();
    act(() => {
      hoisted.handlers.get(MessageType.SESSION_MARKS_CHANGED)?.forEach((handler) => handler({ payload: { archivedSessions: { n1: '2026-12-01T10:00:00Z' } } }));
    });
    fireEvent.click(heading('site'));
    expect(await screen.findByText('All its chats are archived.')).toBeInTheDocument();
    hoisted.index.mockResolvedValue({ sessions: [], hasMore: false, nextOffset: 0 });
    fireEvent.click(heading('postkit'));
    expect(await screen.findByText('No chats yet')).toBeInTheDocument();
  });

  it('closes a menu with a second press on the button that opened it', () => {
    provide([]);
    renderRail();
    for (const name of ['Add an environment', 'Sort and filter chats', 'More actions: site']) {
      const button = screen.getByRole('button', { name });
      fireEvent.pointerDown(button);
      fireEvent.click(button);
      expect(screen.getByRole('menu')).toBeInTheDocument();
      expect(button).toHaveAttribute('aria-expanded', 'true');
      fireEvent.pointerDown(button);
      fireEvent.click(button);
      expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    }
  });
});
