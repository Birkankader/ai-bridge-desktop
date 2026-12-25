import { describe, expect, it } from 'vitest';
import { GUIDE_TOPICS } from '@/pages/GuidePage/topics';
import { categoryForRoute } from '@/pages/SettingsPage/categories';
import i18n, { preloadedNamespaces } from '../config';
import { resources, type CatalogTree } from './allCatalogs';

/**
 * A text that sends the reader to a settings page takes the page's name from the navigation
 * (`Settings › $t(settings:nav.memory)`), so renaming a page renames it in every text at once.
 * Written by hand, two of them named a page that no longer had that name.
 */

const LOCALES = ['tr', 'en'] as const;

/** Every text of one language, by `namespace:key`. */
function textsOf(locale: string): Map<string, string> {
  const texts = new Map<string, string>();
  const walk = (node: unknown, key: string) => {
    if (typeof node === 'string') texts.set(key, node);
    else for (const [name, child] of Object.entries(node as object)) walk(child, `${key}.${name}`);
  };
  for (const [namespace, catalog] of Object.entries(resources[locale])) {
    for (const [name, child] of Object.entries(catalog)) walk(child, `${namespace}:${name}`);
  }
  return texts;
}

/** The names a text takes from another one: what stands in its `$t(…)`. */
const nestedIn = (text: string) => [...text.matchAll(/\$t\(([^)]*)\)/g)].map(([, name]) => name);

/** "Settings ›" and then anything but a name of the navigation. The settings of Windows are not ours to name. */
const BY_HAND = /(?<!Windows )(?:Ayarlar|Settings) [›>](?! \$t\(settings:nav\.)/u;

/** IntelliJ IDEA's own settings, which its menus have in English. */
const ANOTHER_PROGRAM = 'settings:plugins.waiting.intellij';

describe('a text that names a settings page', () => {
  it('takes the name from the navigation, never writes it by hand', () => {
    expect(BY_HAND.test('Ayarlar › Hafıza sayfasını açın.')).toBe(true);
    expect(BY_HAND.test('Windows Settings › Privacy & security')).toBe(false);
    expect(BY_HAND.test('Open Settings › $t(settings:nav.memory).')).toBe(false);
    const byHand = LOCALES.flatMap((locale) => [...textsOf(locale)]
      .filter(([key, text]) => key !== ANOTHER_PROGRAM && BY_HAND.test(text))
      .map(([key, text]) => `${locale} ${key}: ${text}`));
    expect(byHand).toEqual([]);
  });

  it.each(LOCALES)('reads with the name the page has now (%s)', (locale) => {
    const t = i18n.getFixedT(locale);
    expect(t('guide:topics.memory.how')).toContain(`${t('settings:layout.title')} › ${t('settings:nav.memory')}`);
    const unread = [...textsOf(locale)]
      .filter(([, text]) => text.includes('$t('))
      .map(([key]) => `${key}: ${t(key)}`)
      .filter((read) => /\$t\(|settings:nav/.test(read));
    expect(unread).toEqual([]);
  });
});

describe('a button of the guide that opens a settings page', () => {
  const opening = GUIDE_TOPICS.flatMap(({ id, action }) => (action?.kind === 'settings'
    ? [{ topic: id, page: categoryForRoute(action.route).id }] : []));

  it.each(opening)('has the name of that page ($topic)', ({ topic, page }) => {
    for (const locale of LOCALES) {
      expect(nestedIn(textsOf(locale).get(`guide:topics.${topic}.try`) ?? ''), locale).toEqual([`settings:nav.${page}`]);
    }
  });
});

describe('a text inside another text', () => {
  const nested = LOCALES.flatMap((locale) => [...textsOf(locale)].flatMap(([key, text]) => nestedIn(text).map((name) => ({ locale, key, name }))));

  it('is there in both languages', () => {
    expect(nested.length).toBeGreaterThan(20);
    const missing = nested.filter(({ name }) => {
      const [namespace, path] = name.split(':');
      return LOCALES.some((locale) => typeof path?.split('.').reduce<unknown>(
        (node, part) => (node as CatalogTree | undefined)?.[part], resources[locale][namespace]) !== 'string');
    });
    expect(missing).toEqual([]);
  });

  it('is in its own catalog or in one that is loaded before the first page, for taking it loads nothing', () => {
    const namespaceOf = (text: string) => text.split(':')[0];
    const late = nested.filter(({ key, name }) => namespaceOf(name) !== namespaceOf(key) && !preloadedNamespaces.includes(namespaceOf(name)));
    expect(late).toEqual([]);
  });

  it('is the same one in Turkish and in English', () => {
    const english = textsOf('en');
    const apart = [...textsOf('tr')]
      .filter(([key, text]) => nestedIn(text).sort().join() !== nestedIn(english.get(key) ?? '').sort().join())
      .map(([key]) => key);
    expect(apart).toEqual([]);
  });
});
