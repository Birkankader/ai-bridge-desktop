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

import { WorkspacePickerSection } from '../WorkspacePickerSection';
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

describe('WorkspacePickerSection (board 2G)', () => {
  it('lists the workspaces above the projects and never a hidden one', () => {
    provide(all);
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    const section = screen.getByRole('region', { name: 'Workspaces' });
    expect(within(section).getByText('AI Bridge and site')).toBeInTheDocument();
    expect(within(section).getByText('Site and postkit')).toBeInTheDocument();
    expect(within(section).queryByText('Hidden link')).not.toBeInTheDocument();
    // The heading of the project list that follows closes the section.
    expect(within(section).getByRole('heading', { name: 'Projects' })).toBeInTheDocument();
  });

  it('shows each workspace\'s projects as tags', () => {
    provide([all[0]]);
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    expect(screen.getByText('ai-bridge').closest('[data-project-tag]')).toBeInTheDocument();
    expect(screen.getByText('site').closest('[data-project-tag]')).toBeInTheDocument();
  });

  it('a workspace row leads to a new chat in its main project, in the workspace', () => {
    provide([all[0]]);
    const onNavigate = vi.fn();
    render(withRouter(<WorkspacePickerSection onNavigate={onNavigate} />));
    const link = screen.getByRole('link', { name: /AI Bridge and site/ });
    expect(link).toHaveAttribute('href', '/sessions/new?workingDir=D%3A%5CProjects%5Cai-bridge&workspace=w1');
    fireEvent.click(link);
    expect(onNavigate).toHaveBeenCalled();
  });

  it('marks the workspace this window is in', () => {
    provide(all, {}, all[2]);
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    expect(screen.getByRole('link', { name: /Site and postkit/ })).toHaveAttribute('aria-current', 'true');
    expect(screen.getByRole('link', { name: /AI Bridge and site/ })).not.toHaveAttribute('aria-current');
  });

  it('opens the dialog to create one or to edit one, closing the menu around it', () => {
    provide(all);
    const onNavigate = vi.fn();
    render(withRouter(<WorkspacePickerSection onNavigate={onNavigate} />));
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    expect(openCreateDialog).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Edit workspace Site and postkit' }));
    expect(openEditDialog).toHaveBeenCalledWith('w3');
    expect(onNavigate).toHaveBeenCalledTimes(2);
  });

  it('starts the new workspace from the project of the window, as its main project', () => {
    provide(all);
    windowDir.value = { workingDirectory: 'D:\\Projects\\postkit' };
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    expect(openCreateDialog).toHaveBeenCalledTimes(1);
    expect(openCreateDialog).toHaveBeenCalledWith('D:\\Projects\\postkit');
  });

  it('starts from the main project of the workspace when the window is in one', () => {
    provide(all, {}, all[2]);
    windowDir.value = { workingDirectory: 'D:\\Projects\\site', workspaceId: 'w3' };
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    expect(openCreateDialog).toHaveBeenCalledWith('D:\\Projects\\site');
  });

  it('starts from no project where the window has none', () => {
    provide(all);
    windowDir.value = { workingDirectory: null };
    render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    expect(openCreateDialog).toHaveBeenCalledWith(null);
  });

  it('draws nothing without workspaces: no provider, an unsupported backend, or one still answering', () => {
    const { container, rerender } = render(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    expect(container).toBeEmptyDOMElement();
    provide(all, { status: 'unavailable', visible: [] });
    rerender(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    expect(container).toBeEmptyDOMElement();
    provide(all, { status: 'loading', visible: [] });
    rerender(withRouter(<WorkspacePickerSection onNavigate={vi.fn()} />));
    expect(container).toBeEmptyDOMElement();
  });
});

describe('WorkspacesSection (the Projects page)', () => {
  it('lists the visible workspaces with their projects and hides the hidden ones', () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    expect(screen.getByRole('heading', { name: 'Workspaces' })).toBeInTheDocument();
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

  it('says so when there are none yet, and offers the new-workspace action', () => {
    provide([]);
    render(withRouter(<WorkspacesSection query="" />));
    expect(screen.getByText(/No workspaces yet/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    // No project is open on the Projects page: the dialog starts with none, and the user chooses it.
    expect(openCreateDialog).toHaveBeenCalledWith();
  });

  it('edits a workspace from its row', () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    fireEvent.click(screen.getByRole('button', { name: 'Edit workspace AI Bridge and site' }));
    expect(openEditDialog).toHaveBeenCalledWith('w1');
  });

  it('asks in the page before deleting, and deletes only when confirmed', async () => {
    provide(all);
    render(withRouter(<WorkspacesSection query="" />));
    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace AI Bridge and site' }));

    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('Delete “AI Bridge and site”?')).toBeInTheDocument();
    expect(within(dialog).getByText(/listed under ai-bridge again/)).toBeInTheDocument();
    expect(deleteWorkspace).not.toHaveBeenCalled();

    // Keeping it answers "no".
    fireEvent.click(within(dialog).getByRole('button', { name: 'Keep it' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(deleteWorkspace).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace AI Bridge and site' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(deleteWorkspace).toHaveBeenCalledWith('w1'));
  });

  it('draws nothing where the backend has no workspaces', () => {
    provide(all, { status: 'unavailable', visible: [] });
    const { container } = render(withRouter(<WorkspacesSection query="" />));
    expect(container).toBeEmptyDOMElement();
  });
});
