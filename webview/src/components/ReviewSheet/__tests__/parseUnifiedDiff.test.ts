import { describe, expect, it } from 'vitest';
import { cardsFromStructuredPatch, parseUnifiedDiff } from '../diffRows';
import { highlightStreams, tokenStyle } from '../diffHighlight';

const diff = [
  'diff --git a/a.ts b/a.ts',
  'index 1111111..2222222 100644',
  '--- a/a.ts',
  '+++ b/a.ts',
  '@@ -1,3 +1,3 @@ function head',
  ' one',
  '-two',
  '+TWO',
  ' three',
  '@@ -10 +10,2 @@',
  ' ten',
  '+@@ -1,1 +1,1 @@ looks like a header',
  '',
].join('\n');

describe('parseUnifiedDiff', () => {
  it('reads each hunk by the counts of its header', () => {
    const hunks = parseUnifiedDiff(diff);

    expect(hunks).toHaveLength(2);
    expect(hunks[0]).toMatchObject({ oldStart: 1, oldLines: 3, newStart: 1, newLines: 3 });
    expect(hunks[0].lines).toEqual([' one', '-two', '+TWO', ' three']);
    expect(hunks[1]).toMatchObject({ oldStart: 10, oldLines: 1, newStart: 10, newLines: 2 });
  });

  it('keeps a changed line that looks like a hunk header as the line it is', () => {
    expect(parseUnifiedDiff(diff)[1].lines).toEqual([' ten', '+@@ -1,1 +1,1 @@ looks like a header']);
  });

  it('keeps the no-newline marker with its hunk, and the cards leave it out', () => {
    const hunks = parseUnifiedDiff('@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n');

    expect(hunks[0].lines).toEqual(['-a', '\\ No newline at end of file', '+b', '\\ No newline at end of file']);
    expect(cardsFromStructuredPatch(hunks)[0].rows.map((row) => row.text)).toEqual(['a', 'b']);
  });

  it('finds no hunks in what git says of a binary file', () => {
    expect(parseUnifiedDiff('diff --git a/x b/x\nBinary files a/x and b/x differ\n')).toEqual([]);
  });

  it('draws with real line numbers', () => {
    const rows = cardsFromStructuredPatch(parseUnifiedDiff(diff))[0].rows;

    expect(rows.map((row) => [row.kind, row.oldNo, row.newNo])).toEqual([
      ['context', 1, 1], ['del', 2, null], ['add', null, 2], ['context', 3, 3],
    ]);
  });
});

describe('syntax colour of a card', () => {
  const row = (kind: 'context' | 'add' | 'del', text: string) => ({ kind, oldNo: 1, newNo: 1, text });

  it('colours the new text and the old text apart, so a removed line does not break the grammar', () => {
    const streams = highlightStreams({ rows: [row('context', 'a'), row('del', 'b'), row('add', 'c'), row('context', 'd')] });

    expect(streams).toEqual([
      { positions: [0, 2, 3], code: 'a\nc\nd' },
      { positions: [0, 1, 3], code: 'a\nb\nd' },
    ]);
  });

  it('needs one stream when the card only adds or only removes', () => {
    expect(highlightStreams({ rows: [row('add', 'x')] })).toEqual([{ positions: [0], code: 'x' }]);
    expect(highlightStreams({ rows: [row('del', 'x')] })).toEqual([{ positions: [0], code: 'x' }]);
  });

  it('keeps the theme variables and gives React the font keys it knows', () => {
    expect(tokenStyle({ color: '#111', '--shiki-dark': '#eee', 'font-style': 'italic' })).toEqual({
      color: '#111', '--shiki-dark': '#eee', fontStyle: 'italic',
    });
    expect(tokenStyle(undefined)).toBeUndefined();
  });
});
