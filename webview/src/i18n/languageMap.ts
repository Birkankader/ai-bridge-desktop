// Bridge between the stored "Interface Language" setting value
// (Settings → Appearance → Interface Language, e.g. 'english', 'turkish') and
// the BCP-47 locale code used by i18next for the UI (e.g. 'en', 'tr'). This is
// the single, explicit place that translates one into the other.
// Keep the keys in sync with LANGUAGE_OPTIONS in
// pages/SettingsPage/Appearance/UiLanguageRow.tsx and with the inline
// bootstrap map in webview/index.html.
//
// A stored value that is no longer offered (e.g. 'korean', 'spanish', 'arabic'
// from before those UI languages were removed) is simply unknown here, so
// toLocale falls back to English. The interface is English and Turkish only, and
// both read left to right.

export const SUPPORTED_LOCALES = ['en', 'tr'] as const;
export type Locale = (typeof SUPPORTED_LOCALES)[number];

export const DEFAULT_LOCALE: Locale = 'en';

export const LANGUAGE_TO_LOCALE: Record<string, Locale> = {
  english: 'en',
  turkish: 'tr',
};

/** Resolve a stored language setting value to a UI locale. Falls back to English. */
export function toLocale(language: string | undefined | null): Locale {
  if (language && LANGUAGE_TO_LOCALE[language]) return LANGUAGE_TO_LOCALE[language];
  return DEFAULT_LOCALE;
}
