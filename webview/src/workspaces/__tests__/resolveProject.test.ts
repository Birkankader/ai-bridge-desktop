import { describe, expect, it } from 'vitest';
import { isAbsolutePath, parseCdPrefix, resolveCommandPlace, resolveProjectForPath } from '../resolveProject';

const win = [
  { path: 'D:\\Projects\\ai-bridge', name: 'ai-bridge' },
  { path: 'D:\\Projects\\personel-website', name: 'personel-website' },
];

describe('resolveProjectForPath', () => {
  it('finds the project that contains a file', () => {
    expect(resolveProjectForPath('D:\\Projects\\personel-website\\src\\data\\projects.ts', win)?.name).toBe('personel-website');
    expect(resolveProjectForPath('D:\\Projects\\ai-bridge\\README.md', win)?.name).toBe('ai-bridge');
  });

  it('matches whole segments only: D:\\a\\b is not a prefix of D:\\a\\bc', () => {
    const projects = [{ path: 'D:\\a\\b', name: 'b' }];
    expect(resolveProjectForPath('D:\\a\\bc\\file.ts', projects)).toBeNull();
    expect(resolveProjectForPath('D:\\a\\b\\file.ts', projects)?.name).toBe('b');
    expect(resolveProjectForPath('D:\\a\\b', projects)?.name).toBe('b');
  });

  it('ignores case and separators on Windows paths', () => {
    expect(resolveProjectForPath('d:/projects/AI-BRIDGE/src/x.ts', win)?.name).toBe('ai-bridge');
    expect(resolveProjectForPath('D:\\PROJECTS\\Personel-Website\\x', win)?.name).toBe('personel-website');
  });

  it('keeps case significant on POSIX paths', () => {
    const projects = [{ path: '/home/me/App', name: 'App' }];
    expect(resolveProjectForPath('/home/me/App/x.ts', projects)?.name).toBe('App');
    expect(resolveProjectForPath('/home/me/app/x.ts', projects)).toBeNull();
  });

  it('takes the longest match when projects are nested', () => {
    const projects = [
      { path: '/repo', name: 'repo' },
      { path: '/repo/packages/ui', name: 'ui' },
    ];
    expect(resolveProjectForPath('/repo/packages/ui/src/a.ts', projects)?.name).toBe('ui');
    expect(resolveProjectForPath('/repo/packages/other/a.ts', projects)?.name).toBe('repo');
  });

  it('names nothing for a relative path, an empty path, or a path outside every project', () => {
    expect(resolveProjectForPath('src/data/projects.ts', win)).toBeNull();
    expect(resolveProjectForPath('', win)).toBeNull();
    expect(resolveProjectForPath('C:\\elsewhere\\x.ts', win)).toBeNull();
  });
});

describe('isAbsolutePath', () => {
  it('knows drives, UNC shares and a leading slash', () => {
    expect(isAbsolutePath('D:\\x')).toBe(true);
    expect(isAbsolutePath('d:/x')).toBe(true);
    expect(isAbsolutePath('\\\\srv\\share')).toBe(true);
    expect(isAbsolutePath('/usr/x')).toBe(true);
    expect(isAbsolutePath('src/x')).toBe(false);
    expect(isAbsolutePath('..\\x')).toBe(false);
  });
});

describe('parseCdPrefix', () => {
  it('reads a double-quoted path joined with &&', () => {
    expect(parseCdPrefix('cd "D:\\Projects\\personel-website" && npm run build')).toEqual({
      dir: 'D:\\Projects\\personel-website',
      rest: 'npm run build',
    });
  });

  it('reads a single-quoted path, an unquoted one, and a ; join', () => {
    expect(parseCdPrefix("cd '/srv/my site' && make")).toEqual({ dir: '/srv/my site', rest: 'make' });
    expect(parseCdPrefix('cd /srv/site && make test')).toEqual({ dir: '/srv/site', rest: 'make test' });
    expect(parseCdPrefix('cd /srv/site; ls -la')).toEqual({ dir: '/srv/site', rest: 'ls -la' });
    expect(parseCdPrefix('  cd "C:\\a b";  dir')).toEqual({ dir: 'C:\\a b', rest: 'dir' });
  });

  it('accepts cmd.exe cd /d', () => {
    expect(parseCdPrefix('cd /d "C:\\a" && dir')).toEqual({ dir: 'C:\\a', rest: 'dir' });
  });

  it('is null without a leading cd, or when nothing follows it', () => {
    expect(parseCdPrefix('npm run build')).toBeNull();
    expect(parseCdPrefix('echo hi && cd /x && ls')).toBeNull();
    expect(parseCdPrefix('cd /x')).toBeNull();
    expect(parseCdPrefix('cd /x &&')).toBeNull();
    expect(parseCdPrefix('cdrom --eject')).toBeNull();
  });
});

describe('resolveCommandPlace', () => {
  it('runs in the main project when the command does not start with a cd', () => {
    const place = resolveCommandPlace('npm test', win);
    expect(place.project?.name).toBe('ai-bridge');
    expect(place).toMatchObject({ hadCd: false, dir: null, shortCommand: 'npm test' });
  });

  it('runs in the project the leading cd goes to, with the cd taken off', () => {
    const place = resolveCommandPlace('cd "D:\\Projects\\personel-website" && npm run build', win);
    expect(place.project?.name).toBe('personel-website');
    expect(place).toMatchObject({ hadCd: true, shortCommand: 'npm run build' });
  });

  it('finds the project for a cd into one of its subfolders, in any case', () => {
    const place = resolveCommandPlace('cd d:/projects/PERSONEL-WEBSITE/src; ls', win);
    expect(place.project?.name).toBe('personel-website');
  });

  it('reads a Git Bash drive path as the Windows drive it stands for', () => {
    const place = resolveCommandPlace('cd /d/Projects/personel-website && git status', win);
    expect(place.project?.name).toBe('personel-website');
  });

  it('takes a relative cd from the main project', () => {
    const place = resolveCommandPlace('cd ../personel-website && npm run build', win);
    expect(place.project?.name).toBe('personel-website');
    expect(place.dir).toBe('D:/Projects/personel-website');
    expect(resolveCommandPlace('cd src && ls', win).project?.name).toBe('ai-bridge');
  });

  it('reports no project, but the folder, when the cd leaves every project', () => {
    const place = resolveCommandPlace('cd "C:\\elsewhere" && dir', win);
    expect(place.project).toBeNull();
    expect(place.dir).toBe('C:\\elsewhere');
    expect(place.hadCd).toBe(true);
  });

  it('does not match a project whose name merely starts the same', () => {
    const projects = [{ path: '/work/app', name: 'app' }, { path: '/work/app2', name: 'app2' }];
    expect(resolveCommandPlace('cd /work/app2/src && ls', projects).project?.name).toBe('app2');
  });
});
