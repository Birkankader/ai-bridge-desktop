import { describe, it, expect } from 'vitest';
import { i18n } from '@/i18n';
import { checked } from '../checked';

describe('checked', () => {
  it('passes an answer that is not a refusal through untouched', () => {
    const answer = { status: 'ok', servers: [] };
    expect(checked(answer)).toBe(answer);
    expect(checked(undefined)).toBeUndefined();
  });

  it("throws a refusal with the core's own words", () => {
    expect(() => checked({ status: 'error', error: 'No such chat' }, 'deleteConversationFailed')).toThrow('No such chat');
  });

  it("throws a refusal without words in the user's language", async () => {
    await i18n.changeLanguage('en');
    expect(() => checked({ status: 'error' })).toThrow('The request failed.');
    expect(() => checked({ status: 'error' }, 'saveFailed')).toThrow('Could not save.');
    await i18n.changeLanguage('tr');
    try {
      expect(() => checked({ status: 'error' }, 'saveFailed')).toThrow('Kaydedilemedi.');
    } finally {
      await i18n.changeLanguage('en');
    }
  });
});
