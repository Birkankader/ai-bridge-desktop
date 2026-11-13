import { describe, it, expect } from 'vitest';
import { toLocale, SUPPORTED_LOCALES } from '../languageMap';

describe('languageMap', () => {
  it('offers English and Turkish only', () => {
    expect([...SUPPORTED_LOCALES]).toEqual(['en', 'tr']);
  });

  it('resolves english/turkish setting values to en/tr', () => {
    expect(toLocale('english')).toBe('en');
    expect(toLocale('turkish')).toBe('tr');
  });

  it('falls back to English for an interface language that is no longer offered', () => {
    // A settings file saved before these interface languages were removed still holds their values.
    for (const removed of ['korean', 'japanese', 'chinese', 'chinese-traditional', 'spanish', 'french', 'german', 'portuguese', 'russian', 'persian', 'arabic']) {
      expect(toLocale(removed)).toBe('en');
    }
  });

  it('falls back to English for unknown or unset values', () => {
    expect(toLocale(undefined)).toBe('en');
    expect(toLocale(null)).toBe('en');
    expect(toLocale('not-a-real-language')).toBe('en');
  });
});
