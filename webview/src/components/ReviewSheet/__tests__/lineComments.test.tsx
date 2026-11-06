import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { INSERT_INTO_COMPOSER_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';
import { CommentableDiffCards } from '../DiffCards';
import { cardsFromSnippets, cardsFromStructuredPatch } from '../diffRows';
import { composeLineComment } from '../lineNotes';

const cards = cardsFromStructuredPatch([
  { oldStart: 4, oldLines: 2, newStart: 4, newLines: 2, lines: [' keep', '-old line', '+new line'] },
]);

function captureInserts() {
  const inserted: string[] = [];
  const listener = (event: Event) => inserted.push((event as CustomEvent<{ text: string }>).detail.text);
  window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
  return { inserted, stop: () => window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener) };
}

describe('composeLineComment', () => {
  const t = i18n.getFixedT('en', 'review');
  const anchor = { side: 'new' as const, line: 12, excerpt: '  const a = 1;  ' };

  it('names the file, the line and what the line said', () => {
    expect(composeLineComment(t, 'src/a.ts', anchor, ' use b ')).toBe('On line 12 of src/a.ts ("const a = 1;"): use b');
  });

  it('says when the line was removed', () => {
    expect(composeLineComment(t, 'src/a.ts', { ...anchor, side: 'old' }, 'why?')).toBe('On removed line 12 of src/a.ts ("const a = 1;"): why?');
  });

  it('names a line with no number by its text alone', () => {
    expect(composeLineComment(t, 'src/a.ts', { ...anchor, line: -7 }, 'x')).toBe('On src/a.ts ("const a = 1;"): x');
  });
});

describe('a comment on a line of a diff already made', () => {
  afterEach(() => vi.restoreAllMocks());

  it('goes into the composer, and the box closes', () => {
    const capture = captureInserts();
    render(<CommentableDiffCards cards={cards} filePath="src/a.ts" />);

    // The card action starts a comment on the added line, even when a deletion precedes it.
    fireEvent.click(screen.getByRole('button', { name: 'Comment on a line' }));
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'not like this' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add to chat' }));

    expect(capture.inserted).toHaveLength(1);
    expect(capture.inserted[0]).toContain('On line 5 of src/a.ts ("new line"): not like this');
    expect(screen.queryByRole('textbox')).toBeNull();
    capture.stop();
  });

  it('can be written on a removed line and on an unchanged one', () => {
    render(<CommentableDiffCards cards={cards} filePath="src/a.ts" />);

    expect(screen.getByRole('button', { name: 'Comment on line 4' })).toBeInTheDocument();
    // The removed line and the added one both count from 5, each in its own file.
    expect(screen.getAllByRole('button', { name: 'Comment on line 5' })).toHaveLength(2);
  });

  it('can be written on a line with no number', () => {
    const capture = captureInserts();
    const snippet = cardsFromSnippets('old\n', 'new\n');
    render(<CommentableDiffCards cards={snippet} filePath="src/a.ts" numbered={false} />);

    const buttons = screen.getAllByRole('button', { name: 'Comment on this line' });
    fireEvent.click(buttons[buttons.length - 1]);
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'hm' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add to chat' }));

    expect(capture.inserted[0]).toBe('On src/a.ts ("new"): hm');
    capture.stop();
  });

  it('closes on Escape with nothing sent', () => {
    const capture = captureInserts();
    render(<CommentableDiffCards cards={cards} filePath="src/a.ts" />);

    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 4' }));
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'never mind' } });
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Escape' });

    expect(screen.queryByRole('textbox')).toBeNull();
    expect(capture.inserted).toEqual([]);
    capture.stop();
  });

  it('sends nothing without text', () => {
    render(<CommentableDiffCards cards={cards} filePath="src/a.ts" />);

    fireEvent.click(screen.getByRole('button', { name: 'Comment on line 4' }));

    expect(screen.getByRole('button', { name: 'Add to chat' })).toBeDisabled();
  });
});
