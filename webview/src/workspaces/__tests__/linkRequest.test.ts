import { describe, expect, it } from 'vitest';
import { buildLinkProjectInput } from '../linkRequest';
import { buildProjects } from '../projectTags';

const [main, site, postkit] = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website', 'D:\\Projects\\postkit']);

describe('buildLinkProjectInput', () => {
  it('links from a chat in one project: its directory, the project to add, and a default name when saving', () => {
    expect(
      buildLinkProjectInput({ sessionId: 's1', workingDirectory: main.path, ownProjects: [], project: site, saveAsWorkspace: true }),
    ).toEqual({
      sessionId: 's1',
      workingDir: 'D:\\Projects\\ai-bridge',
      project: 'D:\\Projects\\personel-website',
      saveAsWorkspace: true,
      name: 'ai-bridge + personel-website',
    });
  });

  it('names a workspace that grows by all of its projects', () => {
    const input = buildLinkProjectInput({ sessionId: 's1', workingDirectory: main.path, ownProjects: [main, site], project: postkit, saveAsWorkspace: true });
    expect(input.name).toBe('ai-bridge + personel-website + postkit');
  });

  it('sends no name, and says so explicitly, when the workspace is not saved', () => {
    const input = buildLinkProjectInput({ sessionId: 's1', workingDirectory: main.path, ownProjects: [main], project: site, saveAsWorkspace: false });
    expect(input).toEqual({
      sessionId: 's1', workingDir: main.path, project: site.path, saveAsWorkspace: false,
    });
    expect(input).not.toHaveProperty('name');
  });
});
