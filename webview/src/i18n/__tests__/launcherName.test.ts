import { describe, it, expect } from 'vitest';
import { resources } from './allCatalogs';

/**
 * The terminal launcher the CLI installs is `ai-bridge` (cli/bin/ai-bridge).
 *
 * Two hints tell a Windows user whose project lives in WSL to start the GUI
 * from their WSL shell. A hint that names the upstream `ccg` sends them to a
 * command that does not exist on their machine, which is a dead end exactly
 * when they are already stuck. Keep every language pointing at the real name.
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

  it('never tells the user to run `ccg`', () => {
    const offenders = locales
      .flatMap(stringsOf)
      .filter((entry) => /`ccg`/.test(entry.value))
      .map((entry) => entry.path);

    expect(offenders).toEqual([]);
  });

  it.each(locales)('%s names the installed launcher in both WSL hints', (locale) => {
    const hints = stringsOf(locale).filter((entry) => entry.path.endsWith('wslHostMismatch'));

    expect(hints).toHaveLength(2);
    for (const hint of hints) {
      expect(hint.value, hint.path).toContain('`ai-bridge`');
    }
  });
});
