import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Workspace } from '@/workspaces/types';
import { toChatWorkspace, visibleWorkspaces } from '@/workspaces/workspaceModel';

const ws = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: 'D:\\Projects\\ai-bridge', linkedProjects: ['D:\\Projects\\site'],
  readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const store = vi.hoisted(() => ({
  value: null as null | Record<string, unknown>,
}));
vi.mock('@/contexts/WorkspacesContext', () => ({
  useWorkspacesOrNull: () => store.value,
}));
// The project the window works in; null where there is no working-directory provider.
const windowDir = vi.hoisted(() => ({ value: null as null | { workingDirectory: string | null; workspaceId?: string | null } }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => windowDir.value,
}));

import { WorkspacesSection } from '../WorkspacesSection';

const openCreateDialog = vi.fn();
const openEditDialog = vi.fn();
const deleteWorkspace = vi.fn().mockResolvedValue({ ok: true });

function provide(workspaces: Workspace[], over: Record<string, unknown> = {}, windowWorkspace: Workspace | null = null) {
  store.value = {
    status: 'ready',
    workspaces,
    visible: visibleWorkspaces(workspaces),
    windowWorkspace: windowWorkspace ? toChatWorkspace(windowWorkspace) : null,
    openCreateDialog,
    openEditDialog,
    deleteWorkspace,
    ...over,
  };
}

const withRouter = (node: React.ReactNode) => <MemoryRouter>{node}</MemoryRouter>;

beforeEach(() => {
  vi.clearAllMocks();
  store.value = null;
  windowDir.value = null;
});
afterEach(cleanup);

const all = [
  ws(),
  ws({ id: 'w2', name: 'Hidden link', linkedProjects: ['D:\\Projects\\postkit'], hidden: true }),
  ws({ id: 'w3', name: 'Site and postkit', mainProject: 'D:\\Projects\\site', linkedProjects: ['D:\\Projects\\postkit'] }),
];

describe('WorkspacesSection (the Projects page)', () => {
  it('lists the visible workspaces with their projects and hides the hidden ones', () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    expect(screen.getByRole('heading', { name: 'Environments' })).toBeInTheDocument();
    expect(screen.getByText('AI Bridge and site')).toBeInTheDocument();
    expect(screen.getByText('Site and postkit')).toBeInTheDocument();
    expect(screen.queryByText('Hidden link')).not.toBeInTheDocument();
  });

  it('narrows with the page\'s search and leaves the empty answer to the project list', () => {
    provide(all);
    const { container, rerender } = render(withRouter(<WorkspacesSection query="postkit" />));
    expect(screen.getByText('Site and postkit')).toBeInTheDocument();
    expect(screen.queryByText('AI Bridge and site')).not.toBeInTheDocument();
    rerender(withRouter(<WorkspacesSection query="zzz" />));
    expect(container).toBeEmptyDOMElement();
  });

  it('says so when there are none yet, and offers to make one', () => {
    provide([]);
    render(withRouter(<WorkspacesSection query="" />));
    expect(screen.getByText(/Create an environment with several folders/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'New environment with several folders…' }));
    // No project is open on the Projects page: the dialog starts with none, and the user chooses it.
    expect(openCreateDialog).toHaveBeenCalledWith();
  });

  it('edits a workspace from its row', () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    fireEvent.click(screen.getByRole('button', { name: 'Edit environment AI Bridge and site' }));
    expect(openEditDialog).toHaveBeenCalledWith('w1');
  });

  it('asks in the page before deleting, and deletes only when confirmed', async () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    fireEvent.click(screen.getByRole('button', { name: 'Delete environment AI Bridge and site' }));

    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('Delete “AI Bridge and site”?')).toBeInTheDocument();
    expect(within(dialog).getByText(/listed under ai-bridge again/)).toBeInTheDocument();
    expect(deleteWorkspace).not.toHaveBeenCalled();

    // Keeping it answers "no".
    fireEvent.click(within(dialog).getByRole('button', { name: 'Keep it' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(deleteWorkspace).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Delete environment AI Bridge and site' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(deleteWorkspace).toHaveBeenCalledWith('w1'));
  });

  it('draws nothing where the backend has no workspaces', () => {
    provide(all, { status: 'unavailable', visible: [] });
    const { container } = render(withRouter(<WorkspacesSection query="" />));
    expect(container).toBeEmptyDOMElement();
  });
});
