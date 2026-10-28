import { afterEach, describe, expect, it } from 'vitest';
import { withWorkingDir, withWorkspace } from '../routes';
import { readWorkspaceFromSearch } from '@/contexts/workspaceParam';

afterEach(() => window.history.pushState({}, '', '/'));

describe('withWorkspace', () => {
  it('appends the workspace id, after other parameters', () => {
    expect(withWorkspace('/sessions/new', 'w1')).toBe('/sessions/new?workspace=w1');
    expect(withWorkspace('/sessions/new?workingDir=%2Fa', 'w 1')).toBe('/sessions/new?workingDir=%2Fa&workspace=w%201');
  });

  it('leaves a project URL exactly as it was without a workspace', () => {
    expect(withWorkspace('/sessions/new?workingDir=%2Fa', null)).toBe('/sessions/new?workingDir=%2Fa');
    expect(withWorkspace('/sessions/new?workingDir=%2Fa', undefined)).toBe('/sessions/new?workingDir=%2Fa');
    expect(withWorkspace('/sessions/new', '')).toBe('/sessions/new');
  });
});

describe('withWorkingDir and the window\'s workspace', () => {
  it('staying where the window is keeps its workspace', () => {
    window.history.pushState({}, '', '/sessions/abc?workingDir=%2Fa%2Fmain&workspace=w1');
    expect(withWorkingDir('/settings/general')).toBe('/settings/general?workingDir=%2Fa%2Fmain&workspace=w1');
  });

  it('naming a project goes to that project, outside any workspace', () => {
    window.history.pushState({}, '', '/sessions/abc?workingDir=%2Fa%2Fmain&workspace=w1');
    expect(withWorkingDir('/sessions/new', '/b/other')).toBe('/sessions/new?workingDir=%2Fb%2Fother');
  });

  it('a window with no workspace keeps the URLs it always made', () => {
    window.history.pushState({}, '', '/sessions/abc?workingDir=%2Fa%2Fmain');
    expect(withWorkingDir('/settings/general')).toBe('/settings/general?workingDir=%2Fa%2Fmain');
  });

  it('the project selector has no context to keep', () => {
    window.history.pushState({}, '', '/?workspace=w1');
    expect(withWorkingDir('/')).toBe('/');
  });
});

describe('readWorkspaceFromSearch', () => {
  it('reads the id with or without the question mark, and nothing from an empty value', () => {
    expect(readWorkspaceFromSearch('?workingDir=%2Fa&workspace=w1')).toBe('w1');
    expect(readWorkspaceFromSearch('workspace=w1')).toBe('w1');
    expect(readWorkspaceFromSearch('?workspace=')).toBeNull();
    expect(readWorkspaceFromSearch('')).toBeNull();
  });
});
