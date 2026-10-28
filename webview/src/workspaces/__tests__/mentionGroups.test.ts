import { describe, expect, it } from 'vitest';
import {
  UNLINKED_PROJECT_CAP,
  joinProjectPath,
  mentionGroupsOf,
  mentionPath,
  pickUnlinkedCandidates,
} from '../mentionGroups';
import { buildProjects } from '../projectTags';

const known = (name: string, daysAgo: number, root = '/work') => ({
  path: `${root}/${name}`,
  name,
  lastModified: new Date(Date.UTC(2026, 9, 27) - daysAgo * 86_400_000).toISOString(),
});

describe('pickUnlinkedCandidates', () => {
  it('leaves out the chat\'s own projects', () => {
    const picked = pickUnlinkedCandidates([known('a', 1), known('b', 2), known('c', 3)], [], ['/work/a', '/work/b']);
    expect(picked.map((p) => p.name)).toEqual(['c']);
  });

  it('puts pinned projects first and then the most recently used', () => {
    const picked = pickUnlinkedCandidates(
      [known('old', 30), known('new', 1), known('pinned-old', 90), known('mid', 10)],
      ['/work/pinned-old'],
      [],
    );
    expect(picked.map((p) => p.name)).toEqual(['pinned-old', 'new', 'mid', 'old']);
  });

  it('caps how many projects are searched', () => {
    const many = Array.from({ length: 12 }, (_, i) => known(`p${i}`, i));
    expect(pickUnlinkedCandidates(many, [], [])).toHaveLength(UNLINKED_PROJECT_CAP);
    expect(pickUnlinkedCandidates(many, [], [], 2).map((p) => p.name)).toEqual(['p0', 'p1']);
  });

  it('compares paths the way the rest of the app does (Windows case and separators)', () => {
    const picked = pickUnlinkedCandidates(
      [{ path: 'D:\\Projects\\Site', name: 'Site', lastModified: '2026-10-01T00:00:00Z' }],
      [],
      ['d:/projects/site/'],
    );
    expect(picked).toEqual([]);
  });

  it('does not mutate the list it was given', () => {
    const list = [known('b', 5), known('a', 1)];
    pickUnlinkedCandidates(list, [], []);
    expect(list.map((p) => p.name)).toEqual(['b', 'a']);
  });
});

describe('paths a mention inserts', () => {
  const [main, linked] = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\site']);
  const [, posixLinked] = buildProjects(['/home/me/main', '/home/me/site']);

  it('keeps the main project\'s files in the relative form they always had', () => {
    expect(mentionPath(main, 'src/App.tsx')).toBe('src/App.tsx');
    expect(mentionPath(undefined, 'src/App.tsx')).toBe('src/App.tsx');
  });

  it('writes a linked project\'s files as absolute paths, with the separator its root uses', () => {
    expect(mentionPath(linked, 'src/data/projects.ts')).toBe('D:\\Projects\\site\\src\\data\\projects.ts');
    expect(mentionPath(posixLinked, 'src/data/projects.ts')).toBe('/home/me/site/src/data/projects.ts');
  });

  it('joinProjectPath tolerates a trailing separator and a leading slash', () => {
    expect(joinProjectPath('/a/b/', '/c/d.ts')).toBe('/a/b/c/d.ts');
    expect(joinProjectPath('C:\\a\\', 'c/d.ts')).toBe('C:\\a\\c\\d.ts');
  });
});

describe('mentionGroupsOf', () => {
  const [a, b, c] = buildProjects(['/a', '/b', '/c']);

  it('marks where the results change project', () => {
    const groups = mentionGroupsOf([{ project: a }, { project: a }, { project: b }, { project: c, requiresLink: true }, { project: c, requiresLink: true }]);
    expect(groups).toEqual([
      { project: a, inChat: true, start: 0, count: 2 },
      { project: b, inChat: true, start: 2, count: 1 },
      { project: c, inChat: false, start: 3, count: 2 },
    ]);
  });

  it('is empty for results that carry no project (a menu over one project)', () => {
    expect(mentionGroupsOf([{}, {}])).toEqual([]);
  });
});
