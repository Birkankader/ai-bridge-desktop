import { describe, it, expect, vi, beforeEach } from 'vitest';

const openFile = vi.hoisted(() => vi.fn());
const toastError = vi.hoisted(() => vi.fn());

vi.mock('@/adapters', () => ({ getAdapter: () => ({ openFile }) }));
vi.mock('react-hot-toast', () => ({ default: { error: toastError } }));

import { openFileWithFeedback } from '../openFileWithFeedback';

beforeEach(() => {
  openFile.mockReset().mockResolvedValue(undefined);
  toastError.mockReset();
});

describe('openFileWithFeedback', () => {
  it('forwards the path, line and column to the adapter', () => {
    openFileWithFeedback('/a/b.ts', 12, 3);
    expect(openFile).toHaveBeenCalledExactlyOnceWith('/a/b.ts', 12, 3);
  });

  it('opens a bare path without inventing a position', () => {
    openFileWithFeedback('/a/b.ts');
    expect(openFile).toHaveBeenCalledExactlyOnceWith('/a/b.ts');
  });

  it('forwards a line without a column', () => {
    openFileWithFeedback('/a/b.ts', 12);
    expect(openFile).toHaveBeenCalledExactlyOnceWith('/a/b.ts', 12);
  });

  it('shows no toast when the file opens', async () => {
    openFileWithFeedback('/a/b.ts');
    await Promise.resolve();
    expect(toastError).not.toHaveBeenCalled();
  });

  it('logs and toasts the path when the adapter rejects, without an unhandled rejection', async () => {
    const failure = new Error('no editor');
    openFile.mockRejectedValue(failure);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});

    openFileWithFeedback('/a/b.ts');
    await vi.waitFor(() => expect(toastError).toHaveBeenCalledExactlyOnceWith("Couldn't open /a/b.ts"));

    expect(logged).toHaveBeenCalledWith('[openFile] Failed to open', '/a/b.ts', failure);
    logged.mockRestore();
  });
});
