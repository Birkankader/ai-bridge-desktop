import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { SessionMetaDto } from '@/dto';
import { AppShellContext, SessionActivityContext, type AppShellValue } from '../AppShellContext';
import type { ProjectsList } from '@/hooks/useProjectsList';
import type { Workspace } from '@/workspaces/types';
import { toChatWorkspace } from '@/workspaces/workspaceModel';

const AI = '/home/me/ai-bridge';
const SITE = '/home/me/site';

const hoisted = vi.hoisted(() => ({
  store: null as null | Record<string, unknown>,
  dir: { workingDirectory: '/home/me/ai-bridge', rootDir: '/home/me/ai-bridge' } as Record<string, unknown>,
  switcher: vi.fn(),
  noChats: false,
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({
    sessions: hoisted.noChats
      ? []
      : [Object.assign(new SessionMetaDto(), { id: 's1', title: 'Update the site card', updatedAt: new Date(), createdAt: new Date(), messageCount: 2, isSidechain: false })],
    currentSessionId: 's1', isLoading: false, sessionsServiceError: null,
    switchSession: vi.fn(), resetToNewSession: vi.fn(), renameSession: vi.fn(), deleteSession: vi.fn(),
    loadMoreSessions: vi.fn(), loadAllSessions: vi.fn(), hasMoreSessions: false,
  }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => hoisted.dir, useWorkingDir: () => hoisted.dir }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => hoisted.store }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openSession: vi.fn() }) }));
vi.mock('@/pages/ChatPage/SessionHeader/WorkingDirDropdown', () => ({
  WorkingDirDropdown: (props: { workspace?: { workspace: { name: string } } | null }) => {
    hoisted.switcher(props);
    return <button type="button" data-testid="project-switcher">{props.workspace ? `workspace ${props.workspace.workspace.name}` : 'project'}</button>;
  },
}));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({
  useConfirmDialog: () => ({ confirmDialog: null, confirm: vi.fn() }),
}));

import { SessionRail } from '../SessionRail';

const ws = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const projectsList: ProjectsList = {
  projects: [
    { name: 'ai-bridge', path: AI, sessionCount: 4, lastModified: '2026-10-27T10:00:00Z', createdAt: '' },
    { name: 'site', path: SITE, sessionCount: 2, lastModified: '2026-10-26T10:00:00Z', createdAt: '' },
    { name: 'postkit', path: '/home/me/postkit', sessionCount: 1, lastModified: '2026-10-20T10:00:00Z', createdAt: '' },
  ],
  setProjects: vi.fn(), homeDir: null, userName: null, favoritePaths: [], setFavoritePaths: vi.fn(), projectMeta: [], setProjectMeta: vi.fn(),
  isLoading: false, loadFailed: false,
};
const shell: AppShellValue = {
  railVisible: true, narrow: false, toggleRail: vi.fn(), showRail: vi.fn(), hideRail: vi.fn(), railId: 'rail', projects: projectsList,
};

function provide(workspaces: Workspace[], windowWorkspace: Workspace | null = null, status = 'ready') {
  hoisted.store = {
    status,
    workspaces,
    visible: workspaces.filter((w) => !w.hidden),
    windowWorkspace: windowWorkspace ? toChatWorkspace(windowWorkspace) : null,
  };
}

function renderRail() {
  render(
    <MemoryRouter>
      <AppShellContext.Provider value={shell}>
        <SessionActivityContext.Provider value={{ waiting: false, setWaiting: vi.fn() }}>
          <SessionRail />
        </SessionActivityContext.Provider>
      </AppShellContext.Provider>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  hoisted.store = null;
  hoisted.dir = { workingDirectory: AI, rootDir: AI };
  hoisted.switcher.mockClear();
  hoisted.noChats = false;
});
afterEach(cleanup);

describe('SessionRail with workspaces (boards 2D, 2G)', () => {
  it('lists the visible workspaces above the other projects, never a hidden one', () => {
    provide([ws(), ws({ id: 'w2', name: 'Hidden link', hidden: true }), ws({ id: 'w3', name: 'Site and postkit', mainProject: SITE, linkedProjects: ['/home/me/postkit'] })]);
    renderRail();
    const section = screen.getByRole('region', { name: 'Workspaces' });
    expect(within(section).getByText('AI Bridge and site')).toBeInTheDocument();
    expect(within(section).getByText('Site and postkit')).toBeInTheDocument();
    expect(screen.queryByText('Hidden link')).not.toBeInTheDocument();
    const order = [...document.querySelectorAll('section[aria-label]')].map((el) => el.getAttribute('aria-label'));
    expect(order.indexOf('Workspaces')).toBeLessThan(order.indexOf('Other projects'));
  });

  it('a workspace row opens a new chat in its main project, in the workspace', () => {
    provide([ws()]);
    renderRail();
    expect(screen.getByRole('link', { name: 'AI Bridge and site' })).toHaveAttribute(
      'href',
      `/sessions/new?workingDir=${encodeURIComponent(AI)}&workspace=w1`,
    );
  });

  it('marks the workspace this window is in, and hands the switcher the workspace to show', () => {
    const current = ws();
    provide([current], current);
    renderRail();
    expect(screen.getByRole('link', { name: 'AI Bridge and site' })).toHaveAttribute('aria-current', 'true');
    expect(screen.getByTestId('project-switcher')).toHaveTextContent('workspace AI Bridge and site');
    const lastCall = hoisted.switcher.mock.calls[hoisted.switcher.mock.calls.length - 1];
    expect(lastCall[0].workspace.workspace.id).toBe('w1');
  });

  it('in a workspace the main project is one of the projects listed, under a plain "Projects" heading', () => {
    const current = ws();
    provide([current], current);
    renderRail();
    const projects = screen.getByRole('region', { name: 'Projects' });
    expect(within(projects).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(projects).getByText('site')).toBeInTheDocument();
  });

  it('outside a workspace the current project is left out of "Other projects", as before', () => {
    provide([ws()]);
    renderRail();
    const others = screen.getByRole('region', { name: 'Other projects' });
    expect(within(others).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(others).getByText('site')).toBeInTheDocument();
    expect(screen.getByTestId('project-switcher')).toHaveTextContent('project');
  });

  it('heads the chat list of a workspace window "Chats in this workspace", with the date groups under it (board 2G)', () => {
    const current = ws();
    provide([current], current);
    renderRail();
    const heading = screen.getByTestId('rail-workspace-chats');
    expect(heading).toHaveTextContent('Chats in this workspace');
    const group = screen.getByRole('region', { name: 'Today' });
    expect(heading.compareDocumentPosition(group) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(group).getByText('Update the site card')).toBeInTheDocument();
  });

  it('a project window\'s chat list has no such heading', () => {
    provide([ws()]);
    renderRail();
    expect(screen.queryByTestId('rail-workspace-chats')).not.toBeInTheDocument();
    expect(screen.queryByText('Chats in this workspace')).not.toBeInTheDocument();
  });

  it('an empty workspace window says the workspace has no chats, not the project', () => {
    hoisted.noChats = true;
    const current = ws();
    provide([current], current);
    renderRail();
    expect(screen.getByText('No chats in this workspace yet.')).toBeInTheDocument();
    expect(screen.queryByText('No chats in this project yet.')).not.toBeInTheDocument();
    expect(screen.queryByTestId('rail-workspace-chats')).not.toBeInTheDocument();
  });

  it('an empty project window, even one where workspaces exist, still says the project has none', () => {
    hoisted.noChats = true;
    provide([ws()]);
    renderRail();
    expect(screen.getByText('No chats in this project yet.')).toBeInTheDocument();
    expect(screen.queryByText('No chats in this workspace yet.')).not.toBeInTheDocument();
  });

  it('is the old rail where the backend knows no workspaces', () => {
    provide([], null, 'unavailable');
    renderRail();
    expect(screen.queryByRole('region', { name: 'Workspaces' })).not.toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Other projects' })).toBeInTheDocument();
  });

  it('is the old rail with no workspaces provider at all', () => {
    renderRail();
    expect(screen.queryByRole('region', { name: 'Workspaces' })).not.toBeInTheDocument();
  });
});
