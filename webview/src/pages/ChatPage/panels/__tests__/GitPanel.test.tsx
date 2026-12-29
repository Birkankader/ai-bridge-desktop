import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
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
// The history is loaded when its tab is opened; here it is already there, so no test waits for it.
import '../GitHistory';
import { resetChangesDock, showChangesInDock } from '../../changes/changesDock';
import { closeChangeExplanation, useChangeExplanation } from '../../summary/changeExplanation';
import { ChangesPanel } from '../ChangesPanel';
import { GitPanel, splitGitFiles } from '../GitPanel';
import { resetPanelLayout, setPanelDock, setPanelOpen } from '../panelState';
import panelsCss from '../panels.css?raw';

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

const onExpand = vi.fn();

afterEach(() => {
  act(() => {
    setPanelOpen('changes', false);
    resetChangesDock();
  });
  onExpand.mockClear();
});

async function openPanel() {
  render(<GitPanel open tab="changes" onExpand={onExpand} />);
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

describe('the history', () => {
  const commit = (sha: string, parents: string[], subject: string, refs: string[] = []) =>
    ({ sha, parents, author: 'Deniz', date: '2026-12-01T10:00:00+03:00', refs, subject });
  const [first, second] = ['a'.repeat(40), 'b'.repeat(40)];

  it('lists the branch\'s commits, reads the older ones on demand, and shows what one changed', async () => {
    bridge.request.mockImplementation(async (type: string, payload: { skip?: number }) => {
      if (type === MessageType.GET_GIT_STATUS) return status;
      if (type === MessageType.GET_GIT_HISTORY) {
        return payload.skip
          ? { status: 'ok', commits: [commit(first, [], 'Start the project')], more: false }
          : { status: 'ok', commits: [commit(second, [first], 'Fix the login page', ['HEAD -> main', 'tag: v1'])], more: true };
      }
      return { status: 'ok', message: 'Fix the login page\n\nThe reason.', diff: 'diff --git a/login.ts b/login.ts\n--- a/login.ts\n+++ b/login.ts\n@@ -1 +1 @@\n-old line\n+new line\n' };
    });
    render(<ChangesPanel changes={[]} />);
    act(() => showChangesInDock({ view: 'tree' }));
    await screen.findByRole('textbox', { name: 'Commit message' });
    fireEvent.click(screen.getByRole('radio', { name: 'History' }));
    const list = await screen.findByRole('list', { name: 'History' });
    expect(within(list).getAllByRole('button')).toHaveLength(1);
    expect(within(list).getByText('v1')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Show older commits' }));
    expect(await within(list).findByText('Start the project')).toBeInTheDocument();
    expect(bridge.request).toHaveBeenCalledWith(MessageType.GET_GIT_HISTORY, { workingDir: '/repo', skip: 1 });

    fireEvent.click(within(list).getByText('Fix the login page'));
    expect(await screen.findByText('The reason.')).toBeInTheDocument();
    expect(bridge.request).toHaveBeenCalledWith(MessageType.GET_GIT_COMMIT, { workingDir: '/repo', sha: second });
    expect(screen.getByRole('button', { name: /login\.ts/ })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('article')).toHaveTextContent('new line');
  });
});

describe('the Git view of the Changes tab', () => {
  it('has its files above the diff in a side dock too narrow for both, whatever the window', async () => {
    act(() => setPanelDock('right'));
    render(<ChangesPanel changes={[]} />);
    act(() => showChangesInDock({ view: 'tree' }));
    await screen.findByRole('textbox', { name: 'Commit message' });
    const files = document.querySelector('[data-bottom-panel="changes"][data-panel-dock="right"] > .workbench-panel-body .git-panel-files');
    expect(files).toContainElement(screen.getByRole('textbox', { name: 'Commit message' }));
    // jsdom lays nothing out, so the rule those names belong to is read.
    const narrow = /@container list-dock \(max-width: 700px\) \{([\s\S]*?)\r?\n\}/.exec(panelsCss)?.[1];
    expect(narrow).toMatch(/\.workbench-panel-body \{\s*flex-direction: column;/);
    expect(narrow).toMatch(/\.git-panel-files,\s*\.files-panel-tree \{\s*width: auto;/);
    act(() => resetPanelLayout());
  });

  it('asks for the explanation of the repository it shows', async () => {
    const { result } = renderHook(() => useChangeExplanation());
    await openPanel();
    fireEvent.click(screen.getByRole('button', { name: 'Explain' }));
    expect(result.current).toBe('/repo');
    act(() => closeChangeExplanation());
  });

  it('runs nothing until it is on screen', () => {
    render(<GitPanel open={false} tab="changes" onExpand={onExpand} />);

    expect(bridge.request).not.toHaveBeenCalled();
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('does what the summary asked for once the status is there, and only once', async () => {
    act(() => showChangesInDock({ view: 'tree', action: 'commit' }));
    await openPanel();
    const box = screen.getByRole('textbox', { name: 'Commit message' });
    await waitFor(() => expect(box).toHaveFocus());
    expect(bridge.send).not.toHaveBeenCalled();

    act(() => showChangesInDock({ view: 'tree', action: 'review' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.REVIEW_GIT_CHANGES, expect.objectContaining({ workingDir: '/repo' }), expect.anything()));
    expect(bridge.send).toHaveBeenCalledTimes(1);

    act(() => showChangesInDock({ view: 'tree', action: 'pullRequest' }));
    expect(await screen.findByRole('button', { name: 'Create pull request' })).toBeInTheDocument();
    expect(bridge.send).toHaveBeenCalledTimes(1);
  });

  it('opens on the folder it was asked for', async () => {
    act(() => showChangesInDock({ view: 'tree', folder: '/other' }));
    await openPanel();
    expect(bridge.request).toHaveBeenLastCalledWith(MessageType.GET_GIT_STATUS, { workingDir: '/other' });
  });

  it('opens larger on the file being read', async () => {
    await openPanel();
    fireEvent.click(screen.getByRole('button', { name: 'new.ts' }));
    fireEvent.click(screen.getByRole('button', { name: 'Open larger' }));
    expect(onExpand).toHaveBeenCalledWith('new.ts');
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
    render(<GitPanel open tab="changes" onExpand={onExpand} />);

    expect(await screen.findByText('fatal: not a git repository')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Commit' })).toBeNull();
  });

  it('reviews the changes in one request: the score, the verdict, the comments with bugs first', async () => {
    bridge.send.mockResolvedValue({
      status: 'ok',
      review: {
        score: 55,
        verdict: 'changes',
        summary: 'Mostly fine.',
        files: 3,
        withheld: ['.env'],
        durationMs: 10,
        drafts: [
          { text: 'Rename this.', severity: 'nit', anchor: { path: 'new.ts' } },
          { text: 'Off by one.', severity: 'bug', anchor: { path: 'both.ts', line: 4, lineType: 'ADDED' } },
          { text: 'On the whole change.' },
        ],
      },
    });
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Review' }));

    const review = await screen.findByRole('region', { name: 'Review of the changes' });
    expect(bridge.send).toHaveBeenCalledTimes(1);
    expect(bridge.send).toHaveBeenCalledWith(
      MessageType.REVIEW_GIT_CHANGES,
      { workingDir: '/repo', sessionId: 'session-1' },
      expect.anything(),
    );
    expect(within(review).getByRole('img', { name: 'Score 55 of 100' })).toBeInTheDocument();
    expect(within(review).getByText('Worth a look first')).toBeInTheDocument();
    expect(within(review).getByText('Mostly fine.')).toBeInTheDocument();
    const items = within(review).getAllByRole('listitem').map((item) => item.textContent ?? '');
    expect(items[0]).toContain('Off by one.');
    expect(within(review).getByText(/1 file was left out/)).toBeInTheDocument();

    fireEvent.click(within(review).getByRole('button', { name: 'both.ts:4' }));
    await waitFor(() => {
      const opened = screen.getAllByRole('button', { name: 'both.ts' });
      expect(opened.every((button) => button.getAttribute('aria-current') === 'true')).toBe(true);
    });

    fireEvent.click(within(review).getByRole('button', { name: 'Close the review' }));
    expect(screen.queryByRole('region', { name: 'Review of the changes' })).toBeNull();
  });

  it('shows why a review could not be made, and no review', async () => {
    bridge.send.mockResolvedValue({ status: 'error', error: 'The provider did not answer in time.' });
    await openPanel();

    fireEvent.click(screen.getByRole('button', { name: 'Review' }));

    expect((await screen.findByRole('alert')).textContent).toBe('The provider did not answer in time.');
    expect(screen.queryByRole('region', { name: 'Review of the changes' })).toBeNull();
  });
});
