import { describe, expect, it } from 'vitest';
import { formatSize, isAddress, recipientsOf, sessionIdOf } from '../bugReport';

describe('bug report helpers', () => {
  it('takes one mail address as the core does', () => {
    expect(isAddress('ada.lovelace@example.com')).toBe(true);
    expect(isAddress(' ada@x.y ')).toBe(true);
    for (const bad of ['', 'ada', 'ada@localhost', 'Ada <ada@x.y>', 'a@x.y, b@x.y', 'ada@.x.y', 'ada@x..y', 'ada@x.y.']) {
      expect(isAddress(bad), bad).toBe(false);
    }
  });

  it('lists the recipients of the setting', () => {
    expect(recipientsOf(' a@x.y; b@x.y,c@x.y ')).toEqual(['a@x.y', 'b@x.y', 'c@x.y']);
    expect(recipientsOf('')).toEqual([]);
    expect(recipientsOf(undefined)).toEqual([]);
  });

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
