import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/react';
import { PermissionBanner } from '../PermissionBanner';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';
import { buildProjects } from '@/workspaces/projectTags';
import type { ChatWorkspace } from '@/workspaces/types';

vi.mock('../../../contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ stop: vi.fn() }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:\\Projects\\ai-bridge' }) }));
vi.mock('../../../hooks/useOpenDiffReview', () => ({ useOpenDiffReview: () => vi.fn(async () => ({ kind: 'opened' })) }));
vi.mock('../../../hooks/useAutoOpenDiffReview', () => ({ useAutoOpenDiffReview: vi.fn() }));

const chat = vi.hoisted(() => ({ workspace: null as ChatWorkspace | null }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => chat.workspace }));

const AI = 'D:\\Projects\\ai-bridge';
const SITE = 'D:\\Projects\\personel-website';

const workspace = (): ChatWorkspace => ({
  workspace: { id: 'w1', name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true, createdAt: '', hidden: false },
  projects: buildProjects([AI, SITE]),
});

function permission(toolName: string, input: Record<string, unknown>): PendingPermission {
  return { controlRequestId: 'c1', toolName, toolUseId: 't1', input, riskLevel: 'high', description: '' };
}

function renderCard(p: PendingPermission) {
  render(<PermissionBanner permission={p} onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
}

beforeEach(() => {
  chat.workspace = workspace();
});
afterEach(cleanup);

describe('PermissionBanner in a workspace (board 2D)', () => {
  it('names the project a command runs in and shows the full command under the short one', () => {
    renderCard(permission('Bash', { command: `cd "${SITE}" && npm run build`, description: 'Builds the Astro site' }));
    const place = document.querySelector('[data-permission-place]') as HTMLElement;
    expect(within(place).getByText('npm run build')).toBeInTheDocument();
    expect(within(place).getByText('Runs in')).toBeInTheDocument();
    expect(within(place).getByText('personel-website').closest('[data-project-tag]')).toBeInTheDocument();
    expect(within(place).getByText(`Full command: cd "${SITE}" && npm run build`)).toBeInTheDocument();
  });

  it('a command with no cd runs in the main project, and has no second "full command" line', () => {
    renderCard(permission('Bash', { command: 'npm test' }));
    const place = document.querySelector('[data-permission-place]') as HTMLElement;
    expect(within(place).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(place).getByText('npm test')).toBeInTheDocument();
    expect(within(place).queryByText(/Full command/)).not.toBeInTheDocument();
  });

  it('shows the folder when a cd leaves every project of the workspace', () => {
    renderCard(permission('Bash', { command: 'cd "C:\\elsewhere" && dir' }));
    const place = document.querySelector('[data-permission-place]') as HTMLElement;
    expect(within(place).getByText('C:\\elsewhere')).toBeInTheDocument();
    expect(within(place).getByText('dir')).toBeInTheDocument();
  });

  it('names the project that holds the file for a file tool, and writes its folder relative to that project', () => {
    renderCard(permission('Edit', { file_path: `${SITE}\\src\\data\\projects.ts` }));
    const place = document.querySelector('[data-permission-place]') as HTMLElement;
    expect(within(place).getByText('File in')).toBeInTheDocument();
    expect(within(place).getByText('personel-website')).toBeInTheDocument();
    expect(screen.getByText('src/data/')).toBeInTheDocument();
  });

  it('keeps the card as it was outside a workspace', () => {
    chat.workspace = null;
    renderCard(permission('Bash', { command: `cd "${SITE}" && npm run build` }));
    expect(document.querySelector('[data-permission-place]')).toBeNull();
    expect(screen.getByText(`cd "${SITE}" && npm run build`)).toBeInTheDocument();
  });

  it('keeps the card as it was for a workspace of one project', () => {
    chat.workspace = { ...workspace(), projects: buildProjects([AI]) };
    renderCard(permission('Bash', { command: 'npm test' }));
    expect(document.querySelector('[data-permission-place]')).toBeNull();
  });
});
