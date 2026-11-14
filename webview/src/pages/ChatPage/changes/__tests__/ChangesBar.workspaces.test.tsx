import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { openPanel, resetPanelLayout } from '../../panels/panelState';
import { ChangesBar } from '../ChangesBar';
import type { SessionFileChange } from '../sessionChanges';
import { buildProjects } from '@/workspaces/projectTags';
import type { ChatWorkspace } from '@/workspaces/types';

const sheet = vi.hoisted(() => ({ openProposal: vi.fn(), openSessionChanges: vi.fn(), close: vi.fn() }));
vi.mock('@/components/ReviewSheet', () => ({ useReviewSheet: () => sheet }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:\\Projects\\ai-bridge' }) }));

const chat = vi.hoisted(() => ({ workspace: null as ChatWorkspace | null }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => chat.workspace }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  chat.workspace = null;
  resetPanelLayout();
});

const workspace = (): ChatWorkspace => ({
  workspace: {
    id: 'w1', name: 'AI Bridge and site', mainProject: 'D:\\Projects\\ai-bridge', linkedProjects: ['D:\\Projects\\personel-website'],
    readLinkedClaudeMd: true, createdAt: '', hidden: false,
  },
  projects: buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website']),
});

const change = (path: string, added: number, removed: number, id: string): SessionFileChange => ({
  path, added, removed, toolUseIds: [id], status: 'applied',
});
const readme = change('D:\\Projects\\ai-bridge\\README.md', 2, 0, 't1');
const projectsTs = change('D:\\Projects\\personel-website\\src\\data\\projects.ts', 3, 3, 't2');
const other = change('D:\\Projects\\ai-bridge\\CHANGELOG.md', 1, 0, 't3');

describe('ChangesBar in a workspace (board 2D)', () => {
  it('reads "N files changed in M projects" when the changes reach more than one project, with a tag for each', () => {
    chat.workspace = workspace();
    render(<ChangesBar changes={[readme, projectsTs]} />);
    expect(screen.getByText('2 files changed in 2 projects')).toBeInTheDocument();
    expect(screen.getByText('ai-bridge').closest('[data-project-tag]')).toBeInTheDocument();
    expect(screen.getByText('personel-website').closest('[data-project-tag]')).toBeInTheDocument();
  });

  it('is unchanged when everything is in one project, even in a workspace', () => {
    chat.workspace = workspace();
    render(<ChangesBar changes={[readme, other]} />);
    expect(screen.getByText('2 files changed')).toBeInTheDocument();
    expect(document.querySelector('[data-project-tag]')).toBeNull();
  });

  it('is unchanged outside a workspace', () => {
    render(<ChangesBar changes={[readme, projectsTs]} />);
    expect(screen.getByText('2 files changed')).toBeInTheDocument();
  });

  it('does not count a rejected edit as a project\'s change', () => {
    chat.workspace = workspace();
    render(<ChangesBar changes={[readme, { ...projectsTs, status: 'rejected' }]} />);
    expect(screen.getByText('1 file changed')).toBeInTheDocument();
  });

  it('lists each file under its project, paths written relative to that project', () => {
    chat.workspace = workspace();
    render(<ChangesBar changes={[readme, projectsTs]} />);
    fireEvent.click(screen.getByRole('button', { name: /2 files changed in 2 projects/ }));
    const row = screen.getByRole('button', { name: /projects\.ts/ });
    expect(row).toHaveTextContent('personel-website');
    expect(row).toHaveTextContent('src/data');
    expect(row).not.toHaveTextContent('D:');
  });

  it('opens the Changes tab on every file with Review, as in a single project', () => {
    chat.workspace = workspace();
    render(<ChangesBar changes={[readme, projectsTs]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Review the changes in this conversation' }));
    expect(openPanel()).toBe('changes');
    expect(sheet.openSessionChanges).not.toHaveBeenCalled();
  });
});
