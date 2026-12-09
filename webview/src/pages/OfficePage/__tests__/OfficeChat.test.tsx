import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { chatBlock, OfficeChat } from '../OfficeChat';
import type { OfficeView } from '../officeTypes';
import type { SayOutcome } from '../useOfficeChat';

function view(change: Partial<OfficeView> = {}): OfficeView {
  return {
    enabled: true,
    url: 'http://office:7420',
    customUrl: null,
    builtInUrl: 'http://office:7420',
    informed: true,
    notice: null,
    me: { id: 'ayse', name: 'Ayşe', state: 'idle' },
    status: { phase: 'connected', error: null, at: 1 },
    people: [],
    leaderboard: null,
    serverNow: null,
    every: 15,
    today: { date: '2026-12-09', input: 0, output: 0 },
    chat: 'available',
    ...change,
  };
}

function renderChat(say: (text: string) => Promise<SayOutcome>, blocked: ReturnType<typeof chatBlock> = null) {
  render(<OfficeChat blocked={blocked} say={say} />);
  return screen.getByRole('textbox', { name: 'Say something to the office' }) as HTMLInputElement;
}

describe('chatBlock', () => {
  it('says why nothing can be said: off, not connected, or a server without chat', () => {
    expect(chatBlock(view())).toBeNull();
    expect(chatBlock(view({ chat: 'unknown' }))).toBeNull();
    expect(chatBlock(view({ chat: undefined }))).toBeNull();
    expect(chatBlock(view({ enabled: false }))).toBe('off');
    expect(chatBlock(view({ status: { phase: 'unreachable', error: null, at: 1 } }))).toBe('unreachable');
    expect(chatBlock(null)).toBe('unreachable');
    expect(chatBlock(view({ chat: 'unsupported' }))).toBe('tooOld');
  });
});

describe('OfficeChat', () => {
  it('sends the trimmed line with Enter and empties the box when it is taken', async () => {
    const say = vi.fn(() => Promise.resolve<SayOutcome>({ message: { id: 1, user: 'ayse', text: 'selam', at: 1 } }));
    const input = renderChat(say);
    fireEvent.change(input, { target: { value: '  selam  ' } });
    fireEvent.submit(input.form as HTMLFormElement);
    expect(say).toHaveBeenCalledWith('selam');
    await waitFor(() => expect(input.value).toBe(''));
  });

  it('keeps the text when the server says no or cannot be reached, and says why', async () => {
    const say = vi.fn<(text: string) => Promise<SayOutcome>>(() => Promise.resolve({ refused: 'tooFast' }));
    const input = renderChat(say);
    fireEvent.change(input, { target: { value: 'one more' } });
    fireEvent.submit(input.form as HTMLFormElement);
    expect(await screen.findByRole('alert')).toHaveTextContent('That was a lot at once.');
    expect(input.value).toBe('one more');

    say.mockImplementationOnce(() => Promise.reject(new Error('The office is not connected')));
    fireEvent.submit(input.form as HTMLFormElement);
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('The message could not be sent.'));
    expect(input.value).toBe('one more');
  });

  it('clears with Escape and sends nothing empty', () => {
    const say = vi.fn(() => Promise.resolve<SayOutcome>({}));
    const input = renderChat(say);
    fireEvent.change(input, { target: { value: 'draft' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(input.value).toBe('');
    fireEvent.change(input, { target: { value: '   ' } });
    fireEvent.submit(input.form as HTMLFormElement);
    expect(say).not.toHaveBeenCalled();
  });

  it('counts characters near the limit and refuses a line over it', () => {
    const say = vi.fn(() => Promise.resolve<SayOutcome>({}));
    const input = renderChat(say);
    fireEvent.change(input, { target: { value: 'ş'.repeat(200) } });
    expect(screen.queryByLabelText(/characters? left/)).toBeNull();
    fireEvent.change(input, { target: { value: 'ş'.repeat(279) } });
    expect(screen.getByLabelText('1 character left')).toHaveTextContent('1');
    fireEvent.change(input, { target: { value: 'ş'.repeat(282) } });
    expect(screen.getByLabelText('2 characters too many')).toHaveTextContent('-2');
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
    fireEvent.submit(input.form as HTMLFormElement);
    expect(say).not.toHaveBeenCalled();
  });

  it('is turned off with the reason while nothing can be said', () => {
    const input = renderChat(vi.fn(), 'tooOld');
    expect(input).toBeDisabled();
    expect(input).toHaveAttribute('placeholder', 'This office server cannot show messages yet.');
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
  });
});
