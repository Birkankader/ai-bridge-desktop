import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { directoryHint } from '@/pages/ChatPage/message-renderers/stepSummary';

/**
 * The sheet's title names a file the way the permission card does: the folder as
 * a hint relative to the project (`src/`), not the tail of the absolute path
 * (`…/proj/odak-demo/src/`). Both go through directoryHint, so they cannot drift.
 */

let workingDirectory: string | null;
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (workingDirectory === null ? null : { workingDirectory }),
}));
vi.mock('@/i18n', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

import { SheetContext, SheetHeader, splitPath } from '../SheetParts';

const sheet = { titleId: 'sheet-title', registerEscape: () => () => {}, close: vi.fn(), expanded: false, toggleExpanded: vi.fn() };

function renderHeader(filePath: string) {
  render(
    <SheetContext.Provider value={sheet}>
      <SheetHeader kicker="Proposal" filePath={filePath} added={1} removed={1} />
    </SheetContext.Provider>,
  );
  // The folder hint is the second span of the title; its tooltip is the whole path.
  return screen.getByRole('heading', { level: 2 });
}

beforeEach(() => { workingDirectory = null; });

describe('the review sheet title', () => {
  it('shows a file inside the project by its project-relative folder', () => {
    workingDirectory = 'C:\\Users\\me\\scratch\\proj\\odak-demo';
    const path = 'C:\\Users\\me\\scratch\\proj\\odak-demo\\src\\auth.ts';

    const title = renderHeader(path);

    expect(title).toHaveTextContent('auth.ts');
    expect(title.querySelector('[title]')).toHaveTextContent(/^src\/$/);
    expect(title.querySelector('[title]')).toHaveAttribute('title', path);
  });

  it('reads exactly what the permission card reads for the same file', () => {
    workingDirectory = '/home/me/odak-demo';
    for (const path of [
      '/home/me/odak-demo/src/auth.ts',
      '/home/me/odak-demo/webview/src/a/b.ts',
      '/home/me/odak-demo/README.md',
      '/etc/hosts',
      '/home/other/deep/er/than/two/file.ts',
    ]) {
      expect(splitPath(path, workingDirectory).dir).toBe(directoryHint(path, workingDirectory));
    }
  });

  it('leaves out the folder for a file at the top of the project', () => {
    workingDirectory = '/home/me/odak-demo';
    const title = renderHeader('/home/me/odak-demo/README.md');
    expect(title).toHaveTextContent('README.md');
    expect(title.querySelector('[title]')).toBeNull();
  });

  it('falls back to the card\'s outside-the-project hint, not a longer path', () => {
    workingDirectory = '/home/me/odak-demo';
    const title = renderHeader('/home/other/deep/er/than/two/file.ts');
    expect(title.querySelector('[title]')).toHaveTextContent('…/than/two/');
  });

  it('still has a hint where no project is open', () => {
    workingDirectory = null;
    const title = renderHeader('/a/b/c/d.ts');
    expect(title.querySelector('[title]')).toHaveTextContent(directoryHint('/a/b/c/d.ts', null));
  });
});

describe('the header in the side dock', () => {
  it('draws no close of its own, and its expand opens the larger review on this file', () => {
    const docked = { ...sheet, docked: true, toggleExpanded: vi.fn() };
    render(
      <SheetContext.Provider value={docked}>
        <SheetHeader kicker="Edit" filePath="/repo/src/a.ts" added={1} removed={0} />
      </SheetContext.Provider>,
    );
    expect(screen.queryByRole('button', { name: 'sheet.close' })).toBeNull();
    const larger = screen.getByRole('button', { name: 'sheet.openLarger' });
    expect(larger).not.toHaveAttribute('aria-pressed');
    fireEvent.click(larger);
    expect(docked.toggleExpanded).toHaveBeenCalledExactlyOnceWith('/repo/src/a.ts');
  });
});
