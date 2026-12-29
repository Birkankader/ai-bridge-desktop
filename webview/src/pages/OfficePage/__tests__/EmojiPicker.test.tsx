import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { EMOJI_COLUMNS, EMOJI_GROUPS, insertEmoji, isEmojiOnly, recentEmojis, RECENT_EMOJIS, rememberEmoji } from '../emojis';
import { OfficeChat } from '../OfficeChat';

function renderChat(say = vi.fn(() => Promise.resolve({}))) {
  render(
    <OfficeChat
      blocked={null} say={say as never} history={{ lines: [], unread: 0 }} historyOpen={false} onToggleHistory={() => undefined}
      me="ada" nameOf={id => id} locale="en" people={[]} mentions={0}
    />,
  );
  return { say, input: screen.getByRole('combobox') as HTMLInputElement, toggle: screen.getByRole('button', { name: 'Add an emoji' }) };
}

describe('the emoji of the chat', () => {
  beforeEach(() => localStorage.clear());

  it('offers each only once, and none of two letters', () => {
    const all = EMOJI_GROUPS.flatMap(group => group.emojis);
    expect(new Set(all).size).toBe(all.length);
    for (const emoji of all) expect(isEmojiOnly(emoji), emoji).toBe(true);
  });

  it('tells a line of emoji alone from words, numbers and a long row', () => {
    expect(isEmojiOnly(' 🎉 👍🏽 ')).toBe(true);
    expect(isEmojiOnly('🐈‍⬛')).toBe(true);
    for (const line of ['', '  ', 'ok 👍', '12', '#', '🎉'.repeat(17)]) expect(isEmojiOnly(line), line).toBe(false);
  });

  it('keeps the last ones picked, the newest first', () => {
    for (const emoji of EMOJI_GROUPS[0].emojis.slice(0, RECENT_EMOJIS + 3)) rememberEmoji(emoji);
    rememberEmoji('👍');
    rememberEmoji('🎉');
    rememberEmoji('👍');
    expect(recentEmojis().slice(0, 2)).toEqual(['👍', '🎉']);
    expect(recentEmojis()).toHaveLength(RECENT_EMOJIS);
    localStorage.setItem('aibridge:officeEmoji', '["nope", 5, "👍"]');
    expect(recentEmojis()).toEqual(['👍']);
    localStorage.setItem('aibridge:officeEmoji', '{');
    expect(recentEmojis()).toEqual([]);
  });

  it('puts one where the caret is, over what is selected', () => {
    expect(insertEmoji('günaydın', 3, 3, '☕')).toEqual({ text: 'gün☕aydın', caret: 4 });
    expect(insertEmoji('a b', 1, 3, '🎉')).toEqual({ text: 'a🎉', caret: 3 });
  });

  it('stays open for more than one, goes on by keyboard and closes when the line is sent', async () => {
    const { say, input, toggle } = renderChat();
    fireEvent.change(input, { target: { value: 'Selam ' } });
    fireEvent.click(toggle);
    const cells = () => Array.from(screen.getByRole('dialog').querySelectorAll<HTMLButtonElement>('[data-emoji]'));
    fireEvent.click(cells().find(cell => cell.dataset.emoji === '👋')!);
    fireEvent.click(cells().find(cell => cell.dataset.emoji === '☕')!);
    expect(input.value).toBe('Selam 👋☕');
    cells()[0].focus();
    fireEvent.keyDown(cells()[0], { key: 'ArrowDown' });
    expect(document.activeElement).toBe(cells()[EMOJI_COLUMNS]);
    fireEvent.submit(input.form!);
    await waitFor(() => expect(say).toHaveBeenCalledWith('Selam 👋☕'));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('closes with Escape and gives the box the focus back', () => {
    const { input, toggle } = renderChat();
    fireEvent.click(toggle);
    fireEvent.keyDown(screen.getByRole('dialog').querySelector('[data-emoji]')!, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(input);
  });
});
