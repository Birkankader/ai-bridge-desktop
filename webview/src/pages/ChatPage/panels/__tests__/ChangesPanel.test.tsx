import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window-a' }));
// The review's panes have their own tests; here a marker says which view and file they were given.
vi.mock('../ChangesReview', () => ({
  default: ({ view, focusPath, changes }: { view: string; focusPath?: string; changes: readonly unknown[] }) => (
    <div data-testid="changes-review" data-view={view} data-focus={focusPath ?? ''} data-count={changes.length} />
  ),
}));

import { ChangesPanel } from '../ChangesPanel';
import { openPanel, resetPanelLayout, setPanelOpen } from '../panelState';
import { resetChangesDock, showChangesInDock } from '../../changes/changesDock';

const applied = { path: '/repo/a.ts', added: 2, removed: 1, toolUseIds: ['t1'], status: 'applied' as const };
const other = { path: '/repo/b.ts', added: 3, removed: 0, toolUseIds: ['t2'], status: 'applied' as const };

beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  resetChangesDock();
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
    expect(review()!.dataset.view).toBe('tree');
    expect((screen.getByRole('combobox', { name: 'Source' }) as HTMLSelectElement).value).toBe('tree');
  });

  it('switches views from its own picker, and the asked-for file belongs only to its view', async () => {
    render(<ChangesPanel changes={[applied]} />);
    act(() => showChangesInDock({ focusPath: applied.path }));
    await screen.findByTestId('changes-review');

    fireEvent.change(screen.getByRole('combobox', { name: 'Source' }), { target: { value: 'turns' } });
    expect(review()!.dataset.view).toBe('turns');
    expect(review()!.dataset.focus).toBe('');

    fireEvent.change(screen.getByRole('combobox', { name: 'Source' }), { target: { value: 'conversation' } });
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
