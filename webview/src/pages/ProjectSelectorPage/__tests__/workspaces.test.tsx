import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType } from '@/shared';
import type { Workspace } from '@/workspaces/types';
import { visibleWorkspaces } from '@/workspaces/workspaceModel';

vi.mock('@/contexts', () => ({ useWorkingDir: () => ({ setWorkingDirectory: vi.fn() }) }));

type Listener = (message: { payload?: Record<string, unknown> }) => void;
const listeners = new Map<string, Listener>();
const send = vi.fn();
const subscribe = (type: string, cb: Listener) => {
  listeners.set(type, cb);
  return () => listeners.delete(type);
};
vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true, subscribe }),
}));

const store = vi.hoisted(() => ({ value: null as null | Record<string, unknown> }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => store.value }));
const settings = vi.hoisted(() => ({ chatDir: null as string | null }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => settings }));

import { ProjectSelectorPage } from '../index';

const PROJECTS = [
  { name: 'ai-bridge', path: '/work/ai-bridge', sessionCount: 4, lastModified: '2026-10-27T10:00:00Z', createdAt: '2026-01-01T00:00:00Z' },
  { name: 'site', path: '/work/site', sessionCount: 2, lastModified: '2026-10-26T10:00:00Z', createdAt: '2026-01-01T00:00:00Z' },
];

const ws = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: '/work/ai-bridge', linkedProjects: ['/work/site'],
  readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const openCreateDialog = vi.fn();

function provide(status: string, workspaces: Workspace[]) {
  store.value = {
    status, workspaces, visible: visibleWorkspaces(workspaces), openCreateDialog, openEditDialog: vi.fn(), deleteWorkspace: vi.fn(),
  };
}

async function renderPage(projects = PROJECTS) {
  render(<MemoryRouter><ProjectSelectorPage /></MemoryRouter>);
  await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));
  await act(async () => {
    listeners.get(MessageType.PROJECTS_LIST)!({ payload: { projects, homeDir: null, favoritePaths: [], projectMeta: [] } });
  });
}

beforeEach(() => {
  listeners.clear();
  send.mockReset();
  send.mockResolvedValue({});
  openCreateDialog.mockClear();
  localStorage.clear();
  store.value = null;
  settings.chatDir = null;
});

const NEW_ENVIRONMENT = 'New environment with several folders…';

describe('the Projects page and environments of several folders (board 2C)', () => {
  it('makes one from the button beside the heading of the environments, and from there alone', async () => {
    provide('ready', []);
    await renderPage();
    const section = screen.getByRole('region', { name: 'Environments' });
    fireEvent.click(within(section).getByRole('button', { name: NEW_ENVIRONMENT }));
    expect(screen.getAllByRole('button', { name: NEW_ENVIRONMENT })).toHaveLength(1);
    expect(openCreateDialog).toHaveBeenCalledTimes(1);
    // No project is open here, so none is offered as the main project.
    expect(openCreateDialog).toHaveBeenCalledWith();
  });

  it('lists the visible workspaces above the projects, with an edit and a delete action each', async () => {
    provide('ready', [ws(), ws({ id: 'w2', name: 'Hidden link', hidden: true })]);
    await renderPage();
    const section = screen.getByRole('region', { name: 'Environments' });
    expect(within(section).getByText('AI Bridge and site')).toBeInTheDocument();
    expect(within(section).queryByText('Hidden link')).not.toBeInTheDocument();
    expect(within(section).getByRole('button', { name: 'Edit environment AI Bridge and site' })).toBeInTheDocument();
    expect(within(section).getByRole('button', { name: 'Delete environment AI Bridge and site' })).toBeInTheDocument();
  });

  it('is exactly the old page when the backend does not know workspaces', async () => {
    provide('unavailable', []);
    await renderPage();
    expect(screen.queryByRole('button', { name: NEW_ENVIRONMENT })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Environments' })).not.toBeInTheDocument();
    expect(screen.getByText('ai-bridge')).toBeInTheDocument();
  });

  it('is exactly the old page with no workspaces provider at all', async () => {
    await renderPage();
    expect(screen.queryByRole('button', { name: NEW_ENVIRONMENT })).not.toBeInTheDocument();
    expect(screen.getByText('site')).toBeInTheDocument();
  });

  it('the search narrows the workspaces along with the projects', async () => {
    provide('ready', [ws(), ws({ id: 'w3', name: 'Other', mainProject: '/work/elsewhere', linkedProjects: ['/work/more'] })]);
    await renderPage();
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'elsewhere' } });
    const section = screen.getByRole('region', { name: 'Environments' });
    expect(within(section).getByText('Other')).toBeInTheDocument();
    expect(within(section).queryByText('AI Bridge and site')).not.toBeInTheDocument();
  });
});

describe('the folder of the chats without a project', () => {
  const CHATS = { name: 'AI Bridge Chats', path: 'C:\\Users\\ada\\AI Bridge Chats', sessionCount: 1, lastModified: '', createdAt: '' };
  beforeEach(() => { settings.chatDir = CHATS.path; });

  it('is no project of the list', async () => {
    await renderPage([...PROJECTS, CHATS]);
    expect(screen.getByText('ai-bridge')).toBeInTheDocument();
    expect(screen.queryByText('AI Bridge Chats')).not.toBeInTheDocument();
  });

  it('leaves the first screen as it is while it is all there is', async () => {
    provide('ready', []);
    await renderPage([CHATS]);
    expect(screen.getByRole('heading', { level: 1, name: 'AI Bridge' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open a folder…' })).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  });

  it('hides no environment behind the first screen', async () => {
    provide('ready', [ws()]);
    await renderPage([CHATS]);
    expect(screen.getByText('AI Bridge and site')).toBeInTheDocument();
    expect(screen.queryByText('No matching projects')).not.toBeInTheDocument();
  });

  it('is known from an earlier start while the settings have not answered', async () => {
    settings.chatDir = null;
    localStorage.setItem('aibridge:rail:chatDir', CHATS.path);
    await renderPage([CHATS]);
    expect(screen.getByRole('heading', { level: 1, name: 'AI Bridge' })).toBeInTheDocument();
  });
});
