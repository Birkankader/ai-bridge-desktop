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
    // Notifications translate outside React; load them before events arrive.
    // useTranslation loads page namespaces only when those pages are rendered.
    ns: ['common', 'commandPalette', 'notifications'],
    defaultNS,
    interpolation: { escapeValue: false },
    returnNull: false,
  });

export default i18n;
