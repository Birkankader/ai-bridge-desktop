import { describe, expect, it } from 'vitest';
import i18next from 'i18next';
import { resources } from './allCatalogs';

/**
 * "UI log copied ({{count}} lines)" has to read right for every count in every language: the English
 * toast said "1 lines", and the Russian "строк" is wrong for 1 to 4. The catalog carries the plural forms
 * i18next asks for (CLDR categories), and the call site passes `count`.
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

// Spanish, French and Portuguese have a CLDR `many` too, for exact multiples of a million ("1 million
// of lines" is "1 millón de líneas": the noun takes "de"). A log of exactly 1,000,000 lines is possible
// (the history allows 32 MiB), and without the form i18next fell back to English for it.
const CATEGORIES: Record<string, readonly string[]> = {
  ar: ['zero', 'one', 'two', 'few', 'many', 'other'],
  es: ['one', 'many', 'other'],
  fr: ['one', 'many', 'other'],
  pt: ['one', 'many', 'other'],
  ru: ['one', 'few', 'many', 'other'],
};
const LOCALES = ['ar', 'de', 'en', 'es', 'fa', 'fr', 'pt', 'ru', 'tr'] as const;

describe('the "UI log copied" toast has the plural forms of every language', () => {
  it.each(LOCALES)('%s carries exactly the categories its language uses', (locale) => {
    const support = (resources[locale].commandPalette as { support: Record<string, unknown> }).support;
    const forms = Object.keys(support)
      .filter((key) => key.startsWith('copyFrontLogDone_'))
      .map((key) => key.slice('copyFrontLogDone_'.length))
      .sort();
    expect(forms).toEqual([...(CATEGORIES[locale] ?? ['one', 'other'])].sort());
    // The single string it used to be is gone: a bare key would be read for every number.
    expect(support.copyFrontLogDone).toBeUndefined();
  });

  // The table above is what the catalogs must carry; this is what the language asks for. If the two
  // ever disagree (a CLDR update gives a language another category), the catalogs are what is stale.
  it.each(LOCALES)('%s: the categories above are the ones the runtime asks for', (locale) => {
    const asked = new Intl.PluralRules(locale).resolvedOptions().pluralCategories.slice().sort();
    expect(asked).toEqual([...(CATEGORIES[locale] ?? ['one', 'other'])].sort());
  });

  it('English says "1 line" and "2 lines"', async () => {
    expect(await toast('en', 1)).toBe('UI log copied (1 line)');
    expect(await toast('en', 2)).toBe('UI log copied (2 lines)');
    expect(await toast('en', 12)).toBe('UI log copied (12 lines)');
  });

  it('Russian declines the noun: 1 строка, 2 to 4 строки, 5 to 20 строк, then again by the last digit', async () => {
    const noun = async (count: number) => (await toast('ru', count)).match(/\(\d+ (\S+)\)/)?.[1];
    expect(await Promise.all([1, 2, 3, 4, 5, 11, 12, 14, 20, 21, 22, 25, 101, 111].map(noun))).toEqual([
      'строка', 'строки', 'строки', 'строки', 'строк', 'строк', 'строк', 'строк', 'строк',
      'строка', 'строки', 'строк', 'строка', 'строк',
    ]);
  });

  it('Arabic has a form for 0, 1, 2, 3 to 10, 11 to 99 and 100 or more', async () => {
    expect(await toast('ar', 0)).toBe('تم نسخ سجل الواجهة (لا أسطر)');
    expect(await toast('ar', 1)).toBe('تم نسخ سجل الواجهة (سطر واحد)');
    expect(await toast('ar', 2)).toBe('تم نسخ سجل الواجهة (سطران)');
    expect(await toast('ar', 3)).toBe('تم نسخ سجل الواجهة (3 أسطر)');
    expect(await toast('ar', 10)).toBe('تم نسخ سجل الواجهة (10 أسطر)');
    expect(await toast('ar', 11)).toBe('تم نسخ سجل الواجهة (11 سطرًا)');
    expect(await toast('ar', 99)).toBe('تم نسخ سجل الواجهة (99 سطرًا)');
    expect(await toast('ar', 100)).toBe('تم نسخ سجل الواجهة (100 سطر)');
  });

  it.each([
    ['de', 'Zeile', 'Zeilen'],
    ['es', 'línea', 'líneas'],
    ['fr', 'ligne', 'lignes'],
    ['pt', 'linha', 'linhas'],
  ] as const)('%s uses the singular for one line and the plural for the rest', async (locale, one, other) => {
    expect(await toast(locale, 1)).toContain(`(1 ${one})`);
    expect(await toast(locale, 5)).toContain(`(5 ${other})`);
  });

  it.each([
    ['es', 'líneas'],
    ['fr', 'lignes'],
    ['pt', 'linhas'],
  ] as const)(
    '%s has a form for exact millions: "de" before the noun, and only for those',
    async (locale, other) => {
      for (const count of [1_000_000, 2_000_000, 10_000_000]) {
        expect(await toast(locale, count)).toContain(`(${count} de ${other})`);
      }
      // Anything between them reads like any other big number.
      for (const count of [1_000, 999_999, 1_000_001, 1_500_000]) {
        const text = await toast(locale, count);
        expect(text).toContain(`(${count} ${other})`);
        expect(text).not.toContain(' de ' + other);
      }
      // The runtime agrees that these are the `many` counts.
      expect(new Intl.PluralRules(locale).select(1_000_000)).toBe('many');
      expect(new Intl.PluralRules(locale).select(1_500_000)).toBe('other');
    },
  );

  it.each(['tr', 'fa'] as const)('%s keeps the noun singular after a number and still says the count', async (locale) => {
    expect(await toast(locale, 1)).toContain('(1 ');
    expect(await toast(locale, 5)).toContain('(5 ');
    expect((await toast(locale, 1)).replace('1', '5')).toBe(await toast(locale, 5));
  });
});
