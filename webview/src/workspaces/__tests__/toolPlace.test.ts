import { describe, expect, it } from 'vitest';
import { placeOfToolUse } from '../toolPlace';
import { buildProjects } from '../projectTags';

const projects = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website']);

describe('placeOfToolUse', () => {
  it('puts a file tool in the project that holds its file', () => {
    expect(placeOfToolUse('Edit', { file_path: 'D:\\Projects\\personel-website\\src\\data\\projects.ts' }, projects)?.project?.name).toBe('personel-website');
    expect(placeOfToolUse('Read', { file_path: 'D:\\Projects\\ai-bridge\\gradle.properties' }, projects)?.project?.name).toBe('ai-bridge');
    expect(placeOfToolUse('NotebookEdit', { notebook_path: 'D:\\Projects\\personel-website\\n.ipynb' }, projects)?.project?.name).toBe('personel-website');
  });

  it('puts a relative path in the main project, where the CLI runs', () => {
    expect(placeOfToolUse('Write', { file_path: 'README.md' }, projects)?.project?.name).toBe('ai-bridge');
  });

  it('reaches outside the projects for a file elsewhere', () => {
    expect(placeOfToolUse('Read', { file_path: 'C:\\Windows\\win.ini' }, projects)?.project).toBeNull();
  });

  it('puts a search where its path is, or in the main project without one', () => {
    expect(placeOfToolUse('Grep', { pattern: 'x', path: 'D:\\Projects\\personel-website\\src' }, projects)?.project?.name).toBe('personel-website');
    expect(placeOfToolUse('Glob', { pattern: '**/*.ts' }, projects)?.project?.name).toBe('ai-bridge');
  });

  it('puts a shell command where its leading cd goes', () => {
    const place = placeOfToolUse('Bash', { command: 'cd "D:\\Projects\\personel-website" && npm run build' }, projects);
    expect(place).toMatchObject({ hadCd: true, shortCommand: 'npm run build' });
    expect(place?.project?.name).toBe('personel-website');
    expect(placeOfToolUse('Bash', { command: 'git status' }, projects)?.project?.name).toBe('ai-bridge');
    expect(placeOfToolUse('PowerShell', { command: 'ls' }, projects)?.project?.name).toBe('ai-bridge');
  });

  it('has no place for calls that act on none', () => {
    expect(placeOfToolUse('WebFetch', { url: 'https://example.com' }, projects)).toBeNull();
    expect(placeOfToolUse('mcp__x__y', {}, projects)).toBeNull();
    expect(placeOfToolUse('Bash', { command: 'ls' }, [])).toBeNull();
  });

  it('survives a missing or odd input', () => {
    expect(placeOfToolUse('Edit', undefined, projects)?.project?.name).toBe('ai-bridge');
    expect(placeOfToolUse('Bash', { command: 5 }, projects)?.shortCommand).toBe('');
  });
});
