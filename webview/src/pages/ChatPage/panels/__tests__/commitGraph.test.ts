import { describe, expect, it } from 'vitest';
import { commitGraph, filePatches } from '../commitGraph';

const c = (sha: string, ...parents: string[]) => ({ sha, parents });

describe('commitGraph', () => {
  it('keeps a straight history in one lane, open at its end while there is more', () => {
    expect(commitGraph([c('c', 'b'), c('b', 'a')])).toEqual([
      { lane: 0, from: [], to: [0], past: [] },
      { lane: 0, from: [0], to: [0], past: [] },
    ]);
  });

  it('draws a merged branch in a lane of its own that meets the other where it began', () => {
    expect(commitGraph([c('m', 'b', 's'), c('s', 'a'), c('b', 'a'), c('a')])).toEqual([
      { lane: 0, from: [], to: [0, 1], past: [] },
      { lane: 1, from: [1], to: [1], past: [0] },
      { lane: 0, from: [0], to: [1], past: [1] },
      { lane: 1, from: [1], to: [], past: [] },
    ]);
  });

  it('uses a lane again once its line has ended', () => {
    const rows = commitGraph([c('m', 'b', 's'), c('s'), c('b', 'a', 't'), c('t'), c('a')]);
    expect(rows.map((row) => row.lane)).toEqual([0, 1, 0, 1, 0]);
  });
});

describe('filePatches', () => {
  const diff = [
    'diff --git a/a.txt b/a.txt', 'index 1..2 100644', '--- a/a.txt', '+++ b/a.txt', '@@ -1 +1,2 @@', ' one', '+diff --git is only text here',
    'diff --git a/old name.ts b/new name.ts', 'similarity index 100%', 'rename from old name.ts', 'rename to new name.ts',
    'diff --git a/çay.png b/çay.png', 'new file mode 100644', 'Binary files /dev/null and b/çay.png differ',
    'diff --git a/gone.ts b/gone.ts', 'deleted file mode 100644', '--- a/gone.ts', '+++ /dev/null', '@@ -1 +0,0 @@', '-rename to nothing', '',
  ].join('\n');

  it('cuts a commit into its files and says what became of each', () => {
    expect(filePatches(diff).map(({ path, before, kind }) => ({ path, before, kind }))).toEqual([
      { path: 'a.txt', before: null, kind: 'changed' },
      { path: 'new name.ts', before: 'old name.ts', kind: 'renamed' },
      { path: 'çay.png', before: null, kind: 'added' },
      { path: 'gone.ts', before: null, kind: 'deleted' },
    ]);
    expect(filePatches(diff).map((file) => file.diff).join('')).toBe(diff);
    expect(filePatches('')).toEqual([]);
  });
});
