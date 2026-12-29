import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react';

vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window-a' }));
// The review's panes have their own tests; here a marker says which view and file they were given.
vi.mock('../ChangesReview', () => ({
  default: ({ view, focusPath, changes }: { view: string; focusPath?: string; changes: readonly unknown[] }) => (
    <div data-testid="changes-review" data-view={view} data-focus={focusPath ?? ''} data-count={changes.length} />
  ),
}));

vi.mock('../GitPanel', () => ({
  GitPanel: ({ open, onExpand }: { open: boolean; onExpand: (path?: string) => void }) => (
    <button type="button" data-testid="git" data-open={open} onClick={() => onExpand('/repo/c.ts')}>expand</button>
  ),
}));
const bridge = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@/api/bridge/BridgeClient', () => ({ getBridgeClient: () => ({ request: bridge.request, subscribe: () => () => undefined }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));

import { resetReviewSheet, useReviewSheetRequest } from '@/components/ReviewSheet/reviewSheetStore';
import { refreshGitSummary, resetGitSummaries } from '../../summary/gitSummary';
import { ChangesPanel } from '../ChangesPanel';
import { openPanel, resetPanelLayout, setPanelOpen } from '../panelState';
import { resetChangesDock, showChangesInDock } from '../../changes/changesDock';

const applied = { path: '/repo/a.ts', added: 2, removed: 1, toolUseIds: ['t1'], status: 'applied' as const };
const other = { path: '/repo/b.ts', added: 3, removed: 0, toolUseIds: ['t2'], status: 'applied' as const };

beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  resetChangesDock();
  resetGitSummaries();
  bridge.request.mockReset().mockResolvedValue({ status: 'ok', repository: true, root: '/repo', files: 1 });
});
afterEach(cleanup);

const review = () => screen.queryByTestId('changes-review');

describe('the Changes tab', () => {
  it('mounts no review while it is closed, then shows the conversation\'s files', async () => {
    render(<ChangesPanel changes={[applied, other]} />);
    expect(review()).toBeNull();

    act(() => setPanelOpen('changes', true));
    expect(await screen.findByTestId('changes-review')).toBeTruthy();
    expect(review()!.dataset.view).toBe('conversation');
    expect(review()!.dataset.count).toBe('2');
    expect(review()!.dataset.focus).toBe('');
  });

  it('opens on the file and the view the changes bar asked for', async () => {
    render(<ChangesPanel changes={[applied, other]} />);
    act(() => showChangesInDock({ focusPath: other.path }));
    expect(openPanel()).toBe('changes');
    expect((await screen.findByTestId('changes-review')).dataset.focus).toBe(other.path);

    act(() => showChangesInDock({ view: 'tree' }));
    expect(review()).toBeNull();
    expect(screen.getByTestId('git').dataset.open).toBe('true');
    expect(screen.getByRole('radio', { name: 'Git' })).toHaveAttribute('aria-checked', 'true');
  });

  it('opens on Git while the conversation changed nothing, and stays there when it does', async () => {
    await refreshGitSummary('/repo');
    const { rerender } = render(<ChangesPanel changes={[]} />);
    act(() => setPanelOpen('changes', true));
    expect(screen.getByTestId('git').dataset.open).toBe('true');
    rerender(<ChangesPanel changes={[applied]} />);
    expect(screen.getByTestId('git').dataset.open).toBe('true');

    act(() => setPanelOpen('changes', false));
    act(() => setPanelOpen('changes', true));
    expect((await screen.findByTestId('changes-review')).dataset.view).toBe('conversation');
  });

  it('opens on the conversation in a folder that is in no repository', async () => {
    bridge.request.mockResolvedValue({ status: 'ok', repository: false, message: 'not a git repository' });
    await refreshGitSummary('/repo');
    render(<ChangesPanel changes={[]} />);
    act(() => setPanelOpen('changes', true));
    expect((await screen.findByTestId('changes-review')).dataset.view).toBe('conversation');
    expect(screen.queryByTestId('git')).toBeNull();
  });

  it('keeps the Git view, and a message half written in it, behind the other views', async () => {
    render(<ChangesPanel changes={[applied]} />);
    act(() => showChangesInDock({ view: 'tree' }));
    const git = screen.getByTestId('git');
    fireEvent.click(screen.getByRole('radio', { name: 'By turn' }));
    await screen.findByTestId('changes-review');
    expect(screen.getByTestId('git')).toBe(git);
    expect(git.dataset.open).toBe('false');
  });

  it('opens the working tree larger, in place of the tab', () => {
    render(<ChangesPanel changes={[applied]} />);
    act(() => showChangesInDock({ view: 'tree' }));
    fireEvent.click(screen.getByTestId('git'));
    expect(openPanel()).toBeNull();
    const sheet = renderHook(() => useReviewSheetRequest());
    expect(sheet.result.current).toMatchObject({ view: 'tree', focusPath: '/repo/c.ts' });
    act(() => resetReviewSheet());
  });

  it('switches views from its own picker, and the asked-for file belongs only to its view', async () => {
    render(<ChangesPanel changes={[applied]} />);
    act(() => showChangesInDock({ focusPath: applied.path }));
    await screen.findByTestId('changes-review');

    fireEvent.click(screen.getByRole('radio', { name: 'By turn' }));
    expect(review()!.dataset.view).toBe('turns');
    expect(review()!.dataset.focus).toBe('');

    fireEvent.click(screen.getByRole('radio', { name: 'Conversation' }));
    expect(review()!.dataset.focus).toBe(applied.path);
  });

  it('keeps the view while it is hidden and drops the panes', async () => {
    render(<ChangesPanel changes={[applied]} />);
    act(() => showChangesInDock({ view: 'turns' }));
    await screen.findByTestId('changes-review');

    act(() => setPanelOpen('changes', false));
    expect(review()).toBeNull();
    act(() => setPanelOpen('changes', true));
    expect((await screen.findByTestId('changes-review')).dataset.view).toBe('turns');
  });
});
