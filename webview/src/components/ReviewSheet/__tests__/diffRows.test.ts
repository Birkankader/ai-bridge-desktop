/**
 * The cards the review sheet draws, built from the same blocks the decisions
 * are keyed on.
 *
 * What matters here is that a card is exactly one decision, that no line is ever
 * drawn twice, and that the numbers on screen are the numbers in the files.
 */
import { describe, it, expect } from 'vitest';
import { parseDiffFromFile } from '@pierre/diffs';
import { changeBlocksOf } from '@/pages/DiffPage/changeBlocks';
import {
  buildDiffCards,
  cardsFromSnippets,
  cardsFromStructuredPatch,
  countChanges,
  diffOfTexts,
  isStructuredPatch,
} from '../diffRows';

const file = (rows: string[]) => rows.map((row) => `${row}\n`).join('');
const numbered = (count: number, prefix = 'line') => Array.from({ length: count }, (_, i) => `${prefix} ${i + 1}`);

describe('buildDiffCards', () => {
  it('draws one card per change block, numbered like the decisions', () => {
    const before = file(numbered(30));
    const after = file(numbered(30).map((row, i) => (i === 4 || i === 24 ? `${row} changed` : row)));

    const diff = diffOfTexts('a.ts', before, after);
    const cards = buildDiffCards(diff);

    expect(cards.map((c) => c.block.index)).toEqual(changeBlocksOf(diff).map((b) => b.index));
    expect(cards).toHaveLength(2);
  });

  it('carries the line numbers of both files and the text without its terminator', () => {
    const before = file(['one', 'two', 'three', 'four']);
    const after = file(['one', 'TWO', 'three', 'four']);

    const [card] = buildDiffCards(diffOfTexts('a.ts', before, after));

    expect(card.rows).toEqual([
      { kind: 'context', oldNo: 1, newNo: 1, text: 'one' },
      { kind: 'del', oldNo: 2, newNo: null, text: 'two' },
      { kind: 'add', oldNo: null, newNo: 2, text: 'TWO' },
      { kind: 'context', oldNo: 3, newNo: 3, text: 'three' },
      { kind: 'context', oldNo: 4, newNo: 4, text: 'four' },
    ]);
    expect(card).toMatchObject({ added: 1, removed: 1, line: 2, lineIsRemoved: false });
  });

  it('keeps three lines of context either side of a block, no more', () => {
    const before = file(numbered(40));
    const after = file(numbered(40).map((row, i) => (i === 20 ? 'changed' : row)));

    const [card] = buildDiffCards(diffOfTexts('a.ts', before, after));

    expect(card.rows.filter((r) => r.kind === 'context')).toHaveLength(6);
    expect(card.rows[0].newNo).toBe(18);
    expect(card.rows[card.rows.length - 1].newNo).toBe(24);
  });

  it('never draws a line twice when two blocks sit close together', () => {
    const before = file(numbered(30));
    // Two changes with four unchanged lines between them.
    const after = file(numbered(30).map((row, i) => (i === 10 || i === 15 ? `${row} changed` : row)));

    const cards = buildDiffCards(diffOfTexts('a.ts', before, after));
    const drawn = cards.flatMap((c) => c.rows.filter((r) => r.kind === 'context').map((r) => r.newNo));

    expect(cards).toHaveLength(2);
    expect(new Set(drawn).size).toBe(drawn.length);
    // The four lines between the blocks are all shown, split between the two cards.
    expect([12, 13, 14, 15].every((n) => drawn.includes(n))).toBe(true);
  });

  it('names a block that only removes lines by where they were', () => {
    const before = file(['a', 'b', 'c', 'd']);
    const after = file(['a', 'd']);

    const [card] = buildDiffCards(diffOfTexts('a.ts', before, after));

    expect(card).toMatchObject({ added: 0, removed: 2, lineIsRemoved: true, line: 2 });
    expect(card.rows.filter((r) => r.kind === 'del').map((r) => r.oldNo)).toEqual([2, 3]);
  });

  it('draws a new file as one card of additions', () => {
    const [card] = buildDiffCards(diffOfTexts('new.ts', '', file(['a', 'b'])));

    expect(card.rows.every((r) => r.kind === 'add')).toBe(true);
    expect(card.rows.map((r) => r.newNo)).toEqual([1, 2]);
  });

  it('reads CRLF files without a carriage return on the text', () => {
    const [card] = buildDiffCards(diffOfTexts('a.ts', 'a\r\nb\r\n', 'a\r\nB\r\n'));

    expect(card.rows.map((r) => r.text)).toEqual(['a', 'b', 'B']);
  });

  it('has nothing to draw for a change that changes nothing', () => {
    expect(buildDiffCards(diffOfTexts('a.ts', 'same\n', 'same\n'))).toEqual([]);
  });
});

describe('countChanges', () => {
  it('counts the added and removed lines of the whole change', () => {
    const before = file(numbered(20));
    const after = file([...numbered(20).slice(0, 5), 'x', 'y', ...numbered(20).slice(7)]);

    expect(countChanges(before, after)).toEqual({ added: 2, removed: 2 });
  });
});

describe('cardsFromStructuredPatch', () => {
  const patch = [
    { oldStart: 10, oldLines: 3, newStart: 10, newLines: 4, lines: [' keep', '-old', '+new', '+extra', ' tail'] },
  ];

  it('uses the CLI record: its lines, with the numbers it computed', () => {
    const [card] = cardsFromStructuredPatch(patch);

    expect(card.rows).toEqual([
      { kind: 'context', oldNo: 10, newNo: 10, text: 'keep' },
      { kind: 'del', oldNo: 11, newNo: null, text: 'old' },
      { kind: 'add', oldNo: null, newNo: 11, text: 'new' },
      { kind: 'add', oldNo: null, newNo: 12, text: 'extra' },
      { kind: 'context', oldNo: 12, newNo: 13, text: 'tail' },
    ]);
    expect(card).toMatchObject({ added: 2, removed: 1, line: 11 });
  });

  it('draws one card per hunk, in order', () => {
    const second = { oldStart: 40, oldLines: 1, newStart: 41, newLines: 1, lines: ['-a', '+b'] };

    const cards = cardsFromStructuredPatch([...patch, second]);

    expect(cards.map((c) => c.block.index)).toEqual([0, 1]);
    expect(cards[1].rows[1]).toMatchObject({ kind: 'add', newNo: 41 });
  });

  it('skips the "no newline" marker', () => {
    const [card] = cardsFromStructuredPatch([
      { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ['-a', '\\ No newline at end of file', '+b'] },
    ]);

    expect(card.rows.map((r) => r.kind)).toEqual(['del', 'add']);
  });

  it('only trusts a value that has the shape of a patch', () => {
    expect(isStructuredPatch(patch)).toBe(true);
    expect(isStructuredPatch([])).toBe(false);
    expect(isStructuredPatch('nope')).toBe(false);
    expect(isStructuredPatch([{ lines: [] }])).toBe(false);
  });
});

describe('cardsFromSnippets', () => {
  it('diffs the two strings and leaves line numbers off, since where they sit is not known', () => {
    const cards = cardsFromSnippets('const a = 1;', 'const a = 2;');

    expect(cards).toHaveLength(1);
    expect(cards[0].rows.map((r) => [r.kind, r.oldNo, r.newNo])).toEqual([
      ['del', null, null],
      ['add', null, null],
    ]);
  });

  it('numbers the cards from where the previous edit stopped', () => {
    const cards = cardsFromSnippets('a', 'b', 3);

    expect(cards[0].block.index).toBe(3);
  });
});

// The renderer's own parse is what the blocks come from; keep the tests honest about that.
describe('block alignment', () => {
  it('lines up with changeBlocksOf for a diff parsed by the library', () => {
    const diff = parseDiffFromFile({ name: 'a', contents: 'a\nb\nc\n' }, { name: 'a', contents: 'a\nB\nc\n' });

    expect(buildDiffCards(diff).map((c) => c.block)).toEqual(changeBlocksOf(diff));
  });
});
