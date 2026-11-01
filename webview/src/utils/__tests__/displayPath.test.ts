import { describe, expect, it } from 'vitest';
import { displayPath, displayWorkingDir, formatDuration, readableSize } from '../displayPath';

const words = { minute: (minutes: number) => `${minutes} min`, second: (seconds: number) => `${seconds} s` };

describe('paths and sizes as a person reads them', () => {
  it('strips the Windows long-path prefix, keeping UNC paths whole', () => {
    expect(displayPath('\\\\?\\C:\\Windows\\System32\\powershell.exe')).toBe('C:\\Windows\\System32\\powershell.exe');
    expect(displayPath('\\\\?\\UNC\\server\\share\\file.txt')).toBe('\\\\server\\share\\file.txt');
    expect(displayPath('C:\\already\\plain')).toBe('C:\\already\\plain');
  });

  it('states a working directory relative to the project, as `~` under the home, or shortened', () => {
    expect(displayWorkingDir('C:/work/src', 'C:/work')).toBe('src');
    expect(displayWorkingDir('C:\\work\\src\\app', 'c:\\work')).toBe('src/app');
    // The project's own root adds nothing to "PowerShell · 2 min".
    expect(displayWorkingDir('C:/work', 'C:/work')).toBe('');
    expect(displayWorkingDir('C:/Users/u/proj', 'C:/work', 'C:/Users/u')).toBe('~/proj');
    expect(displayWorkingDir('D:/a/b/c/d', 'C:/work')).toBe('…/c/d');
    expect(displayWorkingDir('', 'C:/work')).toBe('');
  });

  it('writes a duration in the unit a reader scans, and nothing for no duration', () => {
    expect(formatDuration(120000, words)).toBe('2 min');
    expect(formatDuration(45000, words)).toBe('45 s');
    expect(formatDuration(1500, words)).toBe('1.5 s');
    expect(formatDuration(0, words)).toBe('');
  });

  it('splits a byte count into an approximate number and a unit for the catalog', () => {
    expect(readableSize(16817, 'en-US')).toEqual({ value: '16', unit: 'kilobytes' });
    expect(readableSize(2048, 'en-US')).toEqual({ value: '2', unit: 'kilobytes' });
    expect(readableSize(3000, 'en-US')).toEqual({ value: '2.9', unit: 'kilobytes' });
    expect(readableSize(1024 * 1024, 'en-US')).toEqual({ value: '1', unit: 'megabytes' });
    expect(readableSize(500, 'en-US')).toEqual({ value: '500', unit: 'bytes' });
  });
});
