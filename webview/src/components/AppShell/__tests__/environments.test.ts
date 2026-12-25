import { describe, expect, it } from 'vitest';
import type { Project } from '@/hooks/useProjectsList';
import type { Workspace } from '@/workspaces/types';
import { buildEnvironments, environmentHref, environmentIsNamed, environmentMatches, environmentNameHints, findCurrentEnvironment, type Environment } from '../environments';
import { environmentInitials } from '../RailEnvironment';

const project = (name: string, lastModified: string): Project => ({
  name, path: `/work/${name}`, sessionCount: 1, lastModified, createdAt: lastModified,
});
const workspace = (over: Partial<Workspace> = {}): Workspace => ({
  id: 'w1', name: 'Two folders', mainProject: '/work/a', linkedProjects: ['/work/b'],
  readLinkedClaudeMd: true, createdAt: '2026-10-01T00:00:00Z', hidden: false, ...over,
});
const build = (over: Partial<Parameters<typeof buildEnvironments>[0]> = {}) => buildEnvironments({
  projects: [], projectMeta: [], favoritePaths: [], workspaces: [], currentDir: null, currentWorkspaceId: null, ...over,
});

describe('buildEnvironments', () => {
  it('lists workspaces and projects together, the most recently used first', () => {
    const list = build({
      projects: [project('a', '2026-10-10T00:00:00Z'), project('c', '2026-10-20T00:00:00Z')],
      workspaces: [workspace({ mainProject: '/work/b', linkedProjects: ['/work/d'], createdAt: '2026-10-15T00:00:00Z' })],
    });
    expect(list.map((environment) => environment.name)).toEqual(['c', 'Two folders', 'a']);
  });

  it('puts pinned folders first', () => {
    const list = build({
      projects: [project('a', '2026-10-10T00:00:00Z'), project('c', '2026-10-20T00:00:00Z')],
      favoritePaths: ['/work/a'],
    });
    expect(list.map((environment) => environment.name)).toEqual(['a', 'c']);
  });

  it('shows the alias of a folder', () => {
    const [only] = build({ projects: [project('a', '2026-10-10T00:00:00Z')], projectMeta: [{ path: '/work/a', name: 'Alias' }] });
    expect(only.name).toBe('Alias');
  });

  it('lists a folder and a workspace started from it side by side', () => {
    const list = build({ projects: [project('a', '2026-10-10T00:00:00Z')], workspaces: [workspace()] });
    expect(list.map((environment) => environment.key).sort()).toEqual(['p:/work/a', 'w:w1']);
  });

  it('lists a folder that became a workspace once, as the workspace', () => {
    const list = build({ projects: [project('a', '2026-10-10T00:00:00Z')], workspaces: [workspace({ includesProjectChats: true })] });
    expect(list.map((environment) => environment.key)).toEqual(['w:w1']);
    expect(list[0].lastActive).toBe(new Date('2026-10-10T00:00:00Z').getTime());
  });

  it('lists the folder this window stands in even before the project list knows it', () => {
    const list = build({ projects: [project('a', '2026-10-10T00:00:00Z')], currentDir: '/work/new' });
    expect(list.map((environment) => environment.key)).toContain('p:/work/new');
    expect(list.find((environment) => environment.key === 'p:/work/new')?.name).toBe('new');
  });

  it('adds no row for a window in a workspace', () => {
    const list = build({ workspaces: [workspace()], currentDir: '/work/a', currentWorkspaceId: 'w1' });
    expect(list.map((environment) => environment.key)).toEqual(['w:w1']);
  });
});

describe('findCurrentEnvironment', () => {
  const plain = build({ projects: [project('a', '2026-10-10T00:00:00Z')], workspaces: [workspace()] });

  it('is the window\'s workspace when it is in one, and the folder otherwise', () => {
    expect(findCurrentEnvironment(plain, '/work/a', 'w1')?.key).toBe('w:w1');
    expect(findCurrentEnvironment(plain, '/work/a', null)?.key).toBe('p:/work/a');
  });

  it('is the workspace a folder became, while the window has yet to follow it', () => {
    const list = build({ workspaces: [workspace({ includesProjectChats: true })] });
    expect(findCurrentEnvironment(list, '/work/a', null)?.key).toBe('w:w1');
  });

  it('is nothing without a folder', () => {
    expect(findCurrentEnvironment(plain, null, null)).toBeNull();
  });
});

describe('environmentHref and environmentMatches', () => {
  it('leads to a new chat of the folder, or of the workspace', () => {
    const [folder] = build({ projects: [project('a', '2026-10-10T00:00:00Z')] });
    expect(environmentHref(folder)).toBe(`/sessions/new?workingDir=${encodeURIComponent('/work/a')}`);
    const [several] = build({ workspaces: [workspace()] });
    expect(environmentHref(several)).toBe(`/sessions/new?workingDir=${encodeURIComponent('/work/a')}&workspace=w1`);
  });

  it('answers to its name and to any of its folders', () => {
    const [several] = build({ workspaces: [workspace()] });
    expect(environmentMatches(several, 'two')).toBe(true);
    expect(environmentMatches(several, '/work/B')).toBe(true);
    expect(environmentMatches(several, 'nothing')).toBe(false);
    expect(environmentMatches({ ...several, name: 'Işık İzleme' }, 'isik izleme')).toBe(true);
  });

  it('is named by its name, the name of a folder or a path to one, and by no word of the path above them', () => {
    const [several] = build({ workspaces: [workspace()] });
    expect(environmentIsNamed(several, several.name.toUpperCase())).toBe(true);
    expect(environmentIsNamed(several, 'b')).toBe(true);
    expect(environmentIsNamed(several, '\\work\\B')).toBe(true);
    expect(environmentIsNamed(several, 'work')).toBe(false);
    expect(environmentMatches(several, 'work')).toBe(true);
    expect(environmentIsNamed(several, ' ')).toBe(false);
  });
});

const named = (name: string, mainProject: string): Environment => ({
  key: `p:${mainProject}`, name, mainProject, linkedProjects: [], workspace: null, lastActive: 0,
});

describe('environmentNameHints', () => {
  it('names the folder above each of two environments with one name, and nothing for the rest', () => {
    const hints = environmentNameHints([
      named('app', 'D:\\work\\app'), named('App', 'D:\\old\\app'), named('site', '/home/me/site'),
    ]);
    expect(hints.get('p:D:\\work\\app')).toBe('work');
    expect(hints.get('p:D:\\old\\app')).toBe('old');
    expect(hints.has('p:/home/me/site')).toBe(false);
  });

  it('goes up as many folders as it takes to differ', () => {
    const hints = environmentNameHints([named('app', '/a/x/src/app'), named('app', '/b/x/src/app')]);
    expect(hints.get('p:/a/x/src/app')).toBe('a/x/src');
    expect(hints.get('p:/b/x/src/app')).toBe('b/x/src');
  });
});

describe('environmentInitials', () => {
  it('takes the first letter of the first two words', () => {
    expect(environmentInitials('acme-app-map-widget')).toBe('AA');
    expect(environmentInitials('acme_w develop')).toBe('AW');
    expect(environmentInitials('postkit')).toBe('P');
    expect(environmentInitials('çizim.sunucu')).toBe('ÇS');
  });
});
