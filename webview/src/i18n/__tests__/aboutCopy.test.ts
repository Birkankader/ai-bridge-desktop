import { describe, expect, it } from 'vitest';
import { resources } from './allCatalogs';

/**
 * Copy that was left in English (or worded for something else) in some locales, and that the locale
 * parity test cannot see: it checks that a key exists, not that its text was translated.
 *
 * - The About page's "No telemetry" text was English in some locales; Turkish is pinned, with the privacy list.
 * - The command palette's "Copy UI log" toast said "Front-end log copied": the command and its answer named
 *   different things.
 */

type Catalog = Record<string, Record<string, Record<string, unknown>>>;
const catalogs = resources as unknown as Record<string, Catalog>;
const LOCALES = ['en', 'tr'] as const;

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

/** The lines of About's privacy list: who gets what. */
function dataLines(locale: string): Record<string, { label: string; text: string }> {
  return catalogs[locale].aibridge.independence.data as Record<string, { label: string; text: string }>;
}

describe('About: the independence texts are translated', () => {
  it('independence.noTelemetry is in the language of every locale, not English, and names the product', () => {
    const english = text('en', 'aibridge', 'independence', 'noTelemetry');
    for (const locale of LOCALES) {
      const line = text(locale, 'aibridge', 'independence', 'noTelemetry');
      expect(line, locale).toContain('AI Bridge');
      expect(line.length, locale).toBeGreaterThan(40);
      if (locale !== 'en') expect(line, locale).not.toBe(english);
    }
  });

  it('says in every locale, for each line of the privacy list, who gets what', () => {
    const english = dataLines('en');
    for (const locale of LOCALES) {
      expect(Object.keys(dataLines(locale)), locale).toEqual(Object.keys(english));
      for (const [fact, line] of Object.entries(dataLines(locale))) {
        expect(line.text.length, `${locale} ${fact}`).toBeGreaterThan(40);
        if (locale !== 'en') expect(line.text, `${locale} ${fact}`).not.toBe(english[fact].text);
      }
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
    for (const locale of LOCALES) {
      const done = copiedForms(locale);
      const failed = text(locale, 'commandPalette', 'support', 'copyFrontLogFailed');
      expect(done.other, locale).toContain('{{count}}');
      expect(failed, locale).not.toMatch(/front-end/i);
      for (const [category, line] of Object.entries(done)) {
        expect(line, `${locale} ${category}`).not.toMatch(/front-end/i);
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
