import { describe, expect, it } from 'vitest';
import {
  PROJECT_TAG_PALETTE,
  buildProjects,
  glyphColorsFor,
  projectLabels,
  projectTagColor,
  projectsOfWorkspace,
} from '../projectTags';

describe('tag colours', () => {
  it('starts with the brief\'s three, in order', () => {
    expect(projectTagColor(0)).toMatchObject({ fg: '#17523F', bg: '#E2EFEA' });
    expect(projectTagColor(1)).toMatchObject({ fg: '#1E5A85', bg: '#E4EEF6' });
    expect(projectTagColor(2)).toMatchObject({ fg: '#6B4A12', bg: '#F4ECDD' });
  });

  it('repeats the palette past its end instead of running out', () => {
    const size = PROJECT_TAG_PALETTE.length;
    expect(projectTagColor(size)).toEqual(projectTagColor(0));
    expect(projectTagColor(size + 1)).toEqual(projectTagColor(1));
    expect(projectTagColor(-1)).toEqual(projectTagColor(size - 1));
  });

  it('paints the glyph with the main project in front and the first linked one behind', () => {
    expect(glyphColorsFor(2)).toEqual({ front: '#1F6B57', back: '#1E5A85' });
    expect(glyphColorsFor(1)).toEqual({ front: '#1F6B57', back: '#1F6B57' });
  });
});

describe('assigning colours to a workspace\'s projects', () => {
  const paths = ['D:\\ai-bridge', 'D:\\site', 'D:\\postkit'];

  it('gives the main project the first colour and the linked ones the rest, in their order', () => {
    const projects = buildProjects(paths);
    expect(projects.map((p) => [p.name, p.colorIndex, p.isMain])).toEqual([
      ['ai-bridge', 0, true],
      ['site', 1, false],
      ['postkit', 2, false],
    ]);
  });

  it('is stable: the same list always gives the same colours, and adding a project at the end changes none', () => {
    const before = buildProjects(paths);
    expect(buildProjects(paths)).toEqual(before);
    const after = buildProjects([...paths, 'D:\\extra']);
    expect(after.slice(0, 3)).toEqual(before);
    expect(after[3].colorIndex).toBe(3);
  });

  it('keeps one entry (and its first colour) for a path listed twice or spelled two ways', () => {
    const projects = buildProjects(['D:\\ai-bridge', 'D:\\site', 'd:/AI-BRIDGE/', 'D:\\postkit']);
    expect(projects.map((p) => p.name)).toEqual(['ai-bridge', 'site', 'postkit']);
    expect(projects.map((p) => p.colorIndex)).toEqual([0, 1, 2]);
  });

  it('reads a workspace as its main project followed by the linked ones', () => {
    const projects = projectsOfWorkspace({ mainProject: '/a/main', linkedProjects: ['/a/one', '/a/two'] });
    expect(projects.map((p) => p.path)).toEqual(['/a/main', '/a/one', '/a/two']);
    expect(projects[0].isMain).toBe(true);
    expect(projects.slice(1).every((p) => !p.isMain)).toBe(true);
  });

  it('adds the parent folder to names that would otherwise read the same', () => {
    expect(projectLabels(['/work/app', '/play/app', '/work/site'])).toEqual(['app (work)', 'app (play)', 'site']);
  });
});
