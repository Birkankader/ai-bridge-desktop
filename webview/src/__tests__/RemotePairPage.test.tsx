import { describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { RemotePairPage } from '../RemotePairPage';

async function submit(code: string) {
  fireEvent.change(screen.getByRole('textbox'), { target: { value: code } });
  await act(async () => {
    fireEvent.click(screen.getByRole('button'));
  });
}

describe('RemotePairPage', () => {
  it('sends the code as typed in capitals, and goes on when it worked', async () => {
    const pair = vi.fn(async () => null);
    const onPaired = vi.fn();
    render(<RemotePairPage pair={pair} onPaired={onPaired} />);
    await submit(' abcd-efgh ');
    expect(pair).toHaveBeenCalledWith('ABCD-EFGH', expect.any(String));
    expect(onPaired).toHaveBeenCalledTimes(1);
  });

  it('says why a code was refused and holds the button for the wait', async () => {
    vi.useFakeTimers();
    try {
      const pair = vi.fn(async () => ({ error: 'wrong' as const, attemptsLeft: 3, retryAfterMs: 1000 }));
      const onPaired = vi.fn();
      render(<RemotePairPage pair={pair} onPaired={onPaired} />);
      await submit('AAAA-AAAA');
      expect(onPaired).not.toHaveBeenCalled();
      expect(screen.getByRole('alert').textContent).toMatch(/3/);
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'AAAA-AAAB' } });
      expect((screen.getByRole('button') as HTMLButtonElement).disabled).toBe(true);
      for (let tick = 0; tick < 5; tick++) {
        await act(async () => {
          await vi.advanceTimersByTimeAsync(250);
        });
      }
      expect((screen.getByRole('button') as HTMLButtonElement).disabled).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});
