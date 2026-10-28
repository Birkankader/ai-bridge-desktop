/**
 * The sheet's strings and the `review` catalog stay in step: every key the code
 * asks for exists, and no key sits in the catalog unused.
 *
 * The component tests pass the English catalog through a stand-in `t`, so a
 * misspelt key would show as the key itself and could still slip past a loose
 * assertion; this closes that gap at the source. (Other locales are held to the
 * English keys by i18n/__tests__/localeParity.test.ts.)
 */
import { describe, it, expect } from 'vitest';
import en from '@/i18n/locales/en/review.json';

const sources = import.meta.glob('../*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

const PLURAL_SUFFIX = /_(zero|one|two|few|many|other)$/;

function flatten(node: Record<string, unknown>, prefix = ''): string[] {
  return Object.entries(node).flatMap(([key, value]) =>
    typeof value === 'string' ? [prefix + key] : flatten(value as Record<string, unknown>, `${prefix}${key}.`),
  );
}

const catalog = flatten(en as Record<string, unknown>);
const bases = new Set(catalog.map((key) => key.replace(PLURAL_SUFFIX, '')));

const used = new Set<string>();
const prefixes = new Set<string>();
for (const source of Object.values(sources)) {
  // `t(` only: `tChat(` reads another namespace.
  for (const match of source.matchAll(/\bt\(\s*'([\w.]+)'/g)) used.add(match[1]);
  for (const match of source.matchAll(/\bt\(\s*`([\w.]+)\$\{/g)) prefixes.add(match[1]);
}

describe('review catalog', () => {
  it('finds the sources it is meant to read', () => {
    expect(Object.keys(sources).some((path) => path.endsWith('ProposalPane.tsx'))).toBe(true);
    expect(used.size).toBeGreaterThan(40);
  });

  it('has every key the code asks for', () => {
    const missing = [...used].filter((key) => !bases.has(key));
    expect(missing).toEqual([]);
  });

  it('has a key for every status the code builds a name from', () => {
    for (const prefix of prefixes) {
      expect([...bases].some((key) => key.startsWith(prefix))).toBe(true);
    }
    for (const status of ['applied', 'declined', 'failed', 'pending']) {
      expect(bases.has(`session.status.${status}`)).toBe(true);
    }
  });

  it('has no key nothing uses', () => {
    const unused = [...bases].filter((key) => !used.has(key) && ![...prefixes].some((prefix) => key.startsWith(prefix)));
    expect(unused).toEqual([]);
  });
});
