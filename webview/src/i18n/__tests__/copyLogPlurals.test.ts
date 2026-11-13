import { describe, expect, it } from 'vitest';
import i18next from 'i18next';
import { resources } from './allCatalogs';

/**
 * "UI log copied ({{count}} lines)" has to read right for every count in every language: the English
 * toast said "1 lines". The catalog carries the plural forms i18next asks for (CLDR categories), and the
 * call site passes `count`.
 */

async function toast(locale: string, count: number): Promise<string> {
  const instance = i18next.createInstance();
  await instance.init({
    lng: locale,
    fallbackLng: false,
    resources: { [locale]: { commandPalette: resources[locale].commandPalette } },
    ns: ['commandPalette'],
    defaultNS: 'commandPalette',
    interpolation: { escapeValue: false },
  });
  return instance.t('support.copyFrontLogDone', { count });
}

// English and Turkish both use the CLDR categories `one` and `other`.
const CATEGORIES = ['one', 'other'];
const LOCALES = ['en', 'tr'] as const;

describe('the "UI log copied" toast has the plural forms of every language', () => {
  it.each(LOCALES)('%s carries exactly the categories its language uses', (locale) => {
    const support = (resources[locale].commandPalette as { support: Record<string, unknown> }).support;
    const forms = Object.keys(support)
      .filter((key) => key.startsWith('copyFrontLogDone_'))
      .map((key) => key.slice('copyFrontLogDone_'.length))
      .sort();
    expect(forms).toEqual(CATEGORIES);
    // The single string it used to be is gone: a bare key would be read for every number.
    expect(support.copyFrontLogDone).toBeUndefined();
  });

  // The table above is what the catalogs must carry; this is what the language asks for. If the two
  // ever disagree (a CLDR update gives a language another category), the catalogs are what is stale.
  it.each(LOCALES)('%s: the categories above are the ones the runtime asks for', (locale) => {
    const asked = new Intl.PluralRules(locale).resolvedOptions().pluralCategories.slice().sort();
    expect(asked).toEqual(CATEGORIES);
  });

  it('English says "1 line" and "2 lines"', async () => {
    expect(await toast('en', 1)).toBe('UI log copied (1 line)');
    expect(await toast('en', 2)).toBe('UI log copied (2 lines)');
    expect(await toast('en', 12)).toBe('UI log copied (12 lines)');
  });

  it('Turkish keeps the noun singular after a number and still says the count', async () => {
    expect(await toast('tr', 1)).toContain('(1 ');
    expect(await toast('tr', 5)).toContain('(5 ');
    expect((await toast('tr', 1)).replace('1', '5')).toBe(await toast('tr', 5));
  });
});
