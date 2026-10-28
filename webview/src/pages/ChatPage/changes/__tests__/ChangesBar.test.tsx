import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ChangesBar } from '../ChangesBar';
import type { SessionFileChange } from '../sessionChanges';

const sheet = vi.hoisted(() => ({ openProposal: vi.fn(), openSessionChanges: vi.fn(), close: vi.fn() }));
vi.mock('@/components/ReviewSheet', () => ({ useReviewSheet: () => sheet }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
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

  it('uses the singular for one file', () => {
    render(<ChangesBar changes={[applied]} />);
    expect(screen.getByText('1 file changed')).toBeInTheDocument();
  });

  it('opens the review sheet on every file with Review', () => {
    render(<ChangesBar changes={[applied, written]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Review the changes in this conversation' }));
    expect(sheet.openSessionChanges).toHaveBeenCalledExactlyOnceWith([applied, written]);
    expect(sheet.openProposal).not.toHaveBeenCalled();
  });

  it('unfolds the files, and a click on an applied one opens the sheet on that file', () => {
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
    expect(sheet.openSessionChanges).toHaveBeenCalledExactlyOnceWith([applied, written, rejected], applied.path);
  });

  it('opens the proposal, by its newest call, for a file that is still waiting', () => {
    render(<ChangesBar changes={[applied, written]} />);
    fireEvent.click(screen.getByRole('button', { name: /2 files changed/ }));
    expect(screen.getByText('Waiting for you')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /catalog\.test\.ts/ }));
    expect(sheet.openProposal).toHaveBeenCalledExactlyOnceWith('t3');
    expect(sheet.openSessionChanges).not.toHaveBeenCalled();
  });
});
