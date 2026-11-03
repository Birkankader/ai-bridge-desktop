import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { gitDiffSides, MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  request: vi.fn(),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: bridge.send }) }));
vi.mock('@/api/bridge/BridgeClient', () => ({ getBridgeClient: () => ({ request: bridge.request, subscribe: () => () => undefined }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSessionId: 'session-1' }) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => null }));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window' }));

import { useGitTreeMoved } from '@/components/ReviewSheet/useGitStatus';
import { GitPanel, splitGitFiles } from '../GitPanel';
import { setPanelOpen } from '../panelState';

const file = (path: string, index: string, worktree: string, kind: 'changed' | 'untracked' | 'unmerged' = 'changed') =>
  ({ path, origPath: null, index, worktree, kind });

const status = {
  status: 'ok',
  repository: true,
  root: '/repo',
  branch: 'main',
  detached: false,
  upstream: 'origin/main',
  ahead: 2,
  behind: 0,
  files: [file('staged.ts', 'M', '.'), file('both.ts', 'M', 'M'), file('new.ts', '.', '?', 'untracked')],
};

beforeEach(() => {
  bridge.send.mockReset().mockResolvedValue({ status: 'ok' });
  bridge.request.mockReset().mockImplementation(async (type: string) => {
    if (type === MessageType.GET_GIT_STATUS) return status;
    return { status: 'ok', diff: '' };
  });
});

afterEach(() => {
  act(() => setPanelOpen('git', false));
});

async function openPanel() {
  render(<GitPanel />);
  act(() => setPanelOpen('git', true));
  await screen.findByRole('textbox', { name: 'Commit message' });
}

describe('splitGitFiles', () => {
  it('lists a file changed on both sides in both lists', () => {
    const { staged, unstaged } = splitGitFiles(status.files as never);

    expect(staged.map((entry) => entry.path)).toEqual(['staged.ts', 'both.ts']);
    expect(unstaged.map((entry) => entry.path)).toEqual(['both.ts', 'new.ts']);
  });

  it('never calls an unmerged file staged', () => {
    const { staged, unstaged } = splitGitFiles([file('c.ts', 'U', 'U', 'unmerged')]);

    expect(staged).toEqual([]);
    expect(unstaged).toHaveLength(1);
  });

  it('asks for the diff of the sides a file has', () => {
    expect(gitDiffSides(file('a', 'M', 'M'))).toEqual(['staged', 'unstaged']);
    expect(gitDiffSides(file('a', '.', 'M'))).toEqual(['unstaged']);
    expect(gitDiffSides(file('a', '.', '?', 'untracked'))).toEqual(['untracked']);
  });
});

describe('the Git panel', () => {
  it('runs nothing until it is opened', () => {
    render(<GitPanel />);

    expect(bridge.request).not.toHaveBeenCalled();
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('opening only reads: no action goes out without a click', async () => {
    await openPanel();

    expect(bridge.request).toHaveBeenCalledWith(MessageType.GET_GIT_STATUS, { workingDir: '/repo' });
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('offers no destructive action', async () => {
    await openPanel();

    const names = screen.getAllByRole('button').map((button) => (button.getAttribute('aria-label') ?? button.textContent ?? '').toLowerCase());
    for (const word of ['discard', 'reset', 'force', 'delete', 'revert']) {
      expect(names.filter((name) => name.includes(word))).toEqual([]);
    }
  });

  it('commits what is staged with the message written, and empties the box', async () => {
    await openPanel();
    const box = screen.getByRole('textbox', { name: 'Commit message' });
    fireEvent.change(box, { target: { value: 'fix the cart' } });

    fireEvent.click(screen.getByRole('button', { name: 'Commit' }));

    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.CREATE_GIT_COMMIT,
      { workingDir: '/repo', message: 'fix the cart' },
      expect.objectContaining({ timeout: expect.any(Number) }),
    ));
    await waitFor(() => expect(box).toHaveValue(''));
  });

  it('tells the other views when a commit has moved the tree', async () => {
    const moved = vi.fn();
    function Listener() {
      useGitTreeMoved(moved);
      return null;
    }
    render(<Listener />);
    await openPanel();
    fireEvent.change(screen.getByRole('textbox', { name: 'Commit message' }), { target: { value: 'fix' } });
    expect(moved).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Commit' }));

    await waitFor(() => expect(moved).toHaveBeenCalledOnce());
  });

  it('cannot commit with nothing staged', async () => {
    bridge.request.mockImplementation(async () => ({ ...status, files: [file('a.ts', '.', 'M')] }));
    await openPanel();
    fireEvent.change(screen.getByRole('textbox', { name: 'Commit message' }), { target: { value: 'x' } });

    expect(screen.getByRole('button', { name: 'Commit' })).toBeDisabled();
  });

  it('shows a failed commit in the tool\'s own words and keeps the message', async () => {
    bridge.send.mockResolvedValue({ status: 'error', error: 'pre-commit hook failed: lint' });
    await openPanel();
    const box = screen.getByRole('textbox', { name: 'Commit message' });
    fireEvent.change(box, { target: { value: 'wip' } });

    fireEvent.click(screen.getByRole('button', { name: 'Commit' }));

    expect((await screen.findByRole('alert')).textContent).toBe('pre-commit hook failed: lint');
    expect(box).toHaveValue('wip');
  });

  it('stages one file by its path, and all of them with -A', async () => {
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Stage new.ts' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.STAGE_GIT_FILES, { workingDir: '/repo', paths: ['new.ts'] }, expect.anything()));

    await waitFor(() => expect(screen.getByRole('button', { name: 'Stage all' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Stage all' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.STAGE_GIT_FILES, { workingDir: '/repo', all: true }, expect.anything()));
  });

  it('fills the box from Write message, one request', async () => {
    bridge.send.mockResolvedValue({ status: 'ok', message: 'Fix the cart total' });
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Write message' }));

    await waitFor(() => expect(screen.getByRole('textbox', { name: 'Commit message' })).toHaveValue('Fix the cart total'));
    expect(bridge.send).toHaveBeenCalledTimes(1);
    expect(bridge.send).toHaveBeenCalledWith(
      MessageType.WRITE_GIT_COMMIT_MESSAGE,
      { workingDir: '/repo', sessionId: 'session-1' },
      expect.anything(),
    );
  });

  it('leaves the box empty when Write message fails', async () => {
    bridge.send.mockResolvedValue({ status: 'error', error: 'HTTP 429' });
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Write message' }));

    expect((await screen.findByRole('alert')).textContent).toBe('HTTP 429');
    expect(screen.getByRole('textbox', { name: 'Commit message' })).toHaveValue('');
  });

  it('says what to do when gh is missing, and shows gh\'s own words otherwise', async () => {
    bridge.send.mockResolvedValueOnce({ status: 'error', reason: 'gh_missing', error: 'gh was not found on PATH.' });
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Create PR' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create pull request' }));
    expect((await screen.findByRole('alert')).textContent).toContain('Install the GitHub CLI');

    bridge.send.mockResolvedValueOnce({ status: 'error', error: 'To get started with GitHub CLI, please run: gh auth login' });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Create pull request' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Create pull request' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('To get started with GitHub CLI, please run: gh auth login'));
  });

  it('shows git\'s sentence for a folder that is no repository, and no actions', async () => {
    bridge.request.mockImplementation(async () => ({ status: 'ok', repository: false, message: 'fatal: not a git repository' }));
    render(<GitPanel />);
    act(() => setPanelOpen('git', true));

    expect(await screen.findByText('fatal: not a git repository')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Commit' })).toBeNull();
  });
});
