import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import { DEFAULT_LOCALE, SUPPORTED_LOCALES, toLocale } from './languageMap';
import common from './locales/en/common.json';
import commandPalette from './locales/en/commandPalette.json';
import { createCatalogBackend, createCatalogLoader } from './loadCatalog';

export const defaultNS = 'settings';
export const UI_LANGUAGE_STORAGE_KEY = 'ai-bridge-ui-language';

// Only the shell and palette's module-level labels need synchronous English.
// Other catalogs are local chunks requested for the current locale + fallback.
const modules = import.meta.glob('./locales/*/*.json') as Record<
  string, () => Promise<{ default: Record<string, unknown> }>
>;
export const catalogNamespaces = [...new Set(Object.keys(modules).map(path => path.split('/').pop()!.slice(0, -5)))];
export const loadCatalog = createCatalogLoader(modules);
const backend = createCatalogBackend(modules, loadCatalog);

/**
 * Namespaces read outside React (`i18n.t('ns:key')` in toasts, notifications)
 * must be preloaded: i18next returns the bare key for a namespace that was never loaded. Page
 * namespaces load through useTranslation when the page renders. `settings` and `shell` are here
 * because other catalogs take the names of pages from them (`$t(settings:nav.model)`), which loads
 * nothing: a window without the app shell (dictation, voice control) would show the key.
 */
export const preloadedNamespaces: readonly string[] = ['common', 'commandPalette', 'notifications', 'aibridge', 'settings', 'shell'];

function initialLocale() {
  try { return toLocale(localStorage.getItem(UI_LANGUAGE_STORAGE_KEY)); }
  catch { return DEFAULT_LOCALE; }
}

export const i18nReady = i18n.isInitialized ? Promise.resolve() : i18n.use(backend).use(initReactI18next).init({
    resources: { en: { common, commandPalette } },
    partialBundledLanguages: true,
    lng: initialLocale(),
    fallbackLng: DEFAULT_LOCALE,
    supportedLngs: [...SUPPORTED_LOCALES],
    // A copy: i18next appends every namespace it later loads to this array.
    ns: [...preloadedNamespaces],
    defaultNS,
    interpolation: { escapeValue: false },
    returnNull: false,
  });

export default i18n;
