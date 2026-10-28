import { describe, expect, it } from 'vitest';
import { resources } from './allCatalogs';

/**
 * Copy that was left in English (or worded for something else) in some locales, and that the locale
 * parity test cannot see: it checks that a key exists, not that its text was translated.
 *
 * - The About page's "No telemetry" and "Local help" texts were English in ar, de, es, fa, fr, pt and ru.
 * - The command palette's "Copy UI log" toast said "Front-end log copied": the command and its answer named
 *   different things.
 */

type Catalog = Record<string, Record<string, Record<string, unknown>>>;
const catalogs = resources as unknown as Record<string, Catalog>;
const LOCALES = ['ar', 'de', 'en', 'es', 'fa', 'fr', 'pt', 'ru', 'tr'] as const;

function text(locale: string, namespace: string, section: string, key: string): string {
  const value = catalogs[locale]?.[namespace]?.[section]?.[key];
  if (typeof value !== 'string') throw new Error(`${locale}:${namespace}.${section}.${key} is not a string`);
  return value;
}

/** Every plural form of the toast that says how many lines were copied (`copyFrontLogDone_one`, ...). */
function copiedForms(locale: string): Record<string, string> {
  const support = catalogs[locale]?.commandPalette?.support ?? {};
  const forms: Record<string, string> = {};
  for (const [key, value] of Object.entries(support)) {
    if (key.startsWith('copyFrontLogDone_') && typeof value === 'string') forms[key.slice('copyFrontLogDone_'.length)] = value;
  }
  return forms;
}

describe('About: the independence texts are translated', () => {
  for (const key of ['noTelemetry', 'help']) {
    it(`independence.${key} is in the language of every locale, not English`, () => {
      const english = text('en', 'aibridge', 'independence', key);
      for (const locale of LOCALES.filter((l) => l !== 'en')) {
        const translated = text(locale, 'aibridge', 'independence', key);
        expect(translated, locale).not.toBe(english);
        expect(translated.length, locale).toBeGreaterThan(40);
      }
    });
  }

  it('keeps the meaning that matters: the product name stays, and so does the Claude Code name', () => {
    for (const locale of LOCALES) {
      expect(text(locale, 'aibridge', 'independence', 'noTelemetry'), locale).toContain('AI Bridge');
      // German joins it to the noun: "Claude-Code-Einstellungen".
      expect(text(locale, 'aibridge', 'independence', 'help'), locale).toMatch(/Claude[- ]Code/);
    }
  });
});

describe('the "Copy UI log" toast names what the command copies', () => {
  it('says "UI log" in English, for the success and for the failure', () => {
    expect(text('en', 'commandPalette', 'support', 'copyFrontLog')).toBe('Copy UI log');
    expect(text('en', 'commandPalette', 'support', 'copyFrontLogDone_one')).toBe('UI log copied ({{count}} line)');
    expect(text('en', 'commandPalette', 'support', 'copyFrontLogDone_other')).toBe('UI log copied ({{count}} lines)');
    expect(text('en', 'commandPalette', 'support', 'copyFrontLogFailed')).toBe('No UI log to copy');
  });

  it('uses, in every locale, the word of the command for the toast, not the old "front-end"', () => {
    const oldWording: Record<string, RegExp> = {
      de: /frontend/i,
      es: /frontend/i,
      fr: /front-end/i,
      pt: /front-end/i,
      ru: /фронтенд/i,
    };
    for (const locale of LOCALES) {
      const done = copiedForms(locale);
      const failed = text(locale, 'commandPalette', 'support', 'copyFrontLogFailed');
      expect(done.other, locale).toContain('{{count}}');
      expect(failed, locale).not.toMatch(/front-end/i);
      const old = oldWording[locale];
      if (old) expect(failed, locale).not.toMatch(old);
      for (const [category, line] of Object.entries(done)) {
        expect(line, `${locale} ${category}`).not.toMatch(/front-end/i);
        if (old) expect(line, `${locale} ${category}`).not.toMatch(old);
      }
    }
  });
});

describe('the update banner names why an install waits, in every locale', () => {
  const REASONS = [
    'busyReply',
    'busyCliUpdate',
    'busyHarnessInstall',
    'busyMcpSignIn',
    'busyRewind',
    'busyMcpConfig',
  ] as const;

  it('has a line for each reason and for "Install anyway", different from the English one outside en', () => {
    for (const locale of LOCALES) {
      for (const key of [...REASONS, 'installAnyway', 'refusedSend']) {
        const line = text(locale, 'aibridge', 'updates', key);
        expect(line.length, `${locale} ${key}`).toBeGreaterThan(3);
        if (locale !== 'en') expect(line, `${locale} ${key}`).not.toBe(text('en', 'aibridge', 'updates', key));
      }
    }
  });

  it('keeps the count in the background-tasks line of every plural form that shows a number', () => {
    for (const locale of LOCALES) {
      const other = text(locale, 'aibridge', 'updates', 'busyBackgroundTasks_other');
      expect(other, locale).toContain('{{count}}');
    }
  });
});
