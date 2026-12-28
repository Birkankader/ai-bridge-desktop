import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { AppShellContext, type AppShellValue } from '@/components/AppShell/AppShellContext';
import type { ProjectsList } from '@/hooks/useProjectsList';
import type { ChatWorkspace } from '@/workspaces/types';
import { buildProjects } from '@/workspaces/projectTags';

const hoisted = vi.hoisted(() => ({
  chat: null as ChatWorkspace | null,
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSession: { title: 'Update the site card' }, currentSessionId: 's1' }),
}));
vi.mock('@/contexts/WorkingDirContext', () => {
  const ctx = { workingDirectory: 'D:\\Projects\\ai-bridge' };
  return { useWorkingDirOrNull: () => ctx, useWorkingDir: () => ctx };
});
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => hoisted.chat }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false }) }));
vi.mock('../SessionHeader/CommandsButton', () => ({ CommandsButton: () => <span /> }));
vi.mock('../SessionHeader/MoreMenu', () => ({ MoreMenu: () => <span /> }));
vi.mock('../SessionHeader/TaskBoardButton', () => ({ TaskBoardButton: () => <span /> }));

import { ShellHeader } from '../SessionHeader/ShellHeader';

const projects: ProjectsList = {
  projects: [], setProjects: vi.fn(), homeDir: null, userName: null, favoritePaths: [], setFavoritePaths: vi.fn(),
  projectMeta: [], setProjectMeta: vi.fn(), isLoading: false, loadFailed: false,
};
const shell: AppShellValue = {
  railVisible: true, narrow: false, toggleRail: vi.fn(), showRail: vi.fn(), hideRail: vi.fn(), railId: 'rail', projects,
};

const workspace = (hidden = false): ChatWorkspace => ({
  workspace: {
    id: 'w1', name: 'AI Bridge and site', mainProject: 'D:\\Projects\\ai-bridge', linkedProjects: ['D:\\Projects\\personel-website'],
    readLinkedClaudeMd: true, createdAt: '', hidden,
  },
  projects: buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website']),
});

const renderHeader = () => render(<MemoryRouter><AppShellContext.Provider value={shell}><ShellHeader /></AppShellContext.Provider></MemoryRouter>);

beforeEach(() => {
  hoisted.chat = null;
});
afterEach(cleanup);

describe('ShellHeader in a workspace (board 2D)', () => {
  it('shows the workspace chip, named for assistive technology too, in place of the project chip', () => {
    hoisted.chat = workspace();
    renderHeader();
    const chip = document.querySelector('[data-workspace-chip]') as HTMLElement;
    expect(chip).toHaveTextContent('AI Bridge and site');
    expect(chip).toHaveAttribute('title', 'ai-bridge, personel-website');
    expect(chip.querySelector('.sr-only')).toHaveTextContent('Environment:');
    expect(chip.querySelector('svg')).not.toBeNull();
    expect(screen.queryByText('ai-bridge')).not.toBeInTheDocument();
  });

  it('does not show a chip for the hidden workspace a link made: it is not one the user named', () => {
    hoisted.chat = workspace(true);
    renderHeader();
    expect(document.querySelector('[data-workspace-chip]')).toBeNull();
    expect(screen.getByText('ai-bridge')).toBeInTheDocument();
  });

  it('keeps the project chip outside a workspace', () => {
    renderHeader();
    expect(document.querySelector('[data-workspace-chip]')).toBeNull();
    expect(screen.getByText('ai-bridge')).toBeInTheDocument();
  });
});
