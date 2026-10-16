import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { MessagePathChip } from '../MessagePathChip';

const mockOpenFile = vi.fn(() => Promise.resolve());

vi.mock('@/adapters', () => ({
  getAdapter: () => ({
    openFile: mockOpenFile,
  }),
}));

vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/abs/project', setWorkingDirectory: vi.fn() }),
}));

describe('MessagePathChip', () => {
  beforeEach(() => {
    mockOpenFile.mockClear();
  });

  it('renders a file token as a chip showing the token text verbatim', () => {
    render(<MessagePathChip token="@src/file.ts" />);
    expect(screen.getByText('@src/file.ts')).toBeInTheDocument();
  });

  it('passes the absolute path and the #L line to openFile when a file token is clicked', () => {
    render(<MessagePathChip token="@src/file.ts#L10-L25" />);
    fireEvent.click(screen.getByText('@src/file.ts#L10-L25'));
    expect(mockOpenFile).toHaveBeenCalledTimes(1);
    expect(mockOpenFile).toHaveBeenCalledWith('/abs/project/src/file.ts', 10);
  });

  it('calls openFile without a line argument for a token with no #L anchor', () => {
    render(<MessagePathChip token="@src/file.ts" />);
    fireEvent.click(screen.getByText('@src/file.ts'));
    expect(mockOpenFile).toHaveBeenCalledTimes(1);
    expect(mockOpenFile).toHaveBeenCalledWith('/abs/project/src/file.ts', undefined);
  });

  it('makes a file token clickable with role=button', () => {
    render(<MessagePathChip token="@src/file.ts" />);
    expect(screen.getByRole('button')).toBeInTheDocument();
  });

  it('does not call openFile when a folder token is clicked', () => {
    render(<MessagePathChip token="@src/utils/" />);
    const chip = screen.getByText('@src/utils/');
    fireEvent.click(chip);
    expect(mockOpenFile).not.toHaveBeenCalled();
  });

  it('does not give a folder token role=button', () => {
    render(<MessagePathChip token="@src/utils/" />);
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
});
