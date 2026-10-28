import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { Workspace } from '@/workspaces/types';

const AI = 'D:\\Projects\\ai-bridge';
const SITE = 'D:\\Projects\\personel-website';
const POSTKIT = 'D:\\Projects\\postkit';

const hoisted = vi.hoisted(() => ({
  store: {} as Record<string, unknown>,
  send: vi.fn(),
  projects: [] as Array<{ name: string; path: string; sessionCount: number; lastModified: string; createdAt: string }>,
}));

vi.mock('@/contexts/WorkspacesContext', () => ({
  useWorkspaces: () => hoisted.store,
  useWorkspacesOrNull: () => hoisted.store,
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: hoisted.send }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: hoisted.projects, homeDir: null, favoritePaths: [], projectMeta: [], isLoading: false, loadFailed: false }),
}));

import { WorkspaceDialog } from '../WorkspaceDialog';

const project = (name: string, path: string, daysAgo: number) => ({
  name, path, sessionCount: 1, createdAt: '2026-01-01T00:00:00Z',
  lastModified: new Date(Date.UTC(2026, 9, 27) - daysAgo * 86_400_000).toISOString(),
});

const stored = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE],
  readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const createWorkspace = vi.fn();
const updateWorkspace = vi.fn();
const deleteWorkspace = vi.fn();
const getGitState = vi.fn();
const writeText = vi.fn().mockResolvedValue(undefined);
const onClose = vi.fn();

function mount(request: Parameters<typeof WorkspaceDialog>[0]['request'], workspaces: Workspace[] = []) {
  hoisted.store = { workspaces, createWorkspace, updateWorkspace, deleteWorkspace, getGitState };
  return render(<WorkspaceDialog request={request} onClose={onClose} />);
}

const cli = () => screen.getByTestId('workspace-cli').textContent;
const submitButton = () => screen.getByRole('button', { name: /^(Create workspace|Save changes)$/ });

beforeEach(() => {
  vi.clearAllMocks();
  hoisted.projects = [project('ai-bridge', AI, 0), project('personel-website', SITE, 2), project('postkit', POSTKIT, 5)];
  hoisted.send.mockResolvedValue({ path: null });
  // Never answers unless a test wants it to: the answer would land outside act().
  getGitState.mockReturnValue(new Promise(() => {}));
  createWorkspace.mockResolvedValue({ ok: true, workspace: stored() });
  updateWorkspace.mockResolvedValue({ ok: true, workspace: stored() });
  deleteWorkspace.mockResolvedValue({ ok: true });
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
});
afterEach(cleanup);

describe('WorkspaceDialog: creating (board 2C)', () => {
  it('is a labelled modal dialog that starts in the name field', () => {
    mount({ mode: 'create', mainProject: AI });
    const dialog = screen.getByRole('dialog', { name: 'Create a workspace' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(screen.getByLabelText('Name')).toHaveFocus();
  });

  it('shows the main project with its badge and a path, and the one-sentence main-project rule', () => {
    mount({ mode: 'create', mainProject: AI });
    const list = screen.getByRole('group', { name: 'Projects' });
    expect(within(list).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(list).getByText(AI)).toBeInTheDocument();
    expect(within(list).getByText('Main project')).toBeInTheDocument();
    expect(screen.getByText(/The main project can't change later/)).toBeInTheDocument();
  });

  it('creates the workspace from the name, the main project and the added linked project', async () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '  AI Bridge and site  ' } });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /personel-website/ }));
    fireEvent.click(submitButton());

    await waitFor(() => expect(createWorkspace).toHaveBeenCalledTimes(1));
    expect(createWorkspace).toHaveBeenCalledWith({
      name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true,
    });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('offers only the known projects that are not in the workspace yet, and "Choose a folder…"', () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    const known = screen.getByRole('list', { name: 'Known projects' });
    expect(within(known).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(known).getByText('personel-website')).toBeInTheDocument();
    expect(within(known).getByText('postkit')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Choose a folder…' })).toBeInTheDocument();
  });

  it('adds the folder the host\'s folder dialog returns', async () => {
    hoisted.send.mockResolvedValue({ path: 'D:\\Elsewhere\\notes' });
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.any(Object)));
    expect(await screen.findByText('D:\\Elsewhere\\notes')).toBeInTheDocument();
    expect(cli()).toContain("--add-dir 'D:\\Elsewhere\\notes'");
  });

  it('does not offer to create until it has a name and a linked project, and says which is missing', () => {
    mount({ mode: 'create', mainProject: AI });
    expect(submitButton()).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    expect(submitButton()).toBeDisabled();
    expect(screen.getByText('Add at least one linked project.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /postkit/ }));
    expect(submitButton()).toBeEnabled();
  });

  it('shows the ACK\'s validation error in the dialog and stays open', async () => {
    createWorkspace.mockResolvedValue({ ok: false, error: 'Every path must be an existing folder.' });
    mount({ mode: 'create', mainProject: AI });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /postkit/ }));
    fireEvent.click(submitButton());
    expect(await screen.findByRole('alert')).toHaveTextContent('Every path must be an existing folder.');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says plainly that this version cannot manage workspaces when the backend has no handler', async () => {
    createWorkspace.mockResolvedValue({ ok: false, error: 'Unknown message type: CREATE_WORKSPACE', unsupported: true });
    mount({ mode: 'create', mainProject: AI });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /postkit/ }));
    fireEvent.click(submitButton());
    expect(await screen.findByRole('alert')).toHaveTextContent("This version of the app can't manage workspaces yet.");
  });

  it('lets the user pick which project is the main one, and the old main one becomes linked', async () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /personel-website/ }));
    const radios = screen.getAllByRole('radio');
    expect(radios).toHaveLength(2);
    expect(radios[0]).toBeChecked();
    fireEvent.click(radios[1]);
    expect(cli()).toBe(`Set-Location -LiteralPath '${SITE}'; $env:CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1; claude --add-dir '${AI}'; Remove-Item Env:CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD`);
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith(expect.objectContaining({ mainProject: SITE, linkedProjects: [AI] })));
  });

  it('removes a linked project, but the main project has no remove button', () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /personel-website/ }));
    expect(screen.queryByRole('button', { name: /Remove ai-bridge/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Remove personel-website from the workspace' }));
    expect(cli()).not.toContain('--add-dir');
  });

  it('starts from the most recent project when it was opened with none', async () => {
    mount({ mode: 'create', mainProject: null });
    expect(await screen.findByText(AI)).toBeInTheDocument();
  });

  it('shows each project\'s branch when the backend can say it', async () => {
    getGitState.mockImplementation(async (path: string) => (path === AI ? { branch: 'Ai-Bridge-UI-Refactor', changedFiles: 1 } : null));
    mount({ mode: 'create', mainProject: AI });
    expect(await screen.findByText('Ai-Bridge-UI-Refactor')).toBeInTheDocument();
  });
});

describe('WorkspaceDialog: the command line equivalent', () => {
  const withSite = () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /personel-website/ }));
  };

  it('is the PowerShell line for a Windows project, with the CLAUDE.md variable while the switch is on', () => {
    withSite();
    expect(cli()).toBe(`Set-Location -LiteralPath '${AI}'; $env:CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1; claude --add-dir '${SITE}'; Remove-Item Env:CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD`);
    expect(screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" })).toBeChecked();
  });

  it('drops the variable when the switch is turned off, and the create call carries the choice', async () => {
    withSite();
    fireEvent.click(screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" }));
    expect(cli()).toBe(`Set-Location -LiteralPath '${AI}'; claude --add-dir '${SITE}'`);
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'x' } });
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith(expect.objectContaining({ readLinkedClaudeMd: false })));
  });

  it('is the sh line for a POSIX project', () => {
    hoisted.projects = [project('app', '/home/me/app', 0), project('site', '/home/me/site', 1)];
    mount({ mode: 'create', mainProject: '/home/me/app' });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /site/ }));
    expect(cli()).toBe("cd '/home/me/app' && CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1 claude --add-dir '/home/me/site'");
  });

  it('can be folded away, and copied', async () => {
    withSite();
    const toggle = screen.getByRole('button', { name: 'Command line equivalent' });
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(cli()));
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeInTheDocument();
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('workspace-cli')).not.toBeInTheDocument();
  });
});

describe('WorkspaceDialog: editing', () => {
  it('shows the main project as fixed and the stored settings', () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored({ readLinkedClaudeMd: false })]);
    expect(screen.getByRole('dialog', { name: 'Edit workspace' })).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('AI Bridge and site');
    // No radio to move the main project, and no way to remove it.
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();
    expect(screen.getByText('Main project')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Remove ai-bridge/ })).not.toBeInTheDocument();
    expect(screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" })).not.toBeChecked();
    expect(cli()).toBe(`Set-Location -LiteralPath '${AI}'; claude --add-dir '${SITE}'`);
  });

  it('renames, changes the linked projects and the switch, without sending the main project', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Renamed' } });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /postkit/ }));
    fireEvent.click(screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" }));
    fireEvent.click(submitButton());
    await waitFor(() => expect(updateWorkspace).toHaveBeenCalledTimes(1));
    expect(updateWorkspace).toHaveBeenCalledWith({
      id: 'w1', name: 'Renamed', linkedProjects: [SITE, POSTKIT], readLinkedClaudeMd: false,
    });
    expect(createWorkspace).not.toHaveBeenCalled();
  });

  it('leaves the name out of the update when it did not change', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Remove personel-website from the workspace' }));
    // A workspace needs a linked project, so removing the only one blocks saving.
    expect(submitButton()).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    fireEvent.click(screen.getByRole('button', { name: /postkit/ }));
    fireEvent.click(submitButton());
    await waitFor(() => expect(updateWorkspace).toHaveBeenCalled());
    expect(updateWorkspace.mock.calls[0][0]).not.toHaveProperty('name');
    expect(updateWorkspace.mock.calls[0][0]).toMatchObject({ id: 'w1', linkedProjects: [POSTKIT] });
  });

  it('closes itself when the workspace is gone', () => {
    mount({ mode: 'edit', workspaceId: 'missing' }, [stored()]);
    expect(onClose).toHaveBeenCalled();
  });
});

describe('WorkspaceDialog: deleting', () => {
  it('asks in the dialog first, and keeping the workspace goes back to the form', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace' }));
    const confirmation = screen.getByRole('group', { name: 'Delete “AI Bridge and site”?' });
    expect(within(confirmation).getByText(/listed under ai-bridge again/)).toBeInTheDocument();
    expect(deleteWorkspace).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation).getByRole('button', { name: 'Keep it' }));
    expect(screen.queryByRole('group', { name: /Delete/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save changes' })).toBeInTheDocument();
  });

  it('deletes after the confirmation and closes', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace' }));
    fireEvent.click(within(screen.getByRole('group', { name: /Delete/ })).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(deleteWorkspace).toHaveBeenCalledWith('w1'));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('shows why it could not delete and goes back to the form', async () => {
    deleteWorkspace.mockResolvedValue({ ok: false, error: 'No such workspace' });
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace' }));
    fireEvent.click(within(screen.getByRole('group', { name: /Delete/ })).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('No such workspace');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('is not offered when creating', () => {
    mount({ mode: 'create', mainProject: AI });
    expect(screen.queryByRole('button', { name: 'Delete workspace' })).not.toBeInTheDocument();
  });
});

describe('WorkspaceDialog: keyboard', () => {
  const escape = () => act(() => { fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' }); });

  it('Escape closes the dialog', () => {
    mount({ mode: 'create', mainProject: AI });
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('Escape closes the open project list before the dialog', () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: /Add a project/ }));
    escape();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('Escape in the delete confirmation only leaves the confirmation', () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete workspace' }));
    escape();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole('group', { name: /Delete/ })).not.toBeInTheDocument();
  });

  it('the close button and Cancel close it too', () => {
    mount({ mode: 'create', mainProject: AI });
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
