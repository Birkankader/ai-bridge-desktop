// Bridge between the stored "Interface Language" setting value
// (Settings → Appearance → Interface Language, e.g. 'english', 'turkish') and
// the BCP-47 locale code used by i18next for the UI (e.g. 'en', 'tr'). This is
// the single, explicit place that translates one into the other.
// Keep the keys in sync with LANGUAGE_OPTIONS in
// pages/SettingsPage/Appearance/UiLanguageRow.tsx and with the inline
// bootstrap map in webview/index.html.
//
// No value at all (a new install, or a settings file that says null) is Turkish:
// the company this build is made for works in Turkish, and English stays one
// choice away. A stored value that is no longer offered (e.g. 'korean',
// 'spanish', 'arabic' from before those UI languages were removed) is simply
// unknown here, so toLocale falls back to English, the catalog every other one
// falls back to. The interface is English and Turkish only, and both read left
// to right.

export const SUPPORTED_LOCALES = ['en', 'tr'] as const;
export type Locale = (typeof SUPPORTED_LOCALES)[number];

export const DEFAULT_LOCALE: Locale = 'en';

export const LANGUAGE_TO_LOCALE: Record<string, Locale> = {
  english: 'en',
  turkish: 'tr',
};

/** The interface language while the user has chosen none. */
export const UNSET_UI_LANGUAGE = 'turkish';

/**
 * Resolve a stored language setting value to a UI locale: unset is Turkish, an unknown value
 * English.
 */
export function toLocale(language: string | undefined | null): Locale {
  if (!language) return LANGUAGE_TO_LOCALE[UNSET_UI_LANGUAGE];
  return LANGUAGE_TO_LOCALE[language] ?? DEFAULT_LOCALE;
}
