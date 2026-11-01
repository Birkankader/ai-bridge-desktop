import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ResponseLanguageInput } from '../../Chat/ResponseLanguageInput';
import { SavedToggle } from '../SavedToggle';

const { errorToast } = vi.hoisted(() => ({ errorToast: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: { error: errorToast } }));

function deferred() {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

const input = () => screen.getByRole('textbox', { name: 'Response language' });
const type = (value: string) => fireEvent.change(input(), { target: { value } });

describe('settings persistence feedback', () => {
  beforeEach(() => { vi.useFakeTimers(); errorToast.mockReset(); });
  afterEach(() => { vi.useRealTimers(); });

  it('keeps typing responsive and saves only the latest draft after the debounce', async () => {
    const pending = deferred();
    const save = vi.fn(() => pending.promise);
    render(<ResponseLanguageInput value="English" onSave={save} />);
    type('Tur');
    type('Turkish');
    expect(input()).toHaveValue('Turkish');
    expect(save).not.toHaveBeenCalled();
    expect(screen.getByRole('status')).toHaveTextContent('Not saved yet');
    await act(async () => { vi.advanceTimersByTime(400); });
    expect(save).toHaveBeenCalledExactlyOnceWith('Turkish');
    expect(screen.getByRole('status')).toHaveTextContent('Saving');
    await act(async () => pending.resolve());
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });

  it('retains a failed draft across stale backend updates and retries the same value', async () => {
    const pending = deferred();
    const save = vi.fn().mockReturnValueOnce(pending.promise).mockResolvedValue(undefined);
    const view = render(<ResponseLanguageInput value="English" onSave={save} />);
    type('Türkçe');
    fireEvent.blur(input());
    await act(async () => pending.reject(new Error('Disk is read-only')));
    expect(input()).toHaveValue('Türkçe');
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save');
    view.rerender(<ResponseLanguageInput value="French" onSave={save} />);
    expect(input()).toHaveValue('Türkçe');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry saving Response language' })));
    expect(save).toHaveBeenLastCalledWith('Türkçe');
    expect(save).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });

  it.each(['resolve', 'reject'] as const)('ignores an older %s while a newer draft is saving', async outcome => {
    const first = deferred();
    const second = deferred();
    const save = vi.fn().mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    render(<ResponseLanguageInput value="English" onSave={save} />);
    type('French'); fireEvent.blur(input());
    type('Turkish'); fireEvent.blur(input());
    await act(async () => {
      if (outcome === 'resolve') first.resolve();
      else first.reject(new Error('old save failed'));
    });
    expect(input()).toHaveValue('Turkish');
    expect(screen.getByRole('status')).toHaveTextContent('Saving');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    await act(async () => second.resolve());
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });

  it('flushes when settings close without losing the pending write or changing its scope', async () => {
    const globalSave = vi.fn().mockResolvedValue(undefined);
    const projectSave = vi.fn().mockResolvedValue(undefined);
    const view = render(<ResponseLanguageInput key="global" value="English" onSave={globalSave} />);
    type('Turkish');
    await act(async () => view.rerender(<ResponseLanguageInput key="project" value="French" onSave={projectSave} />));
    expect(globalSave).toHaveBeenCalledExactlyOnceWith('Turkish');
    expect(projectSave).not.toHaveBeenCalled();
    expect(input()).toHaveValue('French');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    await act(async () => { vi.advanceTimersByTime(1000); });
    expect(globalSave).toHaveBeenCalledTimes(1);
  });

  it('reports a failure that arrives after closing settings', async () => {
    const pending = deferred();
    const view = render(<ResponseLanguageInput value="English" onSave={() => pending.promise} />);
    type('Turkish');
    view.unmount();
    await act(async () => pending.reject(new Error('offline')));
    expect(errorToast).toHaveBeenCalledWith(expect.stringContaining('Could not save Response language'));
  });

  it('does not automatically retry a failed save when the field unmounts', async () => {
    const save = vi.fn().mockRejectedValue(new Error('offline'));
    const view = render(<ResponseLanguageInput value="English" onSave={save} />);
    type('Turkish');
    await act(async () => fireEvent.blur(input()));
    view.unmount();
    expect(save).toHaveBeenCalledTimes(1);
  });

  it('flushes Enter once, preserves IME composition, and accepts external changes when clean', async () => {
    const save = vi.fn().mockResolvedValue(undefined);
    const view = render(<ResponseLanguageInput value="English" onSave={save} />);
    type('日本語');
    fireEvent.keyDown(input(), { key: 'Enter', isComposing: true });
    expect(save).not.toHaveBeenCalled();
    await act(async () => fireEvent.keyDown(input(), { key: 'Enter' }));
    fireEvent.blur(input());
    expect(save).toHaveBeenCalledExactlyOnceWith('日本語');
    view.rerender(<ResponseLanguageInput value="French" onSave={save} />);
    expect(input()).toHaveValue('French');
  });

  it('shows toggle progress and failure, then retries without losing the chosen value', async () => {
    const pending = deferred();
    const save = vi.fn().mockReturnValueOnce(pending.promise).mockResolvedValue(undefined);
    render(<SavedToggle value={false} label="Respect .gitignore" onSave={save} />);
    fireEvent.click(screen.getByRole('switch'));
    expect(screen.getByRole('switch')).toBeChecked();
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByRole('status')).toHaveTextContent('Saving');
    await act(async () => pending.reject(new Error('offline')));
    expect(screen.getByRole('switch')).toBeChecked();
    expect(screen.getByRole('switch')).not.toBeDisabled();
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Retry saving Respect .gitignore' })));
    expect(save).toHaveBeenNthCalledWith(2, true);
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });
});
