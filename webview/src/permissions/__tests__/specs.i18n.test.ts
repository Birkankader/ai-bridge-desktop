import { describe, it, expect, afterEach } from 'vitest';
import i18next from 'i18next';
import { i18n, SUPPORTED_LOCALES } from '@/i18n';
import { preloadedNamespaces } from '@/i18n/config';
import { createCatalogBackend } from '@/i18n/loadCatalog';
import { resources } from '@/i18n/__tests__/allCatalogs';
import { PERMISSION_SPECS } from '../specs';

/**
 * `PERMISSION_SPECS` translates outside React (`i18n.t('permissions:…')`), so
 * nothing ever renders `useTranslation('permissions')` and the catalog is only
 * there if init loads it. When it was not, Settings → Browser showed the bare
 * key `notifications.description`. The rest of the suite could not see that:
 * `src/__tests__/setup.ts` preloads every catalog, so lookups always resolve.
 */

const RAW_KEYS = ['notifications.label', 'notifications.description'];

describe('permission specs translate outside React', () => {
  afterEach(async () => {
    await i18n.changeLanguage('en');
  });

  // Not `i18n.options.ns`: the test setup adds every catalog with addResourceBundle,
  // which appends each namespace to that list, so it would always look complete here.
  it('init preloads the namespaces that are read outside React', () => {
    expect(preloadedNamespaces).toEqual(expect.arrayContaining(['permissions', 'aibridge']));
  });

  it('a fresh instance that loads only the configured namespaces resolves the strings', async () => {
    // Same wiring as the app: catalogs come from the lazy glob through the real
    // backend, and only the namespaces init was told about are requested. A
    // namespace missing from `ns` is never fetched, however many tests preload it.
    const modules = import.meta.glob('../../i18n/locales/*/*.json') as Record<
      string, () => Promise<{ default: Record<string, unknown> }>
    >;
    const lazyModules = Object.fromEntries(
      Object.entries(modules).map(([path, load]) => [path.replace('../../i18n/', './'), load]),
    );
    const fresh = i18next.createInstance();
    await fresh.use(createCatalogBackend(lazyModules)).init({
      lng: 'en',
      fallbackLng: 'en',
      ns: [...preloadedNamespaces],
      defaultNS: 'settings',
      partialBundledLanguages: true,
      interpolation: { escapeValue: false },
    });
    for (const key of RAW_KEYS) {
      const text = fresh.t(`permissions:${key}`);
      expect(text).not.toBe(key);
      expect(text.length).toBeGreaterThan(0);
    }
  });

  it.each([...SUPPORTED_LOCALES])('%s: label and description are real text, not the key', async (locale) => {
    await i18n.changeLanguage(locale);
    const spec = PERMISSION_SPECS[0];
    expect(spec.label).toBeTruthy();
    expect(spec.label).not.toBe('notifications.label');
    expect(spec.description).toBeTruthy();
    expect(spec.description).not.toBe('notifications.description');
  });

  it('control: an unloaded namespace answers with the bare key, and loading it fixes that', async () => {
    const original = resources.en.permissions;
    try {
      i18n.removeResourceBundle('en', 'permissions');
      expect(i18n.t('permissions:notifications.description', { lng: 'en' })).toBe('notifications.description');

      await i18n.reloadResources(['en'], ['permissions']);
      const text = i18n.t('permissions:notifications.description', { lng: 'en' });
      expect(text).not.toBe('notifications.description');
      expect(text.length).toBeGreaterThan(0);
    } finally {
      i18n.addResourceBundle('en', 'permissions', original, true, true);
    }
  });
});
