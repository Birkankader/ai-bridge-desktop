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

async function renderPage() {
  render(<MemoryRouter><ProjectSelectorPage /></MemoryRouter>);
  await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));
  await act(async () => {
    listeners.get(MessageType.PROJECTS_LIST)!({ payload: { projects: PROJECTS, homeDir: null, favoritePaths: [], projectMeta: [] } });
  });
  await screen.findByRole('textbox');
}

beforeEach(() => {
  listeners.clear();
  send.mockReset();
  send.mockResolvedValue({});
  openCreateDialog.mockClear();
  localStorage.clear();
  store.value = null;
});

describe('the Projects page and workspaces (board 2C)', () => {
  it('has a "New workspace" button next to "Add project" where the backend knows workspaces', async () => {
    provide('ready', []);
    await renderPage();
    const buttons = screen.getAllByRole('button', { name: 'New workspace' });
    expect(buttons.length).toBeGreaterThanOrEqual(1);
    fireEvent.click(buttons[0]);
    expect(openCreateDialog).toHaveBeenCalledTimes(1);
    // No project is open here, so none is offered as the main project.
    expect(openCreateDialog).toHaveBeenCalledWith();
  });

  it('lists the visible workspaces above the projects, with an edit and a delete action each', async () => {
    provide('ready', [ws(), ws({ id: 'w2', name: 'Hidden link', hidden: true })]);
    await renderPage();
    const section = screen.getByRole('region', { name: 'Workspaces' });
    expect(within(section).getByText('AI Bridge and site')).toBeInTheDocument();
    expect(within(section).queryByText('Hidden link')).not.toBeInTheDocument();
    expect(within(section).getByRole('button', { name: 'Edit workspace AI Bridge and site' })).toBeInTheDocument();
    expect(within(section).getByRole('button', { name: 'Delete workspace AI Bridge and site' })).toBeInTheDocument();
  });

  it('is exactly the old page when the backend does not know workspaces', async () => {
    provide('unavailable', []);
    await renderPage();
    expect(screen.queryByRole('button', { name: 'New workspace' })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Workspaces' })).not.toBeInTheDocument();
    expect(screen.getByText('ai-bridge')).toBeInTheDocument();
  });

  it('is exactly the old page with no workspaces provider at all', async () => {
    await renderPage();
    expect(screen.queryByRole('button', { name: 'New workspace' })).not.toBeInTheDocument();
    expect(screen.getByText('site')).toBeInTheDocument();
  });

  it('the search narrows the workspaces along with the projects', async () => {
    provide('ready', [ws(), ws({ id: 'w3', name: 'Other', mainProject: '/work/elsewhere', linkedProjects: ['/work/more'] })]);
    await renderPage();
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'elsewhere' } });
    const section = screen.getByRole('region', { name: 'Workspaces' });
    expect(within(section).getByText('Other')).toBeInTheDocument();
    expect(within(section).queryByText('AI Bridge and site')).not.toBeInTheDocument();
  });
});
