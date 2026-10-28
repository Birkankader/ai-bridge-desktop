import { describe, expect, it } from 'vitest';
import { countProjectsTouched, groupFilesByProject, projectOfFile } from '../groupByProject';
import { buildProjects } from '../projectTags';

const projects = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website', 'D:\\Projects\\postkit']);
const file = (path: string) => ({ path, added: 1, removed: 0 });

describe('groupFilesByProject (the review sheet and the changes bar)', () => {
  it('groups files under the project that holds them, the main project first', () => {
    const groups = groupFilesByProject(
      [
        file('D:\\Projects\\personel-website\\src\\data\\projects.ts'),
        file('D:\\Projects\\ai-bridge\\README.md'),
        file('D:\\Projects\\personel-website\\src\\data\\more.ts'),
      ],
      projects,
    );
    expect(groups.map((g) => g.project?.name)).toEqual(['ai-bridge', 'personel-website']);
    expect(groups[0].files.map((f) => f.path)).toEqual(['D:\\Projects\\ai-bridge\\README.md']);
    expect(groups[1].files.map((f) => f.path)).toEqual([
      'D:\\Projects\\personel-website\\src\\data\\projects.ts',
      'D:\\Projects\\personel-website\\src\\data\\more.ts',
    ]);
  });

  it('lists only projects that have files', () => {
    const groups = groupFilesByProject([file('D:\\Projects\\postkit\\a.ts')], projects);
    expect(groups.map((g) => g.project?.name)).toEqual(['postkit']);
  });

  it('puts files outside every project in a last group with no project', () => {
    const groups = groupFilesByProject([file('C:\\Users\\me\\.claude\\settings.json'), file('D:\\Projects\\ai-bridge\\a.ts')], projects);
    expect(groups.map((g) => g.project?.name ?? null)).toEqual(['ai-bridge', null]);
  });

  it('reads a relative path as the main project\'s, since that is where the CLI runs', () => {
    expect(projectOfFile('src/App.tsx', projects)?.name).toBe('ai-bridge');
    expect(projectOfFile('/etc/hosts', projects)).toBeNull();
  });

  it('matches by whole segments and ignores case on Windows', () => {
    const groups = groupFilesByProject(
      [file('d:/projects/AI-BRIDGE/a.ts'), file('D:\\Projects\\ai-bridge-old\\b.ts')],
      projects,
    );
    expect(groups.map((g) => [g.project?.name ?? null, g.files.length])).toEqual([['ai-bridge', 1], [null, 1]]);
  });
});

describe('countProjectsTouched', () => {
  it('counts the projects the changes reach, not the files, and not the outside', () => {
    expect(countProjectsTouched([file('D:\\Projects\\ai-bridge\\a'), file('D:\\Projects\\ai-bridge\\b')], projects)).toBe(1);
    expect(countProjectsTouched([file('D:\\Projects\\ai-bridge\\a'), file('D:\\Projects\\postkit\\b')], projects)).toBe(2);
    expect(countProjectsTouched([file('D:\\Projects\\ai-bridge\\a'), file('C:\\other\\b')], projects)).toBe(1);
    expect(countProjectsTouched([], projects)).toBe(0);
  });
});
