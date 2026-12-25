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
const onClose = vi.fn();

function mount(request: Parameters<typeof WorkspaceDialog>[0]['request'], workspaces: Workspace[] = []) {
  hoisted.store = { workspaces, createWorkspace, updateWorkspace, deleteWorkspace, getGitState };
  return render(<WorkspaceDialog request={request} onClose={onClose} />);
}

const submitButton = () => screen.getByRole('button', { name: /^(Create environment|Save changes)$/ });
const mainField = () => screen.getByRole('group', { name: 'Main project' });
const linkedField = () => screen.getByRole('group', { name: 'Linked projects' });
const knownList = () => screen.getByRole('list', { name: 'Known projects' });
const nameIn = (list: HTMLElement) => within(list).getAllByRole('listitem').map((item) => item.querySelector('span')?.textContent);

const openMainChooser = () => fireEvent.click(within(mainField()).getByRole('button', { name: /^(Change|Choose the main project)/ }));
const openLinkedChooser = () => fireEvent.click(within(linkedField()).getByRole('button', { name: /Add a project/ }));
/** Picks [name] from the open chooser. */
const pick = (name: string) => fireEvent.click(within(knownList()).getByRole('button', { name: new RegExp(name) }));
const addLinked = (name: string) => {
  openLinkedChooser();
  pick(name);
};
const fillName = (value = 'x') => fireEvent.change(screen.getByLabelText('Name'), { target: { value } });

beforeEach(() => {
  vi.clearAllMocks();
  hoisted.projects = [project('ai-bridge', AI, 0), project('personel-website', SITE, 2), project('postkit', POSTKIT, 5)];
  hoisted.send.mockResolvedValue({ path: null });
  // Never answers unless a test wants it to: the answer would land outside act().
  getGitState.mockReturnValue(new Promise(() => {}));
  createWorkspace.mockResolvedValue({ ok: true, workspace: stored() });
  updateWorkspace.mockResolvedValue({ ok: true, workspace: stored() });
  deleteWorkspace.mockResolvedValue({ ok: true });
});
afterEach(cleanup);

describe('WorkspaceDialog: creating (board 2C)', () => {
  it('is a labelled modal dialog that starts in the name field', () => {
    mount({ mode: 'create', mainProject: AI });
    const dialog = screen.getByRole('dialog', { name: 'New environment' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(screen.getByLabelText('Name')).toHaveFocus();
  });

  it('has no command line equivalent', () => {
    mount({ mode: 'create', mainProject: AI });
    addLinked('personel-website');
    expect(screen.queryByText('Command line equivalent')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Copy' })).not.toBeInTheDocument();
    expect(screen.queryByTestId('workspace-cli')).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent('--add-dir');
  });

  it('shows the main project in a field of its own, with the main-project rule right under the label', () => {
    mount({ mode: 'create', mainProject: AI });
    const main = mainField();
    expect(within(main).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(main).getByText(AI)).toBeInTheDocument();
    const rule = within(main).getByText(/The main project can't change later/);
    expect(rule).toBeInTheDocument();
    // The rule comes before the project row, next to the choice it explains.
    expect(rule.compareDocumentPosition(within(main).getByText(AI)) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(main).getByRole('button', { name: 'Change' })).toBeInTheDocument();
    // No per-row radio or "Main project" / "linked" word any more: the two labels say it.
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();
    expect(screen.queryByText('linked')).not.toBeInTheDocument();
    expect(screen.getAllByText('Main project')).toHaveLength(1);
  });

  it('lists the linked projects in the field below, which starts with just "Add a project"', () => {
    mount({ mode: 'create', mainProject: AI });
    const linked = linkedField();
    expect(within(linked).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(linked).getByRole('button', { name: /Add a project/ })).toBeInTheDocument();
    addLinked('personel-website');
    expect(within(linkedField()).getByText('personel-website')).toBeInTheDocument();
    expect(within(linkedField()).getByText(SITE)).toBeInTheDocument();
    expect(within(mainField()).queryByText('personel-website')).not.toBeInTheDocument();
  });

  it('creates the workspace from the name, the main project and the added linked project', async () => {
    mount({ mode: 'create', mainProject: AI });
    fillName('  AI Bridge and site  ');
    addLinked('personel-website');
    fireEvent.click(submitButton());

    await waitFor(() => expect(createWorkspace).toHaveBeenCalledTimes(1));
    expect(createWorkspace).toHaveBeenCalledWith({
      name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true,
    });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('keeps the keyboard in the dialog when what was pressed goes away', async () => {
    hoisted.send.mockResolvedValue({ path: 'D:\\Elsewhere\\notes' });
    mount({ mode: 'create', mainProject: null });
    /** A press with the keyboard: the button has the focus, and goes away with what it did. */
    const press = (button: HTMLElement) => { button.focus(); fireEvent.click(button); };
    const choice = (name: string) => within(knownList()).getByRole('button', { name: new RegExp(name) });

    press(within(mainField()).getByRole('button', { name: /^Choose the main project/ }));
    press(choice('postkit'));
    expect(within(mainField()).getByRole('button', { name: 'Change' })).toHaveFocus();

    const add = () => within(linkedField()).getByRole('button', { name: /Add a project/ });
    press(add());
    press(choice('personel-website'));
    expect(add()).toHaveFocus();
    press(add());
    press(screen.getByRole('button', { name: 'Choose a folder…' }));
    await within(linkedField()).findByText('D:\\Elsewhere\\notes');
    expect(add()).toHaveFocus();
    press(screen.getByRole('button', { name: /Remove notes/ }));
    expect(add()).toHaveFocus();

    // Escape closes the list alone, and its button has the keyboard.
    press(add());
    choice('ai-bridge').focus();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
    expect(add()).toHaveFocus();
  });

  it('offers only the known projects that are not in the workspace yet, and "Choose a folder…"', () => {
    mount({ mode: 'create', mainProject: AI });
    openLinkedChooser();
    const known = knownList();
    expect(within(known).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(known).getByText('personel-website')).toBeInTheDocument();
    expect(within(known).getByText('postkit')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Choose a folder…' })).toBeInTheDocument();
  });

  it('adds the folder the host\'s folder dialog returns as a linked project', async () => {
    hoisted.send.mockResolvedValue({ path: 'D:\\Elsewhere\\notes' });
    mount({ mode: 'create', mainProject: AI });
    openLinkedChooser();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.any(Object)));
    expect(await within(linkedField()).findByText('D:\\Elsewhere\\notes')).toBeInTheDocument();
    expect(within(mainField()).queryByText('D:\\Elsewhere\\notes')).not.toBeInTheDocument();
  });

  it('shows the ACK\'s validation error in the dialog and stays open', async () => {
    createWorkspace.mockResolvedValue({ ok: false, error: 'Every path must be an existing folder.' });
    mount({ mode: 'create', mainProject: AI });
    fillName();
    addLinked('postkit');
    fireEvent.click(submitButton());
    expect(await screen.findByRole('alert')).toHaveTextContent('Every path must be an existing folder.');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says plainly that this version cannot manage workspaces when the backend has no handler', async () => {
    createWorkspace.mockResolvedValue({ ok: false, error: 'Unknown message type: CREATE_WORKSPACE', unsupported: true });
    mount({ mode: 'create', mainProject: AI });
    fillName();
    addLinked('postkit');
    fireEvent.click(submitButton());
    expect(await screen.findByRole('alert')).toHaveTextContent("This version of the app can't manage environments yet.");
  });

  it('removes a linked project, but the main project has no remove button', () => {
    mount({ mode: 'create', mainProject: AI });
    addLinked('personel-website');
    expect(screen.queryByRole('button', { name: /Remove ai-bridge/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Remove personel-website from the environment' }));
    expect(within(linkedField()).queryByText('personel-website')).not.toBeInTheDocument();
  });

  it('shows each project\'s branch when the backend can say it', async () => {
    getGitState.mockImplementation(async (path: string) => (path === AI ? { branch: 'Ai-Bridge-UI-Refactor', changedFiles: 1 } : null));
    mount({ mode: 'create', mainProject: AI });
    expect(await within(mainField()).findByText('Ai-Bridge-UI-Refactor')).toBeInTheDocument();
  });
});

describe('WorkspaceDialog: the main project starts from the request, never from a guess', () => {
  it('starts with the project it was opened from', () => {
    mount({ mode: 'create', mainProject: POSTKIT });
    expect(within(mainField()).getByText('postkit')).toBeInTheDocument();
    expect(within(mainField()).getByText(POSTKIT)).toBeInTheDocument();
    expect(within(mainField()).queryByText('ai-bridge')).not.toBeInTheDocument();
  });

  it('stays empty when it was opened with none, though a known project was used more recently', () => {
    mount({ mode: 'create', mainProject: null });
    const main = mainField();
    // The old behaviour took the most recently used project (ai-bridge) here.
    expect(within(main).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(main).queryByText(AI)).not.toBeInTheDocument();
    expect(within(main).queryByRole('button', { name: 'Change' })).not.toBeInTheDocument();
    expect(within(main).getByRole('button', { name: /Choose the main project/ })).toBeInTheDocument();
    expect(screen.getByText('0 projects')).toBeInTheDocument();
  });

  it('does not take a main project from the known projects when they arrive late', () => {
    hoisted.projects = [];
    const view = mount({ mode: 'create', mainProject: null });
    hoisted.projects = [project('ai-bridge', AI, 0)];
    view.rerender(<WorkspaceDialog request={{ mode: 'create', mainProject: null }} onClose={onClose} />);
    expect(within(mainField()).queryByText('ai-bridge')).not.toBeInTheDocument();
  });
});

describe('WorkspaceDialog: choosing and changing the main project', () => {
  it('chooses it from the known projects, most recent first', () => {
    mount({ mode: 'create', mainProject: null });
    openMainChooser();
    expect(nameIn(knownList())).toEqual(['ai-bridge', 'personel-website', 'postkit']);
    expect(screen.getByRole('button', { name: 'Choose a folder…' })).toBeInTheDocument();

    pick('postkit');
    const main = mainField();
    expect(within(main).getByText('postkit')).toBeInTheDocument();
    expect(within(main).getByText(POSTKIT)).toBeInTheDocument();
    // The chooser closes, and the choice can be changed now.
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
    expect(within(main).getByRole('button', { name: 'Change' })).toBeInTheDocument();
    expect(within(main).queryByRole('button', { name: /Choose the main project/ })).not.toBeInTheDocument();
  });

  it('takes the folder the host\'s folder dialog returns as the main project', async () => {
    hoisted.send.mockResolvedValue({ path: 'D:\\Elsewhere\\notes' });
    mount({ mode: 'create', mainProject: null });
    openMainChooser();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    await waitFor(() => expect(hoisted.send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.any(Object)));
    expect(await within(mainField()).findByText('D:\\Elsewhere\\notes')).toBeInTheDocument();
    expect(within(linkedField()).queryByText('D:\\Elsewhere\\notes')).not.toBeInTheDocument();
  });

  it('creates with the chosen main project', async () => {
    mount({ mode: 'create', mainProject: null });
    fillName();
    openMainChooser();
    pick('postkit');
    addLinked('personel-website');
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith({
      name: 'x', mainProject: POSTKIT, linkedProjects: [SITE], readLinkedClaudeMd: true,
    }));
  });

  it('changes it, and the old main project is replaced, not moved into the linked projects', async () => {
    mount({ mode: 'create', mainProject: AI });
    openMainChooser();
    // The current main project is not offered again.
    expect(nameIn(knownList())).toEqual(['personel-website', 'postkit']);
    pick('postkit');

    expect(within(mainField()).getByText('postkit')).toBeInTheDocument();
    expect(within(mainField()).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(within(linkedField()).queryByText('ai-bridge')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Remove ai-bridge/ })).not.toBeInTheDocument();

    fillName();
    addLinked('personel-website');
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith(expect.objectContaining({ mainProject: POSTKIT, linkedProjects: [SITE] })));
  });

  it('a linked project that becomes the main one leaves the linked projects', async () => {
    mount({ mode: 'create', mainProject: AI });
    addLinked('personel-website');
    addLinked('postkit');
    openMainChooser();
    // Linked projects are offered, since any of them may become the main one.
    expect(nameIn(knownList())).toEqual(['personel-website', 'postkit']);
    pick('personel-website');

    expect(within(mainField()).getByText('personel-website')).toBeInTheDocument();
    const linked = linkedField();
    expect(within(linked).queryByText('personel-website')).not.toBeInTheDocument();
    expect(within(linked).getByText('postkit')).toBeInTheDocument();
    expect(within(linked).queryByText('ai-bridge')).not.toBeInTheDocument();

    fillName();
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith(expect.objectContaining({ mainProject: SITE, linkedProjects: [POSTKIT] })));
  });

  it('a folder that is linked already becomes the main project and leaves the linked ones', async () => {
    hoisted.send.mockResolvedValue({ path: SITE });
    mount({ mode: 'create', mainProject: AI });
    addLinked('personel-website');
    openMainChooser();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder…' }));
    await waitFor(() => expect(within(linkedField()).queryByText('personel-website')).not.toBeInTheDocument());
    expect(within(mainField()).getByText('personel-website')).toBeInTheDocument();
  });

  it('keeps one chooser open at a time', () => {
    mount({ mode: 'create', mainProject: AI });
    openMainChooser();
    expect(screen.getAllByRole('list', { name: 'Known projects' })).toHaveLength(1);
    expect(within(mainField()).getByRole('list', { name: 'Known projects' })).toBeInTheDocument();
    openLinkedChooser();
    expect(screen.getAllByRole('list', { name: 'Known projects' })).toHaveLength(1);
    expect(within(linkedField()).getByRole('list', { name: 'Known projects' })).toBeInTheDocument();
    expect(within(mainField()).getByRole('button', { name: 'Change' })).toHaveAttribute('aria-expanded', 'false');
  });

  it('folds the chooser away when the button that opened it is pressed again', () => {
    mount({ mode: 'create', mainProject: null });
    openMainChooser();
    expect(within(mainField()).getByRole('button', { name: /Choose the main project/ })).toHaveAttribute('aria-expanded', 'true');
    openMainChooser();
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
  });
});

describe('WorkspaceDialog: what is still missing', () => {
  it('does not offer to create until it has a name, a main project and a linked project, and says which is missing', () => {
    mount({ mode: 'create', mainProject: null });
    expect(submitButton()).toBeDisabled();

    fillName();
    expect(submitButton()).toBeDisabled();
    expect(screen.getByText('Choose the main project.')).toBeInTheDocument();
    expect(submitButton()).toHaveAttribute('title', 'Choose the main project.');

    openMainChooser();
    pick('ai-bridge');
    expect(submitButton()).toBeDisabled();
    expect(screen.getByText('Add at least one linked project.')).toBeInTheDocument();
    expect(screen.queryByText('Choose the main project.')).not.toBeInTheDocument();

    addLinked('postkit');
    expect(submitButton()).toBeEnabled();
  });

  it('asks for the name first, then the main project', () => {
    mount({ mode: 'create', mainProject: null });
    // Without a name the footer keeps its summary: only the disabled button says why.
    expect(submitButton()).toHaveAttribute('title', 'Give the environment a name.');
    fillName();
    expect(submitButton()).toHaveAttribute('title', 'Choose the main project.');
  });

  it('cannot submit without a main project, even with a name and a linked project', () => {
    mount({ mode: 'create', mainProject: null });
    fillName();
    addLinked('postkit');
    expect(submitButton()).toBeDisabled();
    fireEvent.submit(submitButton().closest('form') as HTMLFormElement);
    expect(createWorkspace).not.toHaveBeenCalled();
  });
});

describe('WorkspaceDialog: the CLAUDE.md switch', () => {
  it('is on by default, and the create call carries the choice when it is turned off', async () => {
    mount({ mode: 'create', mainProject: AI });
    const toggle = screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" });
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    fillName();
    addLinked('personel-website');
    fireEvent.click(submitButton());
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith(expect.objectContaining({ readLinkedClaudeMd: false })));
  });
});

describe('WorkspaceDialog: editing', () => {
  it('shows the main project as fixed and the stored settings', () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored({ readLinkedClaudeMd: false })]);
    expect(screen.getByRole('dialog', { name: 'Edit environment' })).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('AI Bridge and site');
    // The main project is shown and read-only: no way to change or remove it, and nothing to choose.
    const main = mainField();
    expect(within(main).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(main).getByText(AI)).toBeInTheDocument();
    expect(within(main).queryByRole('button')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Change' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Choose the main project/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('radio')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Remove ai-bridge/ })).not.toBeInTheDocument();
    // The linked project is in the field below, with a remove button.
    expect(within(linkedField()).getByText('personel-website')).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: "Also read the linked projects' CLAUDE.md files" })).not.toBeChecked();
    expect(screen.queryByText('Command line equivalent')).not.toBeInTheDocument();
  });

  it('does not offer the main project among the projects to link', () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    openLinkedChooser();
    expect(nameIn(knownList())).toEqual(['postkit']);
  });

  it('renames, changes the linked projects and the switch, without sending the main project', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Renamed' } });
    addLinked('postkit');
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
    fireEvent.click(screen.getByRole('button', { name: 'Remove personel-website from the environment' }));
    // An environment that exists may come down to one folder; only a new one is made for several.
    expect(submitButton()).toBeEnabled();
    addLinked('postkit');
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
    fireEvent.click(screen.getByRole('button', { name: 'Delete environment' }));
    const confirmation = screen.getByRole('group', { name: 'Delete “AI Bridge and site”?' });
    expect(within(confirmation).getByText(/listed under ai-bridge again/)).toBeInTheDocument();
    expect(deleteWorkspace).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation).getByRole('button', { name: 'Keep it' }));
    expect(screen.queryByRole('group', { name: /Delete/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Delete environment' })).toHaveFocus();
    expect(screen.getByRole('button', { name: 'Save changes' })).toBeInTheDocument();
  });

  it('deletes after the confirmation and closes', async () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete environment' }));
    fireEvent.click(within(screen.getByRole('group', { name: /Delete/ })).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(deleteWorkspace).toHaveBeenCalledWith('w1'));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('shows why it could not delete and goes back to the form', async () => {
    deleteWorkspace.mockResolvedValue({ ok: false, error: 'No such workspace' });
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete environment' }));
    fireEvent.click(within(screen.getByRole('group', { name: /Delete/ })).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('No such workspace');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('is not offered when creating', () => {
    mount({ mode: 'create', mainProject: AI });
    expect(screen.queryByRole('button', { name: 'Delete environment' })).not.toBeInTheDocument();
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
    openLinkedChooser();
    escape();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('Escape closes the main project chooser before the dialog too', () => {
    mount({ mode: 'create', mainProject: null });
    openMainChooser();
    escape();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole('list', { name: 'Known projects' })).not.toBeInTheDocument();
    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('Escape in the delete confirmation only leaves the confirmation', () => {
    mount({ mode: 'edit', workspaceId: 'w1' }, [stored()]);
    fireEvent.click(screen.getByRole('button', { name: 'Delete environment' }));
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
