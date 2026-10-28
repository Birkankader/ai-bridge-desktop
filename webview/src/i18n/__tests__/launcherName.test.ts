import { describe, it, expect } from 'vitest';
import { resources } from './allCatalogs';

/**
 * There is no terminal launcher any more: AI Bridge is a desktop app, and the `ai-bridge` command
 * (and upstream's `ccg` before it) is gone.
 *
 * The hint tells a Windows user whose project lives in WSL that the app cannot read it. A hint
 * that still sends them to a command that does not exist is a dead end exactly when they are
 * already stuck. Keep every language free of both names.
 */

const locales = Object.keys(resources).sort();

type Entry = { path: string; value: string };

/** Every string in every namespace of one locale, keyed `locale:namespace:key.path`. */
function stringsOf(locale: string): Entry[] {
  const found: Entry[] = [];
  const walk = (node: unknown, prefix: string, keys: string[]) => {
    if (typeof node === 'string') {
      found.push({ path: `${prefix}${keys.join('.')}`, value: node });
    } else if (node !== null && typeof node === 'object' && !Array.isArray(node)) {
      for (const [key, child] of Object.entries(node)) walk(child, prefix, [...keys, key]);
    }
  };
  for (const [namespace, catalog] of Object.entries(resources[locale])) {
    walk(catalog, `${locale}:${namespace}:`, []);
  }
  return found;
}

describe('launcher name in user-facing strings', () => {
  it('has catalogs to check', () => {
    expect(locales.length).toBeGreaterThan(0);
  });

  it('never tells the user to run `ccg` or `ai-bridge`', () => {
    const offenders = locales
      .flatMap(stringsOf)
      .filter((entry) => /`(ccg|ai-bridge)`/.test(entry.value))
      .map((entry) => entry.path);

    expect(offenders).toEqual([]);
  });

  it.each(locales)('%s has one WSL hint, and it names no launcher', (locale) => {
    const hints = stringsOf(locale).filter((entry) => entry.path.endsWith('wslHostMismatch'));

    expect(hints).toHaveLength(1);
    for (const hint of hints) {
      expect(hint.value, hint.path).not.toMatch(/`(ccg|ai-bridge)`/);
    }
  });
});
