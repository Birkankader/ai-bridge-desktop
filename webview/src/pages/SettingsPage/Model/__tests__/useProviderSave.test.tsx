import { describe, expect, it, vi, beforeEach } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import type { NativeProviderPatch } from '../useNativeProvider';

const { update } = vi.hoisted(() => ({ update: vi.fn() }));
vi.mock('../useNativeProvider', () => ({ useNativeProvider: () => ({ update }) }));

import { useProviderSave } from '../useProviderSave';

function Harness() {
  const { state, save, retry } = useProviderSave();
  return (
    <>
      <button type="button" onClick={() => void save({ endpoint: 'first' })}>first</button>
      <button type="button" onClick={() => void save({ endpoint: 'second' })}>second</button>
      <button type="button" onClick={() => void save({ apiKey: 'secret-value' })}>key</button>
      <button type="button" onClick={retry}>retry</button>
      <span data-testid="state">{state}</span>
    </>
  );
}

type Pending = { resolve: () => void; reject: () => void };

function deferredSaves(): Pending[] {
  const pending: Pending[] = [];
  update.mockImplementation(() => new Promise<void>((resolve, reject) => {
    pending.push({ resolve: () => resolve(), reject: () => reject(new Error('offline')) });
  }));
  return pending;
}

const state = () => screen.getByTestId('state').textContent;

beforeEach(() => {
  update.mockReset();
  update.mockResolvedValue(undefined);
});

describe('useProviderSave latest-request guard', () => {
  it('keeps the latest save pending when an older one completes first, and reports Saved once it lands', async () => {
    const pending = deferredSaves();
    render(<Harness />);
    fireEvent.click(screen.getByRole('button', { name: 'first' }));
    fireEvent.click(screen.getByRole('button', { name: 'second' }));
    expect(state()).toBe('saving');

    await act(async () => { pending[0].resolve(); });
    expect(state()).toBe('saving');
    await act(async () => { pending[1].resolve(); });
    expect(state()).toBe('saved');
  });

  it('does not let an older rejection replace the latest success with Failed', async () => {
    const pending = deferredSaves();
    render(<Harness />);
    fireEvent.click(screen.getByRole('button', { name: 'first' }));
    fireEvent.click(screen.getByRole('button', { name: 'second' }));

    await act(async () => { pending[1].resolve(); });
    expect(state()).toBe('saved');
    await act(async () => { pending[0].reject(); });
    expect(state()).toBe('saved');
  });

  it('does not let an older success hide the latest failure', async () => {
    const pending = deferredSaves();
    render(<Harness />);
    fireEvent.click(screen.getByRole('button', { name: 'first' }));
    fireEvent.click(screen.getByRole('button', { name: 'second' }));

    await act(async () => { pending[1].reject(); });
    expect(state()).toBe('error');
    await act(async () => { pending[0].resolve(); });
    expect(state()).toBe('error');
  });

  it('keeps the failed latest patch for Retry, then drops it after the successful save', async () => {
    update.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(undefined).mockResolvedValue(undefined);
    render(<Harness />);
    fireEvent.click(screen.getByRole('button', { name: 'key' }));
    expect(await screen.findByTestId('state')).toHaveTextContent('error');

    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'retry' })); });
    expect(update).toHaveBeenLastCalledWith({ apiKey: 'secret-value' });
    expect(state()).toBe('saved');

    const calls = update.mock.calls.length;
    fireEvent.click(screen.getByRole('button', { name: 'retry' }));
    expect(update).toHaveBeenCalledTimes(calls);

    // The typed credential is never part of the rendered status.
    expect(screen.getByTestId('state').closest('div')?.textContent ?? '').not.toContain('secret-value');
    const lastPatch = update.mock.calls[0][0] as NativeProviderPatch;
    expect(lastPatch).toEqual({ apiKey: 'secret-value' });
  });
});
