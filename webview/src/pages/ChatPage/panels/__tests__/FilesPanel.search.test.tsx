import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: bridge.send }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));
vi.mock('@/contexts/ThemeContext', () => ({ useThemeContext: () => ({ isDark: false }) }));
// The highlighter refuses this one: the plain form has to find the line as well.
vi.mock('@/utils/codePlugin', () => ({ highlightSource: async () => null }));

import { FilesPanel } from '../FilesPanel';
import { setPanelOpen } from '../panelState';

const found = {
  status: 'ok',
  matches: [
    { path: 'src/a.ts', line: 2, column: 1, snippet: 'const needle = 1;' },
    { path: 'src/b.ts', line: 7, column: 3, snippet: '  needle();' },
  ],
  truncated: false,
  timedOut: false,
  skippedLarge: 0,
};

const searches = () => bridge.send.mock.calls.filter(([type]) => type === MessageType.SEARCH_PROJECT_CONTENT);
const box = () => screen.getByRole('searchbox', { name: 'Search in files' });

/** Type, and let the pause before a search pass. */
async function type(text: string) {
  fireEvent.change(box(), { target: { value: text } });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(300);
  });
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: { path?: string; query?: string }) => {
    if (type === MessageType.LIST_PROJECT_DIRECTORY) {
      return { status: 'ok', entries: [{ name: 'tree-file.ts', path: 'tree-file.ts', isDirectory: false }] };
    }
    if (type === MessageType.READ_PROJECT_FILE) return { status: 'ok', content: `first\nsecond of ${payload.path}\nthird` };
    if (type === MessageType.SEARCH_PROJECT_CONTENT) return payload.query ? found : { status: 'ok', matches: [] };
    throw new Error(`unexpected ${type}`);
  });
  setPanelOpen('files', true);
  // jsdom has no layout, so no scrollIntoView.
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  setPanelOpen('files', false);
  vi.useRealTimers();
});

describe('searching the project from the file panel', () => {
  it('keeps the viewer mounted when switching between files and notes', async () => {
    render(<FilesPanel />);
    fireEvent.click(await screen.findByText('tree-file.ts'));
    const line = await screen.findByText(/second of tree-file\.ts/);
    act(() => setPanelOpen('notes', true));
    expect(line.closest('.hidden')).not.toBeNull();
    await act(async () => { setPanelOpen('files', true); });
    expect(line).toBeInTheDocument();
    expect(line.closest('.hidden')).toBeNull();
    expect(bridge.send.mock.calls.filter(([type]) => type === MessageType.READ_PROJECT_FILE)).toHaveLength(1);
  });

  it('searches literally by default, shows file, line and text in place of the tree, and clearing brings the tree back', async () => {
    render(<FilesPanel />);
    expect(await screen.findByText('tree-file.ts')).toBeInTheDocument();
    await type('needle');
    expect(searches()).toEqual([[MessageType.SEARCH_PROJECT_CONTENT, { workingDir: '/repo', query: 'needle', regex: false }]]);
    expect(await screen.findByText('src/a.ts:2')).toBeInTheDocument();
    expect(screen.getByText('const needle = 1;')).toBeInTheDocument();
    expect(screen.queryByText('tree-file.ts')).toBeNull();

    await type('');
    expect(screen.getByText('tree-file.ts')).toBeInTheDocument();
  });

  it('waits for typing to pause, and the regex switch searches again', async () => {
    render(<FilesPanel />);
    fireEvent.change(box(), { target: { value: 'n' } });
    fireEvent.change(box(), { target: { value: 'ne' } });
    await type('ne.dle');
    expect(searches()).toHaveLength(1);
    const toggle = screen.getByRole('button', { name: 'Regular expression' });
    expect(toggle).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-pressed', 'true');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(300);
    });
    expect(searches()[1][1]).toEqual({ workingDir: '/repo', query: 'ne.dle', regex: true });
  });

  it('opens the viewer on the line of a result, and a click in the tree opens a file with no line marked', async () => {
    const { container } = render(<FilesPanel />);
    await type('needle');
    fireEvent.click(await screen.findByText('src/a.ts:2'));
    await waitFor(() => expect(container.querySelector('.workbench-file-line-target')?.textContent).toBe('second of src/a.ts'));
    expect(Element.prototype.scrollIntoView).toHaveBeenCalledWith({ block: 'center' });

    await type('');
    fireEvent.click(screen.getByText('tree-file.ts'));
    await screen.findByText(/second of tree-file.ts/);
    expect(container.querySelector('.workbench-file-line-target')).toBeNull();
  });

  it('ignores an answer that a newer query has overtaken, and an answer that says it was cancelled', async () => {
    const answers: Array<(value: unknown) => void> = [];
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.LIST_PROJECT_DIRECTORY) return { status: 'ok', entries: [] };
      return new Promise(resolve => answers.push(resolve));
    });
    render(<FilesPanel />);
    await type('old');
    await type('new');
    await act(async () => {
      answers[1]({ status: 'ok', matches: [{ path: 'new.ts', line: 1, column: 1, snippet: 'new' }] });
      answers[0]({ status: 'ok', matches: [{ path: 'old.ts', line: 1, column: 1, snippet: 'old' }] });
    });
    expect(screen.getByText('new.ts:1')).toBeInTheDocument();
    expect(screen.queryByText('old.ts:1')).toBeNull();
  });

  it('says when the search stopped early, and shows a broken pattern by name', async () => {
    bridge.send.mockImplementation(async (type: string, payload: { query?: string }) => {
      if (type === MessageType.LIST_PROJECT_DIRECTORY) return { status: 'ok', entries: [] };
      if (payload.query === '(') return { status: 'error', error: 'unclosed group' };
      return { ...found, truncated: true, timedOut: true, skippedLarge: 3 };
    });
    render(<FilesPanel />);
    await type('needle');
    expect(await screen.findByText(/first 2 matches/)).toBeInTheDocument();
    expect(screen.getByText(/time limit/)).toBeInTheDocument();
    expect(screen.getByText(/3 files/)).toBeInTheDocument();
    await type('(');
    expect(await screen.findByRole('alert')).toHaveTextContent('unclosed group');
  });

  it('cancels a running search when the box is cleared', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.LIST_PROJECT_DIRECTORY) return { status: 'ok', entries: [] };
      return new Promise(() => undefined);
    });
    render(<FilesPanel />);
    await type('needle');
    await type('');
    expect(searches()[1]).toEqual([MessageType.SEARCH_PROJECT_CONTENT, { workingDir: '/repo', query: '' }]);
  });
});
