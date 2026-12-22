import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { chatBlock, OfficeChat } from '../OfficeChat';
import { chatTime, HISTORY_OPEN_KEY, readHistoryOpen, writeHistoryOpen } from '../OfficeChatHistory';
import { chatMentionsOf, chatUnreadOf, mentionLabel, unreadLabel, type OfficePerson, type OfficeView } from '../officeTypes';
import type { OfficeChatHistory, SayOutcome } from '../useOfficeChat';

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

const NO_HISTORY: OfficeChatHistory = { lines: [], unread: 0 };
const NAMES: Record<string, string> = { can: 'Can Demir' };
const PEOPLE: OfficePerson[] = [
  { id: 'ayse', name: 'Ayşe Kaya', state: 'idle', you: true },
  { id: 'cdemir', name: 'Can Demir', state: 'working' },
  { id: 'ireis', name: 'İrem Reis', state: 'offline' },
];

function renderChat(
  say: (text: string) => Promise<SayOutcome>,
  blocked: ReturnType<typeof chatBlock> = null,
  history: OfficeChatHistory = NO_HISTORY,
  historyOpen = false,
  onToggleHistory: () => void = () => undefined,
  mentions = 0,
) {
  const element = (open: boolean, lines: OfficeChatHistory) => (
    <OfficeChat
      blocked={blocked}
      say={say}
      history={lines}
      historyOpen={open}
      onToggleHistory={onToggleHistory}
      me="ayse"
      nameOf={id => NAMES[id] ?? id}
      locale="en"
      people={PEOPLE}
      mentions={mentions}
    />
  );
  const { rerender } = render(element(historyOpen, history));
  const input = screen.getByRole('combobox', { name: 'Say something to the office' }) as HTMLInputElement;
  return Object.assign(input, { show: (open: boolean, lines: OfficeChatHistory) => rerender(element(open, lines)) });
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

describe('the recent lines', () => {
  const lines = [
    { id: 1, user: 'can', text: 'toplantı başladı', at: Date.UTC(2026, 11, 10, 9, 5) },
    { id: 2, user: 'ayse', text: 'geliyorum', at: Date.UTC(2026, 11, 10, 9, 6) },
    { id: 3, user: 'eda', text: 'ben de', at: Date.UTC(2026, 11, 10, 9, 7) },
  ];

  it('counts what came while they were closed on the button that opens them', () => {
    const toggle = vi.fn();
    const input = renderChat(vi.fn(), null, { lines, unread: 3 }, false, toggle);
    const button = screen.getByRole('button', { name: 'Show recent messages, 3 new messages' });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(button.querySelector('[data-office-chat-unread]')).toHaveTextContent('3');
    expect(screen.queryByRole('log')).toBeNull();
    fireEvent.click(button);
    expect(toggle).toHaveBeenCalledTimes(1);
    expect(input.form).toContainElement(button);
  });

  it("shows who said what and when, oldest first, the user's own as theirs", () => {
    const input = renderChat(vi.fn(), null, { lines, unread: 0 }, true);
    const button = screen.getByRole('button', { name: 'Hide recent messages' });
    expect(button).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('region', { name: 'Recent messages' })).toBeInTheDocument();
    const items = screen.getByRole('log').querySelectorAll('li');
    expect([...items].map(item => item.textContent)).toEqual([
      `Can Demir${chatTime(lines[0].at, 'en')?.label}toplantı başladı`,
      `You${chatTime(lines[1].at, 'en')?.label}geliyorum`,
      `eda${chatTime(lines[2].at, 'en')?.label}ben de`,
    ]);
    expect(button.querySelector('[data-office-chat-unread]')).toBeNull();
    input.show(true, NO_HISTORY);
    expect(screen.getByText('Nothing has been said in the last half hour.')).toBeInTheDocument();
  });

  it('reads a time only when it is one', () => {
    expect(chatTime('soon', 'en')).toBeNull();
    expect(chatTime(Number.NaN, 'en')).toBeNull();
    expect(chatTime(0, 'en')?.iso).toBe('1970-01-01T00:00:00.000Z');
  });

  it('are left open or closed as the user last left them', () => {
    const storage = new Map<string, string>();
    const store = {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => void storage.set(key, value),
      removeItem: (key: string) => void storage.delete(key),
    };
    expect(readHistoryOpen(store)).toBe(false);
    writeHistoryOpen(true, store);
    expect(storage.get(HISTORY_OPEN_KEY)).toBe('open');
    expect(readHistoryOpen(store)).toBe(true);
    writeHistoryOpen(false, store);
    expect(readHistoryOpen(store)).toBe(false);
    expect(readHistoryOpen({ getItem: () => { throw new Error('private'); } })).toBe(false);
  });

  it('reads the unread count of the view and draws it short', () => {
    expect(chatUnreadOf(null)).toBe(0);
    expect(chatUnreadOf(view())).toBe(0);
    expect(chatUnreadOf(view({ chatUnread: 4 }))).toBe(4);
    expect(chatUnreadOf(view({ chatUnread: -1 }))).toBe(0);
    expect(chatMentionsOf(view())).toBe(0);
    expect(chatMentionsOf(view({ chatMentions: 2 }))).toBe(2);
    expect(mentionLabel(2)).toBe('@2');
    expect(unreadLabel(7)).toBe('7');
    expect(unreadLabel(100)).toBe('99+');
  });
});

describe('tagging someone', () => {
  const type = (input: HTMLInputElement, value: string) => {
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value } });
  };
  const offered = () => screen.queryAllByRole('option').map(option => option.getAttribute('data-office-mention'));

  it('offers the names as soon as an @ is typed, and Enter puts one in without sending', () => {
    const say = vi.fn();
    const input = renderChat(say);
    type(input, 'selam @');
    expect(offered()).toEqual(['cdemir', 'ireis']);
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(input.getAttribute('aria-activedescendant')).toBe(screen.getAllByRole('option')[1].id);
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(input.value).toBe('selam @İrem Reis ');
    expect(offered()).toEqual([]);
    expect(say).not.toHaveBeenCalled();
  });

  it('narrows as the name is typed, takes a click, and Escape closes the list and keeps the text', () => {
    const input = renderChat(vi.fn());
    type(input, '@dem');
    expect(offered()).toEqual(['cdemir']);
    fireEvent.click(screen.getByRole('option'));
    expect(input.value).toBe('@Can Demir ');
    type(input, '@i');
    expect(offered()).toEqual(['ireis']);
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(offered()).toEqual([]);
    expect(input.value).toBe('@i');
    type(input, '@nobody');
    expect(offered()).toEqual([]);
  });

  it('counts the lines that tag the user before the others, and marks them in the list', () => {
    const lines = [{ id: 1, user: 'can', text: '@Ayşe geldin mi', at: 1 }, { id: 2, user: 'can', text: '@Can selam', at: 2 }];
    const input = renderChat(vi.fn(), null, { lines, unread: 5 }, false, undefined, 2);
    expect(document.querySelector('[data-office-chat-mentions]')?.textContent).toBe('@2');
    expect(document.querySelector('[data-office-chat-unread]')).toBeNull();
    expect(screen.getByRole('button', { name: 'Show recent messages, 2 messages tag you, 5 new messages' })).toBeTruthy();
    input.show(true, { lines, unread: 0 });
    expect([...document.querySelectorAll('[data-office-chat-tags-me]')].map(line => line.getAttribute('data-office-chat-line'))).toEqual(['1']);
  });
});
