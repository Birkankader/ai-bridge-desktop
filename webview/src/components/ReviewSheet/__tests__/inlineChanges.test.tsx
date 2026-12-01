import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import { DiffCards } from '../DiffCards';
import { cardsFromStructuredPatch, type DiffRow } from '../diffRows';
import { changedRanges, inlineChangesOf, markPieces } from '../inlineChanges';

/** The text of each range, so a case reads as the words it marks. */
function words(text: string, ranges: ReadonlyArray<{ start: number; end: number }>): string[] {
  return ranges.map((range) => text.slice(range.start, range.end));
}

function row(kind: DiffRow['kind'], text: string): DiffRow {
  return { kind, oldNo: kind === 'add' ? null : 1, newNo: kind === 'del' ? null : 1, text };
}

describe('changedRanges', () => {
  it('marks only what changed inside a line edited in place', () => {
    const before = "import { useState } from 'react';";
    const after = "import { useCallback, useState } from 'react';";
    const ranges = changedRanges(before, after)!;
    expect(words(before, ranges.old)).toEqual([]);
    expect(words(after, ranges.new)).toEqual(['useCallback, ']);
  });

  it('marks a word replaced on both sides', () => {
    const ranges = changedRanges('const total = a + b;', 'const sum = a + c;')!;
    expect(words('const total = a + b;', ranges.old)).toEqual(['total', 'b']);
    expect(words('const sum = a + c;', ranges.new)).toEqual(['sum', 'c']);
  });

  it('marks the space between two changed words with them', () => {
    const ranges = changedRanges('call(one two)', 'call(three four)')!;
    expect(words('call(one two)', ranges.old)).toEqual(['one two']);
    expect(words('call(three four)', ranges.new)).toEqual(['three four']);
  });

  it('marks nothing in two lines that only share a little', () => {
    expect(changedRanges('return render(<App />);', 'export default config;')).toBeNull();
  });

  it('marks nothing when nothing inside differs, and compares no line too long to be worth it', () => {
    expect(changedRanges('same', 'same')).toBeNull();
    expect(changedRanges('a '.repeat(400), 'b '.repeat(400))).toBeNull();
  });
});

describe('inlineChangesOf', () => {
  it('pairs a run of removed lines with the run of added lines right after it, in order', () => {
    const rows = [
      row('context', 'keep'),
      row('del', 'let a = 1;'),
      row('del', 'let b = 2;'),
      row('add', 'let a = 10;'),
      row('add', 'let b = 20;'),
      row('add', 'let c = 30;'),
      row('context', 'keep'),
    ];
    const marks = inlineChangesOf(rows);
    expect(words('let a = 1;', marks.get(1)!)).toEqual(['1']);
    expect(words('let a = 10;', marks.get(3)!)).toEqual(['10']);
    expect(words('let b = 20;', marks.get(4)!)).toEqual(['20']);
    // The third added line has no removed line to pair with: it is only added.
    expect(marks.has(5)).toBe(false);
    expect([...marks.keys()].sort()).toEqual([1, 2, 3, 4]);
  });

  it('pairs nothing for lines only removed or only added', () => {
    expect(inlineChangesOf([row('add', 'x'), row('context', 'y'), row('del', 'z')]).size).toBe(0);
  });
});

describe('markPieces', () => {
  it('cuts the syntax tokens where a range starts and ends, keeping each token\'s style', () => {
    const pieces = markPieces([{ content: 'const ', style: 'k' }, { content: 'total', style: 'v' }, { content: ' = 1;', style: 'p' }], [{ start: 8, end: 12 }]);
    expect(pieces).toEqual([
      { content: 'const ', style: 'k', changed: false },
      { content: 'to', style: 'v', changed: false },
      { content: 'tal', style: 'v', changed: true },
      { content: ' ', style: 'p', changed: true },
      { content: '= 1;', style: 'p', changed: false },
    ]);
    expect(pieces.map((piece) => piece.content).join('')).toBe('const total = 1;');
  });
});

describe('a diff card', () => {
  it('marks the words that changed in an edited line, and none in a line only added', () => {
    const cards = cardsFromStructuredPatch([
      { oldStart: 1, oldLines: 2, newStart: 1, newLines: 3, lines: [' keep', '-const limit = 5;', '+const limit = 50;', '+const extra = true;'] },
    ]);
    const { container } = render(<DiffCards cards={cards} />);
    const marked = [...container.querySelectorAll('.review-ln .chg')].map((element) => element.textContent);
    expect(marked).toEqual(['5', '50']);
    const removed = container.querySelector('.review-ln.del .c');
    expect(removed?.textContent).toBe('const limit = 5;');
  });
});
