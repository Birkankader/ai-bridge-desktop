import { describe, expect, it } from 'vitest';
import type { BitbucketDiff } from '@/shared';
import { KINDS, anchorSide, codeAround, draftLine, draftPath, groupByFile, kindCounts, kindOf, openDrafts, shownText } from '../draftList';
import type { Draft } from '../reviewDrafts';

const draft = (id: number, severity: string | undefined, path?: string, line?: number, extra: Partial<Draft> = {}): Draft => ({
  id, text: `draft ${id}`, severity, anchor: path ? { path, line } : undefined, selected: false, posted: false, ...extra,
});

describe('the kinds of a finding', () => {
  it('knows bug, risk, nit and unused, and counts any other word of the reviewer as a small thing, as the core does', () => {
    expect(['bug', 'risk', 'nit', 'unused', 'major', undefined].map(kindOf)).toEqual(['bug', 'risk', 'nit', 'unused', 'nit', 'nit']);
    expect([...KINDS]).toEqual(['bug', 'risk', 'nit', 'unused']);
  });

  it('counts only what is still a finding: neither posted nor discarded', () => {
    const drafts = [draft(1, 'bug'), draft(2, 'bug', undefined, undefined, { posted: true }), draft(3, 'nit', undefined, undefined, { discarded: true }), draft(4, 'nit'), draft(5, 'unused')];
    expect(openDrafts(drafts).map(each => each.id)).toEqual([1, 4, 5]);
    expect(kindCounts(openDrafts(drafts))).toEqual({ bug: 1, risk: 0, nit: 1, unused: 1 });
  });
});

describe('grouping the findings by file', () => {
  it('puts the ones on the whole pull request first, then the file with the worst finding, and in a file the worst first, then by line', () => {
    const groups = groupByFile([
      draft(1, 'nit', 'src/b.rs', 3),
      draft(2, 'nit'),
      draft(3, 'risk', 'src/a.rs', 40),
      draft(4, 'bug', 'src/c.rs', 9),
      draft(5, 'risk', 'src/a.rs', 12),
      draft(6, 'nit', 'src/c.rs', 2),
    ]);
    expect(groups.map(group => group.path)).toEqual([null, 'src/c.rs', 'src/a.rs', 'src/b.rs']);
    expect(groups.map(group => group.drafts.map(each => each.id))).toEqual([[2], [4, 6], [5, 3], [1]]);
  });

  it('lists a draft on a file the diff does not have under that file, not on the pull request as a whole', () => {
    const groups = groupByFile([
      draft(1, 'nit'),
      draft(2, 'risk', 'src/a.rs', 4),
      draft(3, 'bug', undefined, undefined, { text: 'src/b.rs:9: races', place: { path: 'src/b.rs', line: 9 } }),
      draft(4, 'bug', undefined, undefined, { text: 'src/b.rs:2: leaks', place: { path: 'src/b.rs', line: 2 } }),
    ]);
    expect(groups.map(group => [group.path, group.inDiff])).toEqual([[null, false], ['src/b.rs', false], ['src/a.rs', true]]);
    expect(groups[1].drafts.map(each => each.id)).toEqual([4, 3]);
    expect(draftPath(groups[1].drafts[0])).toBe('src/b.rs');
  });

  it('shows the text of a draft outside the diff without the place written at its start', () => {
    const place = { path: 'src/b.rs', line: 9 };
    expect(shownText({ text: 'src/b.rs:9: races', place })).toBe('races');
    expect(shownText({ text: 'src/b.rs: races', place: { path: 'src/b.rs' } })).toBe('races');
    // On a line of a file of the diff that the diff does not show: anchored at the file.
    const hidden = { text: 'src/b.rs:9: races', place, anchor: { path: 'src/b.rs' } };
    expect(shownText(hidden)).toBe('races');
    expect(draftLine(hidden)).toBe(9);
    // Edited away, or with no place written: the text as it is.
    expect(shownText({ text: 'races, src/b.rs:9', place })).toBe('races, src/b.rs:9');
    expect(shownText({ text: 'src/b.rs:9: races', anchor: { path: 'src/b.rs', line: 9 } })).toBe('src/b.rs:9: races');
    expect(shownText({ text: 'plain' })).toBe('plain');
  });

  it('puts the file with more findings first between files alike, then goes by path, and keeps a discarded draft in its place', () => {
    const groups = groupByFile([
      draft(1, 'risk', 'src/z.rs', 1),
      draft(2, 'risk', 'src/y.rs', 1),
      draft(3, 'risk', 'src/x.rs', 1),
      draft(4, 'nit', 'src/x.rs', 2, { discarded: true }),
    ]);
    expect(groups.map(group => group.path)).toEqual(['src/x.rs', 'src/y.rs', 'src/z.rs']);
    expect(groups[0].drafts.map(each => each.id)).toEqual([3, 4]);
  });
});

describe('the code of a finding', () => {
  const diff: BitbucketDiff = { diffs: [{
    source: { toString: 'src/a.rs' }, destination: { toString: 'src/a.rs' },
    hunks: [{ sourceLine: 1, sourceSpan: 6, destinationLine: 1, destinationSpan: 6, segments: [
      { type: 'CONTEXT', lines: [1, 2, 3, 4].map(n => ({ source: n, destination: n, line: `line ${n}` })) },
      { type: 'REMOVED', lines: [{ source: 5, destination: 5, line: 'old();' }] },
      { type: 'ADDED', lines: [{ source: 6, destination: 5, line: 'new();' }] },
      { type: 'CONTEXT', lines: [{ source: 6, destination: 6, line: 'end' }] },
    ] }],
  }] };

  it('takes the line and up to three on each side from its hunk, on the side the anchor names', () => {
    const added = codeAround(diff, { path: 'src/a.rs', line: 5, lineType: 'ADDED', fileType: 'TO' })!;
    expect(added.map(line => `${line.type}:${line.text}${line.hit ? '*' : ''}`))
      .toEqual(['CONTEXT:line 3', 'CONTEXT:line 4', 'REMOVED:old();', 'ADDED:new();*', 'CONTEXT:end']);
    expect(added.find(line => line.hit)).toMatchObject({ destination: 5, source: undefined });

    // The line says what it said when the draft was written; another one with its number is not it.
    expect(codeAround(diff, { path: 'src/a.rs', line: 5, lineType: 'ADDED', fileType: 'TO' }, 3, added.find(line => line.hit)!.text.trim())).toEqual(added);
    expect(codeAround(diff, { path: 'src/a.rs', line: 5, lineType: 'ADDED', fileType: 'TO' }, 3, 'something else')).toBeNull();
    const removed = codeAround(diff, { path: 'src/a.rs', line: 5, lineType: 'REMOVED', fileType: 'FROM' }, 1)!;
    expect(removed.map(line => `${line.text}${line.hit ? '*' : ''}`)).toEqual(['line 4', 'old();*', 'new();']);
    // An unchanged line named on the old side is found by its old number.
    expect(codeAround(diff, { path: 'src/a.rs', line: 2, lineType: 'CONTEXT', fileType: 'FROM' }, 0)!.map(line => line.text)).toEqual(['line 2']);
  });

  it('has nothing for a whole file, a line the diff left out, or a file it does not hold', () => {
    expect(codeAround(diff, { path: 'src/a.rs' })).toBeNull();
    expect(codeAround(diff, { path: 'src/a.rs', line: 80 })).toBeNull();
    expect(codeAround(diff, { path: 'src/b.rs', line: 2 })).toBeNull();
    expect(codeAround(undefined, { path: 'src/a.rs', line: 2 })).toBeNull();
  });

  it('reads a removed line, or one named from the old file, as the old side', () => {
    expect(anchorSide({ path: 'a', line: 1, lineType: 'REMOVED' })).toBe('old');
    expect(anchorSide({ path: 'a', line: 1, lineType: 'CONTEXT', fileType: 'FROM' })).toBe('old');
    expect(anchorSide({ path: 'a', line: 1, lineType: 'ADDED', fileType: 'TO' })).toBe('new');
    expect(anchorSide({ path: 'a', line: 1 })).toBe('new');
  });
});
