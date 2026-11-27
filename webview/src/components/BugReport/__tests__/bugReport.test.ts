import { describe, expect, it } from 'vitest';
import { formatSize, sessionIdOf } from '../bugReport';

describe('bug report helpers', () => {
  it('finds the chat in the window path', () => {
    expect(sessionIdOf('/sessions/abc-1')).toBe('abc-1');
    expect(sessionIdOf('/sessions/new')).toBeUndefined();
    expect(sessionIdOf('/settings/about')).toBeUndefined();
  });

  it('writes sizes as a person reads them', () => {
    expect(formatSize(12)).toBe('12 B');
    expect(formatSize(12 * 1024)).toBe('12 KB');
    expect(formatSize(3.4 * 1024 * 1024)).toBe('3.4 MB');
  });
});
