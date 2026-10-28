import { describe, expect, it } from 'vitest';
import { addDirArg, quotePath, quotePowerShell, quoteSh, shellForPath } from '../cliCommand';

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

  it('writes --add-dir with that quoting, as the footer of the @ menu shows it', () => {
    expect(addDirArg('D:\\Documents\\My Projects\\personel website')).toBe("--add-dir 'D:\\Documents\\My Projects\\personel website'");
    expect(addDirArg("/srv/it's here")).toBe("--add-dir '/srv/it'\\''s here'");
  });
});
