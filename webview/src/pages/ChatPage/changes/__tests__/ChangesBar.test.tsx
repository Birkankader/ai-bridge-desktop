import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { announceGitTreeMoved } from '@/components/ReviewSheet/useGitStatus';
import { openPanel, resetPanelLayout } from '../../panels/panelState';
import { ChangesBar } from '../ChangesBar';
import { changesDockRequest, resetChangesDock } from '../changesDock';
import type { SessionFileChange } from '../sessionChanges';

const sheet = vi.hoisted(() => ({ openProposal: vi.fn(), openSessionChanges: vi.fn(), close: vi.fn() }));
const bridge = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@/components/ReviewSheet', () => ({ useReviewSheet: () => sheet }));
vi.mock('@/api/bridge/BridgeClient', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/BridgeClient')>()),
  getBridgeClient: () => ({ request: bridge.request }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  resetChangesDock();
  resetPanelLayout();
});

const applied: SessionFileChange = { path: '/repo/webview/src/catalog.tsx', added: 5, removed: 3, toolUseIds: ['t1'], status: 'applied' };
const written: SessionFileChange = { path: '/repo/webview/src/catalog.test.ts', added: 12, removed: 0, toolUseIds: ['t2', 't3'], status: 'pending' };
const rejected: SessionFileChange = { path: '/repo/other.ts', added: 0, removed: 0, toolUseIds: ['t4'], status: 'rejected' };

describe('ChangesBar', () => {
  it('draws nothing until a file has changed, and a rejected edit is not a change', () => {
    const { container, rerender } = render(<ChangesBar changes={[]} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<ChangesBar changes={[rejected]} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('says how many files changed and by how many lines, as board 2A does', () => {
    render(<ChangesBar changes={[applied, written, rejected]} />);
    expect(screen.getByText('2 files changed')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: '17 lines added, 3 removed' })).toHaveTextContent('+17\u22123');
    expect(screen.getByText('1 waiting')).toBeInTheDocument();
  });

  it('says the count is partial while older pages are out, and loads them on request', async () => {
    let finish: () => void = () => {};
    const loadOlder = vi.fn(() => new Promise<void>(resolve => { finish = resolve; }));
    const { rerender } = render(<ChangesBar changes={[applied]} partial loadOlder={loadOlder} />);
    // One row while folded: it only says that the count is of the loaded messages.
    expect(screen.getByText('in loaded messages')).toBeInTheDocument();
    expect(screen.queryByText(/Counted from the loaded messages only/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /1 file changed/ }));
    expect(screen.getByText(/Counted from the loaded messages only/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Load earlier messages' }));
    expect(loadOlder).toHaveBeenCalledTimes(1);
    const busy = screen.getByRole('button', { name: 'Loading earlier messages…' });
    expect(busy).toBeDisabled();
    fireEvent.click(busy);
    expect(loadOlder).toHaveBeenCalledTimes(1);
    await act(async () => { finish(); });

    // Every page is in: the note goes away.
    rerender(<ChangesBar changes={[applied, written]} partial={false} loadOlder={loadOlder} />);
    expect(screen.queryByText(/Counted from the loaded messages only/)).not.toBeInTheDocument();
  });

  it('says nothing about older pages when the whole chat is loaded', () => {
    render(<ChangesBar changes={[applied]} loadOlder={vi.fn()} />);
    expect(screen.queryByRole('button', { name: 'Load earlier messages' })).not.toBeInTheDocument();
  });

  it('uses the singular for one file', () => {
    render(<ChangesBar changes={[applied]} />);
    expect(screen.getByText('1 file changed')).toBeInTheDocument();
  });

  it('opens the Changes tab beside the chat with Review, not the review sheet', () => {
    render(<ChangesBar changes={[applied, written]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Review the changes in this conversation' }));
    expect(openPanel()).toBe('changes');
    expect(changesDockRequest()).toEqual({ key: 1 });
    expect(sheet.openSessionChanges).not.toHaveBeenCalled();
    expect(sheet.openProposal).not.toHaveBeenCalled();
  });

  it('unfolds the files, and a click on an applied one opens the tab on that file', () => {
    render(<ChangesBar changes={[applied, written, rejected]} />);
    const toggle = screen.getByRole('button', { name: /2 files changed/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('catalog.tsx')).not.toBeInTheDocument();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    // The rejected file is not listed, and the folder is shown relative to the project.
    expect(screen.queryByText('other.ts')).not.toBeInTheDocument();
    expect(screen.getAllByText('webview/src')).toHaveLength(2);

    fireEvent.click(screen.getByRole('button', { name: /catalog\.tsx/ }));
    expect(openPanel()).toBe('changes');
    expect(changesDockRequest()).toEqual({ focusPath: applied.path, key: 1 });
  });

  it('opens the proposal, by its newest call, for a file that is still waiting', () => {
    render(<ChangesBar changes={[applied, written]} />);
    fireEvent.click(screen.getByRole('button', { name: /2 files changed/ }));
    expect(screen.getByText('Waiting for you')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /catalog\.test\.ts/ }));
    expect(sheet.openProposal).toHaveBeenCalledExactlyOnceWith('t3');
    expect(openPanel()).toBeNull();
  });
});

describe('ChangesBar, what git says beyond the conversation', () => {
  const inTree = (path: string) => ({ path, origPath: null, index: '.', worktree: 'M', kind: 'changed' as const });
  const row = (container: HTMLElement) => container.querySelector('[data-changes-working-tree]');

  beforeEach(() => {
    bridge.request.mockReset().mockResolvedValue({
      status: 'ok', repository: true, root: '/repo', branch: 'main', detached: false, upstream: null, ahead: 0, behind: 0,
      files: [inTree('webview/src/catalog.tsx'), inTree('dist/out.js')],
    });
  });

  it('does not run git until a turn with a command is over', async () => {
    const { container } = render(<ChangesBar changes={[applied]} />);

    await act(async () => { await Promise.resolve(); });
    expect(bridge.request).not.toHaveBeenCalled();
    expect(row(container)).toBeNull();
  });

  it('adds a row for what no tool call edited, and leaves out what one did', async () => {
    const { container } = render(<ChangesBar changes={[applied]} askGit />);

    await waitFor(() => expect(bridge.request).toHaveBeenCalled());
    await act(async () => { await Promise.resolve(); });
    // Folded, the bar stays one row.
    expect(row(container)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /1 file changed/ }));
    await waitFor(() => expect(row(container)).not.toBeNull());
    expect(row(container)?.getAttribute('title')).toBe('dist/out.js');

    fireEvent.click(row(container)!);
    expect(openPanel()).toBe('changes');
    expect(changesDockRequest()).toEqual({ view: 'tree', key: 1 });
  });

  it('draws the row alone when no tool call edited anything', async () => {
    const { container } = render(<ChangesBar changes={[]} askGit />);

    await waitFor(() => expect(row(container)).not.toBeNull());
    expect(screen.queryByText('1 file changed')).toBeNull();
  });

  it('drops the row when the Git panel has committed the file', async () => {
    const { container } = render(<ChangesBar changes={[]} askGit />);
    await waitFor(() => expect(row(container)).not.toBeNull());

    bridge.request.mockResolvedValue({ status: 'ok', repository: true, root: '/repo', files: [] });
    act(() => announceGitTreeMoved());

    await waitFor(() => expect(row(container)).toBeNull());
  });

  it('runs no git on the Git panel\'s word until a turn with a command is over', async () => {
    render(<ChangesBar changes={[applied]} />);

    act(() => announceGitTreeMoved());
    await act(async () => { await Promise.resolve(); });

    expect(bridge.request).not.toHaveBeenCalled();
  });

  it('says nothing for a folder that is no repository', async () => {
    bridge.request.mockResolvedValue({ status: 'ok', repository: false, message: 'fatal: not a git repository' });
    const { container } = render(<ChangesBar changes={[]} askGit />);

    await waitFor(() => expect(bridge.request).toHaveBeenCalled());
    await act(async () => { await Promise.resolve(); });
    expect(container).toBeEmptyDOMElement();
  });
});
