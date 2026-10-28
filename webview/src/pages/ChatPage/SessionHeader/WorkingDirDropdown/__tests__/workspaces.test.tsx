import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { useState } from 'react';
import { cleanup, render, screen, fireEvent, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { WorkingDirMenu } from '../WorkingDirMenu';
import { WorkingDirToggle } from '../WorkingDirToggle';
import { classifyWorkingDirs, type WorkingDirEntry } from '../classifyWorkingDirs';
import { WorkspacePickerSection } from '@/components/Workspaces/WorkspacePickerSection';
import { toChatWorkspace, visibleWorkspaces } from '@/workspaces/workspaceModel';
import type { Workspace } from '@/workspaces/types';

const store = vi.hoisted(() => ({ value: null as null | Record<string, unknown> }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => store.value }));

const REPO = '/repo';
const entry = (path: string, sessionCount = 1): WorkingDirEntry => ({
  name: path.split('/').pop() || path, path, sessionCount, lastModified: new Date(0).toISOString(),
});
const ws = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'AI Bridge and site', mainProject: REPO, linkedProjects: ['/work/site'],
  readLinkedClaudeMd: true, createdAt: '', hidden: false, ...over,
});

const openCreateDialog = vi.fn();
function provide(workspaces: Workspace[], status = 'ready') {
  store.value = { status, workspaces, visible: visibleWorkspaces(workspaces), windowWorkspace: null, openCreateDialog, openEditDialog: vi.fn() };
}

/** The menu with its search field kept, as the dropdown keeps it. */
function Picker(props: { entries: WorkingDirEntry[]; showIncludeNested?: boolean; onNavigate: () => void }) {
  const [query, setQuery] = useState('');
  return (
    <WorkingDirMenu
      classified={classifyWorkingDirs(props.entries, REPO)}
      currentPath={REPO}
      selectedPath={REPO}
      isLoading={false}
      isRefreshing={false}
      onRefresh={vi.fn()}
      includeNested={false}
      onToggleIncludeNested={vi.fn()}
      onNavigate={props.onNavigate}
      onAddWorkingDir={vi.fn()}
      workspaceSection={<WorkspacePickerSection onNavigate={props.onNavigate} query={query} />}
      query={query}
      onQueryChange={setQuery}
      showIncludeNested={props.showIncludeNested}
    />
  );
}

function renderPicker(entries: WorkingDirEntry[], showIncludeNested?: boolean) {
  render(
    <MemoryRouter>
      <Picker entries={entries} showIncludeNested={showIncludeNested} onNavigate={vi.fn()} />
    </MemoryRouter>,
  );
}

function renderMenu(withSection: boolean) {
  const onNavigate = vi.fn();
  render(
    <MemoryRouter>
      <WorkingDirMenu
        classified={classifyWorkingDirs([entry(REPO, 10), entry('/repo/webview', 3)], REPO)}
        currentPath={REPO}
        selectedPath={REPO}
        isLoading={false}
        isRefreshing={false}
        onRefresh={vi.fn()}
        includeNested={false}
        onToggleIncludeNested={vi.fn()}
        onNavigate={onNavigate}
        onAddWorkingDir={vi.fn()}
        workspaceSection={withSection ? <WorkspacePickerSection onNavigate={onNavigate} /> : undefined}
      />
    </MemoryRouter>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  store.value = null;
});
afterEach(cleanup);

describe('the project picker with workspaces (board 2G)', () => {
  it('puts the workspaces above the project tree', () => {
    provide([ws()]);
    renderMenu(true);
    const menu = screen.getByRole('menu');
    const text = menu.textContent ?? '';
    expect(text.indexOf('AI Bridge and site')).toBeGreaterThan(-1);
    expect(text.indexOf('AI Bridge and site')).toBeLessThan(text.indexOf('webview'));
    expect(screen.getByRole('button', { name: 'New workspace' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'New workspace' }));
    expect(openCreateDialog).toHaveBeenCalled();
  });

  it('is only the project tree when there are no workspaces to offer', () => {
    provide([], 'unavailable');
    renderMenu(true);
    expect(screen.queryByRole('region', { name: 'Workspaces' })).not.toBeInTheDocument();
    expect(screen.getByText('webview')).toBeInTheDocument();
  });

  it('is only the project tree without the section', () => {
    renderMenu(false);
    expect(screen.queryByRole('region', { name: 'Workspaces' })).not.toBeInTheDocument();
  });
});

describe('the picker\'s search, membership line and note (board 2G)', () => {
  const entries = [entry(REPO, 10), entry('/repo/webview', 3), entry('/repo/docs', 0)];
  const site = ws({ id: 'w2', name: 'Site and postkit', mainProject: '/work/site', linkedProjects: [REPO] });

  it('offers a search field for workspaces and projects', () => {
    provide([ws()]);
    renderPicker(entries);
    expect(screen.getByRole('searchbox', { name: 'Search workspaces or projects' })).toBeInTheDocument();
  });

  it('keeps the search field away where the backend knows no workspaces', () => {
    provide([], 'unavailable');
    renderPicker(entries);
    expect(screen.queryByRole('searchbox')).not.toBeInTheDocument();
  });

  it('filters the workspaces and the projects by what is typed', () => {
    provide([ws(), site]);
    renderPicker(entries);
    const search = screen.getByRole('searchbox');

    fireEvent.change(search, { target: { value: 'postkit' } });
    expect(screen.getByText('Site and postkit')).toBeInTheDocument();
    expect(screen.queryByText('AI Bridge and site')).not.toBeInTheDocument();

    // A project name finds the project row, and the workspaces that span a project of that name.
    fireEvent.change(search, { target: { value: 'webv' } });
    expect(screen.getByText('webview')).toBeInTheDocument();
    expect(screen.queryByText('AI Bridge and site')).not.toBeInTheDocument();
    expect(screen.queryByText('Site and postkit')).not.toBeInTheDocument();
    expect(screen.queryByText('docs')).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: '' } });
    expect(screen.getByText('AI Bridge and site')).toBeInTheDocument();
    expect(screen.getByText('docs')).toBeInTheDocument();
  });

  it('says so when nothing matches', () => {
    provide([ws()]);
    renderPicker(entries);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'zzzz' } });
    expect(screen.getByRole('status')).toHaveTextContent('No workspace or project matches.');
    expect(screen.queryByText('webview')).not.toBeInTheDocument();
  });

  it('writes under a project which workspaces it is in, and how many chats it has', () => {
    provide([ws(), site]);
    renderPicker(entries);
    // REPO is the main project of one and linked in the other; it has 10 chats.
    expect(screen.getByText('Workspaces: AI Bridge and site, Site and postkit, 10 chats')).toBeInTheDocument();
  });

  it('uses the singular for one workspace, and only the names when the project has no chats', () => {
    provide([ws({ mainProject: '/repo/docs', linkedProjects: [] })]);
    renderPicker(entries);
    expect(screen.getByText('Workspace: AI Bridge and site')).toBeInTheDocument();
    expect(screen.queryByText(/\d+ chats?/)).not.toBeInTheDocument();
  });

  it('writes nothing under a project that is in no workspace, and none for a hidden workspace', () => {
    provide([ws({ id: 'h', name: 'Hidden link', hidden: true, mainProject: '/repo/webview', linkedProjects: [] })]);
    renderPicker(entries);
    expect(screen.queryByText(/Workspaces?: /)).not.toBeInTheDocument();
  });

  it('ends with the note that a project can be in several workspaces', () => {
    provide([ws()]);
    renderPicker(entries);
    expect(screen.getByRole('menu')).toHaveTextContent('A project can be in several workspaces.');
  });

  it('leaves out the note where there are no workspaces to offer', () => {
    provide([], 'unavailable');
    renderPicker(entries);
    expect(screen.queryByText(/A project can be in several workspaces/)).not.toBeInTheDocument();
  });

  it('offers the nested-folders switch in a project window and leaves it out in a workspace window', () => {
    provide([ws()]);
    renderPicker(entries);
    expect(screen.getByRole('switch', { name: 'Include nested' })).toBeInTheDocument();
    cleanup();
    renderPicker(entries, false);
    expect(screen.queryByRole('switch')).not.toBeInTheDocument();
    // The refresh button stays.
    expect(within(screen.getByRole('menu')).getByRole('button', { name: /refresh/i })).toBeInTheDocument();
  });
});

describe('the rail\'s switcher shows the workspace (board 2D)', () => {
  const toggle = (workspace: ReturnType<typeof toChatWorkspace> | null) =>
    render(
      <WorkingDirToggle
        variant="rail"
        isOpen={false}
        disabled={false}
        title="Switch project"
        onClick={vi.fn()}
        label="ai-bridge"
        hint="/repo"
        workspace={workspace}
      />,
    );

  it('shows the glyph, the workspace\'s name and its projects as tags in place of the project', () => {
    toggle(toChatWorkspace(ws()));
    const button = screen.getByRole('button', { name: 'Workspace: AI Bridge and site. Change' });
    expect(button).toHaveTextContent('AI Bridge and site');
    expect(button.querySelector('[data-project-tag="repo"]')).not.toBeNull();
    expect(button.querySelector('[data-project-tag="site"]')).not.toBeNull();
    expect(button.querySelector('svg')).not.toBeNull();
    expect(button).toHaveAttribute('aria-haspopup', 'menu');
    expect(button).not.toHaveTextContent('/repo');
  });

  it('is the project\'s name and path without a workspace', () => {
    toggle(null);
    const button = screen.getByRole('button');
    expect(button).toHaveTextContent('ai-bridge');
    expect(button).toHaveTextContent('/repo');
    expect(button.querySelector('[data-project-tag]')).toBeNull();
  });
});
