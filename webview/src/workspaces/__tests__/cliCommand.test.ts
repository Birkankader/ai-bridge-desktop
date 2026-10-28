import { describe, expect, it } from 'vitest';
import { CLAUDE_MD_ENV, addDirArg, buildCliCommand, quotePath, quotePowerShell, quoteSh, shellForPath } from '../cliCommand';

describe('shellForPath', () => {
  it('reads Windows from a drive letter or a UNC share, anything else as POSIX', () => {
    expect(shellForPath('D:\\Projects\\ai-bridge')).toBe('powershell');
    expect(shellForPath('c:/Users/me/app')).toBe('powershell');
    expect(shellForPath('\\\\server\\share\\app')).toBe('powershell');
    expect(shellForPath('/home/me/app')).toBe('sh');
    expect(shellForPath('relative/app')).toBe('sh');
  });
});

describe('quoting', () => {
  it('writes a PowerShell path as a single-quoted literal, so nothing in it is interpreted', () => {
    expect(quotePowerShell('C:\\Users\\me\\app')).toBe("'C:\\Users\\me\\app'");
    expect(quotePowerShell('C:\\cost$HOME')).toBe("'C:\\cost$HOME'");
    expect(quotePowerShell('C:\\tick`s')).toBe("'C:\\tick`s'");
    expect(quotePowerShell('C:\\a "b" c')).toBe("'C:\\a \"b\" c'");
    expect(quotePowerShell('C:\\site [v2]\\app')).toBe("'C:\\site [v2]\\app'");
  });

  it('doubles a single quote in a PowerShell path, the typographic ones too (PowerShell ends a string at them)', () => {
    expect(quotePowerShell("C:\\it's")).toBe("'C:\\it''s'");
    expect(quotePowerShell('C:\\it\u2019s')).toBe("'C:\\it\u2019\u2019s'");
    expect(quotePowerShell('C:\\\u2018x\u201A\u201B')).toBe("'C:\\\u2018\u2018x\u201A\u201A\u201B\u201B'");
  });

  it('closes, escapes and reopens a POSIX single-quoted string around an embedded quote', () => {
    expect(quoteSh('/home/me/app')).toBe("'/home/me/app'");
    expect(quoteSh("/home/me/it's")).toBe("'/home/me/it'\\''s'");
  });

  it('quotes a path for the shell its own shape implies, or for the one asked for', () => {
    expect(quotePath('D:\\a b')).toBe("'D:\\a b'");
    expect(quotePath('/a b')).toBe("'/a b'");
    expect(quotePath("/it's")).toBe("'/it'\\''s'");
    expect(quotePath("D:\\it's")).toBe("'D:\\it''s'");
    expect(quotePath('/a', 'powershell')).toBe("'/a'");
  });

  it('writes --add-dir with that quoting: the footer of the @ menu and the dialog line agree', () => {
    expect(addDirArg('D:\\Documents\\My Projects\\personel website')).toBe("--add-dir 'D:\\Documents\\My Projects\\personel website'");
    expect(addDirArg("/srv/it's here")).toBe("--add-dir '/srv/it'\\''s here'");
  });
});

describe('buildCliCommand on Windows (PowerShell)', () => {
  const input = {
    mainProject: 'C:\\Users\\you\\Projects\\ai-bridge',
    linkedProjects: ['C:\\Users\\you\\Projects\\personel-website', 'D:\\work\\postkit'],
    readLinkedClaudeMd: true,
  };

  it('goes into the main project by literal path, sets the variable for the run, and removes it again', () => {
    expect(buildCliCommand(input)).toBe(
      `Set-Location -LiteralPath 'C:\\Users\\you\\Projects\\ai-bridge'; $env:${CLAUDE_MD_ENV}=1; claude --add-dir 'C:\\Users\\you\\Projects\\personel-website' --add-dir 'D:\\work\\postkit'; Remove-Item Env:${CLAUDE_MD_ENV}`,
    );
  });

  it('leaves the variable, and its removal, out while the CLAUDE.md switch is off', () => {
    expect(buildCliCommand({ ...input, readLinkedClaudeMd: false })).toBe(
      "Set-Location -LiteralPath 'C:\\Users\\you\\Projects\\ai-bridge'; claude --add-dir 'C:\\Users\\you\\Projects\\personel-website' --add-dir 'D:\\work\\postkit'",
    );
  });

  it('takes a folder with brackets, a dollar sign or a quote literally', () => {
    const line = buildCliCommand({
      mainProject: 'C:\\work\\app [v2]',
      linkedProjects: ["C:\\cost$HOME\\it's"],
      readLinkedClaudeMd: false,
    });
    expect(line).toBe("Set-Location -LiteralPath 'C:\\work\\app [v2]'; claude --add-dir 'C:\\cost$HOME\\it''s'");
  });

  it('is plain claude when nothing is linked', () => {
    expect(buildCliCommand({ mainProject: 'C:\\a', linkedProjects: [], readLinkedClaudeMd: false })).toBe(
      "Set-Location -LiteralPath 'C:\\a'; claude",
    );
  });
});

describe('buildCliCommand elsewhere (sh)', () => {
  const input = {
    mainProject: '/home/me/ai-bridge',
    linkedProjects: ['/home/me/site', "/srv/it's here"],
    readLinkedClaudeMd: true,
  };

  it('puts the variable in front of claude on the same line', () => {
    expect(buildCliCommand(input)).toBe(
      `cd '/home/me/ai-bridge' && ${CLAUDE_MD_ENV}=1 claude --add-dir '/home/me/site' --add-dir '/srv/it'\\''s here'`,
    );
  });

  it('drops the variable while the switch is off', () => {
    expect(buildCliCommand({ ...input, readLinkedClaudeMd: false })).toBe(
      "cd '/home/me/ai-bridge' && claude --add-dir '/home/me/site' --add-dir '/srv/it'\\''s here'",
    );
  });

  it('can be asked for the other shell explicitly', () => {
    expect(buildCliCommand({ mainProject: '/a', linkedProjects: ['/b'], readLinkedClaudeMd: false }, 'powershell')).toBe(
      "Set-Location -LiteralPath '/a'; claude --add-dir '/b'",
    );
  });
});
